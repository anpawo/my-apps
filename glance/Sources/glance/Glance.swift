import AppKit
import Carbon.HIToolbox
import SwiftUI

@MainActor
final class Glance: ObservableObject {
    struct Turn: Identifiable, Equatable {
        let id = UUID()
        var question: String
        var withScreen: Bool
        var withSound = false
        var withFilm = false
        var replyTo: UUID?
        var transcript: [Sound.Line] = []
        var answer = ""
        var activity = "Looking…"
        var error: String?
        var done = false
    }

    static let width: CGFloat = 512
    private static let minimumHeight: CGFloat = 200
    /// Room around the box for its outer rim, drawn just outside it. No shadow: a soft one needs a clear band around the
    /// box, and its edge showed where the band ended (27/10/2026); the watch list has none either.
    static let margin: CGFloat = 1
    /// From the box to the top and right edges of the screen.
    static let gap: CGFloat = 8

    @Published var draft = ""
    @Published var turns: [Turn] = []
    /// A screenshot is waiting to go with the next question.
    @Published var seesScreen = false
    /// Filming the screen since then.
    @Published var filming: Date?
    /// The film's frames wait to go with the next question.
    @Published var films = false
    @Published private var listening: [Listener.Source: AudioRecording] = [:]
    /// The words heard so far, live.
    @Published var live: [Sound.Line] = []
    /// Out of screenshots, screen shares and recordings; his switch, the eye in the panel. Glance's own shot leaves the
    /// panel out either way, by its filter.
    @Published var hidden = UserDefaults.standard.bool(forKey: "hidden") {
        didSet {
            UserDefaults.standard.set(hidden, forKey: "hidden")
            panel?.sharingType = hidden ? .none : .readOnly
        }
    }
    @Published var note: String?
    @Published var copied = false
    private var shot: Task<Data?, Never>?
    private var film: Film?
    private var filmedFor: TimeInterval = 0
    private var audio: [AudioRecording] = []
    private var app: String?
    private var before: NSRunningApplication?
    private var conversation: Conversation?
    private var panel: GlancePanel?
    /// The corner it opens in, top right at first: ⌃ and an arrow move it, and it stays there (his pick, 27/10/2026).
    private var left = UserDefaults.standard.bool(forKey: "left")
    private var bottom = UserDefaults.standard.bool(forKey: "bottom")
    private var mouse: [Any] = []
    /// Where the mouse holds the panel while ⌃ is down over it.
    private var grab: CGPoint?
    /// Moved by the mouse since the last ⌃ and arrow: its sides are where it stands, not `left` and `bottom`.
    private var dragged = false

    var answering: Bool { turns.last.map { !$0.done } ?? false }
    var isListening: Bool { !listening.isEmpty }
    var hears: Bool { !audio.isEmpty }

    enum ShortcutAction { case focus, minimize }

    static func shortcutAction(visible: Bool, key: Bool) -> ShortcutAction {
        visible && key ? .minimize : .focus
    }

    func summon() {
        let panel = self.panel ?? makePanel()
        self.panel = panel
        if Self.shortcutAction(visible: panel.isVisible, key: panel.isKeyWindow) == .minimize { return putAway() }
        if conversation == nil {
            (draft, turns, note) = ("", [], nil)
            capture()
            let conversation = Conversation { [weak self] in self?.receive($0) }
            self.conversation = conversation
            let screen = NSScreen.underMouse
            let frame = Self.frame(screen: screen.frame, visible: screen.visibleFrame, left: left, bottom: bottom, size: panel.preferredSize)
            panel.setFrame(frame, display: true)
        }
        followMouse()
        if let front = NSWorkspace.shared.frontmostApplication, front != NSRunningApplication.current { before = front }
        NSApp.activate()
        panel.makeKeyAndOrderFront(nil)
    }

    func putAway() {
        let restoreFocus = NSApp.isActive
        panel?.orderOut(nil)
        mouse.forEach(NSEvent.removeMonitor)
        (mouse, grab) = ([], nil)
        // Only when glance still has it: a click in another app since then chose where the focus goes.
        if restoreFocus { before?.activate(options: []) }
        before = nil
    }

    func close() {
        putAway()
        conversation?.stop()
        conversation = nil
        shot?.cancel()
        (shot, seesScreen) = (nil, false)
        dropFilm()
        audio.removeAll { recording in !listening.values.contains { $0 === recording } }
        live = AudioRecording.lines(audio)
    }

    /// ⌘1 or the Photo button: a new screenshot goes with the next question, in place of a film; again, none.
    func photo() {
        dropFilm()
        if seesScreen { shot?.cancel(); (shot, seesScreen) = (nil, false) } else { capture() }
    }

    /// ⌘2 or the Video button. The screen from now on, a frame a second, goes with the next question in place of the
    /// screenshot; again stops filming, so does ↵.
    func filmScreen() {
        if filming != nil { return stopFilming() }
        guard CGPreflightScreenCaptureAccess() else { return capture() }
        shot?.cancel()
        (shot, seesScreen) = (nil, false)
        dropFilm()
        let film = Film()
        film.start()
        (self.film, filming, note, app) = (film, Date(), nil, front)
    }

    private func stopFilming() {
        guard let film, let since = filming else { return }
        film.stop()
        (filmedFor, filming, films) = (Date().timeIntervalSince(since), nil, true)
    }

    private func dropFilm() {
        film?.stop()
        (film, filming, films) = (nil, nil, false)
    }

    /// The app he works in: the one behind glance once glance has the focus.
    private var front: String? { (NSApp.isActive ? before : NSWorkspace.shared.frontmostApplication)?.localizedName }

    func listeningSince(_ source: Listener.Source) -> Date? { listening[source]?.since }

    func listen(_ source: Listener.Source) {
        if let recording = listening.removeValue(forKey: source) { return recording.stop() }
        if source == .computer, !CGPreflightScreenCaptureAccess() {
            note = "glance cannot hear the computer: turn it on in System Settings → Privacy & Security → Screen & System Audio Recording."
            return
        }
        let recording = audio.first.map { AudioRecording(source, origin: $0.origin) } ?? AudioRecording(source)
        audio.append(recording)
        listening[source] = recording
        note = nil
        recording.transcript.onChange = { [weak self, weak recording] in
            guard let self, let recording, self.audio.contains(where: { $0 === recording }) else { return }
            self.live = AudioRecording.lines(self.audio)
            if let error = recording.transcript.error {
                if self.listening[source] === recording { self.listening[source] = nil }
                self.note = "\(source.rawValue): \(error.localizedDescription)"
                recording.stop()
            }
        }
        recording.transcript.onSettled = { [weak self, weak recording] heard in
            guard let self, let recording, self.audio.contains(where: { $0 === recording }) else { return }
            for line in Sound.lines([(source, heard)]) { self.conversation?.hear(line) }
        }
        let starting = recording.start()
        Task {
            do { try await starting.value } catch {
                guard listening[source] === recording else { return }
                listening[source] = nil
                audio.removeAll { $0 === recording }
                note = "\(source.rawValue): \(error.localizedDescription)"
                recording.stop()
            }
        }
    }

    private func stopListening() {
        for recording in listening.values { recording.stop() }
        listening.removeAll()
    }

    private func capture() {
        app = front
        guard CGPreflightScreenCaptureAccess() else {
            note = "glance cannot see the screen: turn it on in System Settings → Privacy & Security → Screen & System Audio Recording, then ⌘⌥U twice. Questions still work."
            // Asks once; after that it is a no-op, so the pane is opened instead.
            if !CGRequestScreenCaptureAccess() {
                NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")!)
            }
            return
        }
        shot?.cancel()
        seesScreen = true
        shot = Task {
            do { return try await Screen.shot() } catch {
                if !Task.isCancelled { (note, seesScreen) = ("No screenshot: \(error.localizedDescription)", false) }
                return nil
            }
        }
    }

    /// ↵. Nothing typed is a question too, "help with what is on the screen" (or what was heard), as long as there is
    /// one to send.
    func send() {
        guard !answering, let conversation else { return }
        let typed = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        conversation.discardPendingSpeech()
        stopListening()
        if filming != nil { stopFilming() }
        let frames = films ? film?.frames ?? [] : []
        guard !typed.isEmpty || shot != nil || hears || !frames.isEmpty else { return }
        let pending = shot, sound = audio, filmed = filmedFor, app = self.app
        turns.append(Turn(question: typed, withScreen: pending != nil, withSound: hears, withFilm: !frames.isEmpty,
                          transcript: live))
        (shot, seesScreen, audio, draft, note, live) = (nil, false, [], "", nil, [])
        (film, films) = (nil, false)
        let index = turns.count - 1
        Task {
            let image = await pending?.value
            for recording in sound { await recording.finished?.value }
            guard self.conversation === conversation else { return }
            if image == nil { turns[index].withScreen = false }
            var words: String?
            if let first = sound.first, let end = sound.compactMap(\.ended).max() {
                let lines = AudioRecording.lines(sound), sources = Set(sound.map(\.source))
                turns[index].transcript = lines
                if let failure = sound.first(where: { $0.transcript.error != nil }), let error = failure.transcript.error {
                    note = "\(failure.source.rawValue): \(error.localizedDescription)"
                }
                if !lines.isEmpty {
                    words = Sound.words(Sound.render(lines, sources: sources), length: end.timeIntervalSince(first.since), sources: sources)
                }
            }
            let images = image.map { [$0] } ?? frames.map(\.jpeg)
            guard !typed.isEmpty || words != nil || !images.isEmpty else { turns.remove(at: index); return }
            conversation.send(typed, app: images.isEmpty ? nil : app, heard: words,
                              filmed: frames.isEmpty ? nil : Film.words(frames, length: filmed), images: images)
        }
    }

    func receive(_ event: Conversation.Event) {
        if case .heardQuestion(let question, let lineID) = event {
            turns.append(Turn(question: question, withScreen: false, withSound: true, replyTo: lineID))
            return
        }
        guard let i = turns.indices.last, !turns[i].done else {
            if case .failed(let why) = event { note = why }
            return
        }
        switch event {
        case .heardQuestion: break
        case .noQuestion: turns[i].done = true
        case .progress(let activity): turns[i].activity = activity
        case .text(let text): turns[i].answer += text
        case .done(let answer): (turns[i].answer, turns[i].done) = (answer, true)
        case .failed(let why): (turns[i].error, turns[i].done) = (why, true)
        }
    }

    /// ⌘C: what is selected in an answer; with nothing selected, the code block of the last answer (where the
    /// prompt puts text to send), or the whole answer.
    func copy() {
        let board = NSPasteboard.general, before = board.changeCount
        NSApp.sendAction(#selector(NSText.copy(_:)), to: nil, from: nil)
        guard board.changeCount == before, let last = turns.last(where: { !$0.answer.isEmpty }) else { return }
        board.clearContents()
        board.setString(Markdown.code(in: last.answer) ?? last.answer, forType: .string)
        copied = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.2) { self.copied = false }
    }

    /// Every key comes here before any view. There is no text field: in a panel that never activates the app there
    /// would be one to focus, and a field that missed its focus would leave the typing nowhere (opener's reason).
    func key(_ event: NSEvent) -> Bool {
        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        switch Int(event.keyCode) {
        case kVK_Escape: close()
        case kVK_Return, kVK_ANSI_KeypadEnter: send()
        case kVK_Delete where flags.contains(.command): draft = ""
        case kVK_Delete where flags.contains(.option): draft = Self.dropWord(draft)
        case kVK_Delete: draft = String(draft.dropLast())
        case kVK_ANSI_V where flags.contains(.command): draft += NSPasteboard.general.string(forType: .string) ?? ""
        case kVK_ANSI_C where flags.contains(.command): copy()
        case kVK_ANSI_1 where flags.contains(.command): photo()
        case kVK_ANSI_2 where flags.contains(.command): filmScreen()
        case kVK_ANSI_3 where flags.contains(.command): listen(.computer)
        case kVK_ANSI_4 where flags.contains(.command): hidden.toggle()
        case kVK_ANSI_5 where flags.contains(.command): listen(.microphone)
        case kVK_LeftArrow where flags.contains(.control): move(left: true)
        case kVK_RightArrow where flags.contains(.control): move(left: false)
        case kVK_UpArrow where flags.contains(.control): move(bottom: false)
        case kVK_DownArrow where flags.contains(.control): move(bottom: true)
        default:
            // Arrows and function keys come as characters of the private-use area.
            guard flags.intersection([.command, .control]).isEmpty, let text = event.characters, !text.isEmpty,
                  text.unicodeScalars.allSatisfy({ $0.value >= 0x20 && $0.value != 0x7F && !(0xF700...0xF8FF).contains($0.value) })
            else { return false }
            draft += text
        }
        return true
    }

    static func dropWord(_ s: String) -> String {
        let trimmed = s.replacingOccurrences(of: "\\s+$", with: "", options: .regularExpression)
        return String(trimmed[..<(trimmed.lastIndex(where: \.isWhitespace).map { trimmed.index(after: $0) } ?? trimmed.startIndex)])
    }

    /// The panel: a box of the screen's shape in a corner, under the menu bar at the top (his pick, 27/10/2026).
    static func frame(screen: CGRect, visible: CGRect, left: Bool = false, bottom: Bool = false, size preferredSize: CGSize? = nil) -> CGRect {
        let size = preferredSize.map {
            CGSize(width: min($0.width, visible.width - 2 * gap), height: min($0.height, visible.height - 2 * gap))
        } ?? CGSize(width: width, height: max(minimumHeight, (width * screen.height / screen.width).rounded()))
        return CGRect(x: left ? visible.minX + gap : visible.maxX - gap - size.width,
                      y: bottom ? visible.minY + gap : visible.maxY - gap - size.height, width: size.width, height: size.height)
            .insetBy(dx: -margin, dy: -margin)
    }

    /// ⌃ and an arrow: to that side of its screen, the other side kept, so ⌃↑ then ⌃→ go to the top right even while
    /// the first move is under way (read off the frame mid-move, it undid it); after a drag, the sides it stands on.
    private func move(left: Bool? = nil, bottom: Bool? = nil) {
        guard let panel, let screen = panel.screen else { return }
        let visible = screen.visibleFrame
        self.left = left ?? (dragged ? panel.frame.midX < visible.midX : self.left)
        self.bottom = bottom ?? (dragged ? panel.frame.midY < visible.midY : self.bottom)
        dragged = false
        UserDefaults.standard.set(self.left, forKey: "left")
        UserDefaults.standard.set(self.bottom, forKey: "bottom")
        let size = panel.frame.insetBy(dx: Self.margin, dy: Self.margin).size
        let frame = Self.frame(screen: screen.frame, visible: visible, left: self.left, bottom: self.bottom, size: size)
        panel.animator().setFrame(frame, display: true)
    }

    /// ⌃ over the panel: it follows the mouse until ⌃ is let go. A mouse move carries the keys held, and watching mouse
    /// moves needs no permission, where watching keys from outside needs Accessibility. Global for when another app has
    /// the keys, local for when glance has them.
    private func followMouse() {
        guard mouse.isEmpty else { return }
        let follow: (NSEvent) -> Void = { [weak self] event in MainActor.assumeIsolated { self?.follow(event) } }
        mouse = [NSEvent.addGlobalMonitorForEvents(matching: .mouseMoved, handler: follow) as Any,
                 NSEvent.addLocalMonitorForEvents(matching: .mouseMoved) { follow($0); return $0 } as Any]
    }

    private func follow(_ event: NSEvent) {
        guard let panel, event.modifierFlags.contains(.control) else { grab = nil; return }
        let at = NSEvent.mouseLocation
        if grab == nil, panel.frame.contains(at) { grab = CGPoint(x: at.x - panel.frame.minX, y: at.y - panel.frame.minY) }
        if let grab { panel.setFrameOrigin(CGPoint(x: at.x - grab.x, y: at.y - grab.y)); dragged = true }
    }

    /// Non-activating: after a click in the app behind, a click on it takes the keys without taking that app away
    /// (⌘⌥U is what takes the focus). On every Space and over full-screen apps.
    func makePanel() -> GlancePanel {
        let panel = GlancePanel(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel, .resizable], backing: .buffered, defer: false)
        panel.contentMinSize = CGSize(width: Self.width + 2 * Self.margin, height: Self.minimumHeight + 2 * Self.margin)
        panel.delegate = panel
        panel.level = .floating
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = false
        panel.hidesOnDeactivate = false
        panel.acceptsMouseMovedEvents = true
        panel.sharingType = hidden ? .none : .readOnly
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        panel.onKey = { [weak self] in self?.key($0) ?? false }
        let host = Host(rootView: GlanceView(glance: self))
        host.sizingOptions = []
        panel.contentView = host
        return panel
    }
}

/// A click on a button works even while another app has the focus, not only once the panel has it.
final class Host<Content: View>: NSHostingView<Content> {
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
}

final class GlancePanel: NSPanel, NSWindowDelegate {
    var onKey: (NSEvent) -> Bool = { _ in false }
    private(set) var preferredSize: CGSize?

    override var canBecomeKey: Bool { true }

    func windowDidEndLiveResize(_ notification: Notification) {
        preferredSize = frame.insetBy(dx: Glance.margin, dy: Glance.margin).size
    }

    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown, onKey(event) { return }
        super.sendEvent(event)
    }
}

enum Markdown {
    enum Block: Equatable {
        case text(String)
        case code(String)
    }

    /// Fenced code apart from the prose around it. A fence still open (the answer streaming in) is code so far.
    static func blocks(_ s: String) -> [Block] {
        var out: [Block] = [], lines: [Substring] = [], fenced = false
        func flush() {
            let body = lines.joined(separator: "\n").trimmingCharacters(in: .newlines)
            if !body.trimmingCharacters(in: .whitespaces).isEmpty { out.append(fenced ? .code(body) : .text(body)) }
            lines = []
        }
        for line in s.split(separator: "\n", omittingEmptySubsequences: false) {
            if line.trimmingCharacters(in: .whitespaces).hasPrefix("```") {
                flush()
                fenced.toggle()
            } else {
                lines.append(line)
            }
        }
        flush()
        return out
    }

    static func code(in s: String) -> String? {
        blocks(s).lazy.compactMap { if case .code(let c) = $0 { c } else { nil } }.first
    }

    /// Bold, italics, inline code and links; list marks as bullets. The blocks are `blocks`' work.
    static func inline(_ s: String) -> AttributedString {
        let text = s.split(separator: "\n", omittingEmptySubsequences: false).map { line -> String in
            let indent = line.prefix(while: { $0 == " " })
            let rest = line.dropFirst(indent.count)
            return rest.hasPrefix("- ") || rest.hasPrefix("* ") ? indent + "• " + rest.dropFirst(2) : String(line)
        }.joined(separator: "\n")
        return (try? AttributedString(markdown: text, options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace)))
            ?? AttributedString(text)
    }
}

struct GlanceView: View {
    private static let bottomTolerance: CGFloat = 2
    @ObservedObject var glance: Glance
    /// Off offscreen: ImageRenderer draws a ScrollView as nothing.
    var scrolls = true
    var size: CGSize? = nil
    @State private var scrollPosition = ScrollPosition(edge: .top)
    @Environment(\.renderBehind) private var renderBehind

    var body: some View {
        // The buttons on top, the answers under them, the question at the bottom (his pick, 27/10/2026).
        VStack(alignment: .leading, spacing: 0) {
            buttons
            Divider()
            Group {
                if scrolls {
                    scrollableThread
                } else {
                    thread
                }
            }
            .frame(minHeight: 0, maxHeight: .infinity, alignment: .top)
            .clipped()
            Divider()
            field
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
        .frame(width: size?.width, height: size?.height, alignment: .top)
        // Light text whatever the system's mode: it sits on a light glass. The text alone: a light material hides the
        // backdrop the glass blurs, and the panel turns clear. All of it black, his pick (27/10/2026).
        .environment(\.colorScheme, .light)
        .foregroundStyle(.black)
        // The watch list's card: its glass, a white rim inside a dark one. Under the white of its rows: the glass alone
        // is the watch list's to the unit, measured on his screen at the same place (27/10/2026), but the watch list is
        // mostly rows at white 0.6 and stands on a dark veil, where glance stands on a white window: it looked grey.
        // 0.2, more see-through: his pick (28/10/2026).
        .background(.white.opacity(0.2))
        .background(Glass.tint)
        .background(alignment: .topLeading) {
            if let renderBehind { Image(nsImage: renderBehind) } else { GlassView(radius: 14) }
        }
        .clipShape(RoundedRectangle(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(.white.opacity(0.4), lineWidth: 1))
        // The dark rim darker than Watcher's 0.1: its card stands on a veil, black at 0.3, that sets its white rim off;
        // glance stands on the screen as it is, a white window often, where the white rim alone does not show.
        .overlay(RoundedRectangle(cornerRadius: 14).strokeBorder(Glass.ink.opacity(0.4), lineWidth: 1).padding(-1))
        .padding(Glance.margin)
    }

    private var showsLiveTranscript: Bool { glance.isListening || !glance.live.isEmpty }

    private var scrollableThread: some View {
        ScrollView { thread }
            .scrollPosition($scrollPosition)
            .defaultScrollAnchor(scrollPosition.edge == .bottom ? .bottom : .top, for: .sizeChanges)
            .onChange(of: showsLiveTranscript) { _, visible in
                if visible { scrollPosition.scrollTo(edge: .bottom) }
            }
            .onChange(of: glance.turns.last(where: { $0.replyTo == nil })?.id) { _, id in
                if let id { scrollPosition.scrollTo(id: id, anchor: .top) }
                else if !showsLiveTranscript { scrollPosition.scrollTo(edge: .top) }
            }
            .onScrollGeometryChange(for: Bool.self) { scroll in
                scroll.visibleRect.maxY >= scroll.contentSize.height - Self.bottomTolerance
            } action: { _, atBottom in
                if atBottom, showsLiveTranscript, scrollPosition.isPositionedByUser { scrollPosition.scrollTo(edge: .bottom) }
            }
    }

    /// Each with its key, shown on it (his pick, 27/10/2026). Blue: what goes with the next question; red: recording.
    private var buttons: some View {
        Grid(alignment: .leading, horizontalSpacing: 8, verticalSpacing: 8) {
            GridRow {
                Button { glance.photo() } label: { Label("Photo", systemImage: "camera") }
                    .buttonStyle(Pill(key: "⌘1", fill: glance.seesScreen ? .accentColor : nil))
                    .help(glance.seesScreen ? "The screenshot goes with the next question: click to send none"
                                            : "Take a screenshot to send with the next question")
                Button { glance.filmScreen() } label: {
                    if let since = glance.filming {
                        TimelineView(.periodic(from: since, by: 1)) { context in
                            Label(Sound.clock(context.date.timeIntervalSince(since)), systemImage: "stop.fill")
                        }
                        .monospacedDigit()
                    } else {
                        Label("Video", systemImage: "video")
                    }
                }
                .buttonStyle(Pill(key: "⌘2", fill: glance.filming != nil ? .red : glance.films ? .accentColor : nil))
                .help(glance.filming != nil ? "Stop filming" : "Film the screen, a frame a second, to send with the next question")
            }
            GridRow {
                audioButton(.computer, title: "Mac Audio", icon: "waveform", key: "⌘3")
                audioButton(.microphone, title: "Mic", icon: "mic", key: "⌘5")
            }
            GridRow {
                Button { glance.hidden.toggle() } label: {
                    Label(glance.hidden ? "Hidden" : "Seen", systemImage: glance.hidden ? "eye.slash" : "eye")
                }
                .buttonStyle(Pill(key: "⌘4"))
                .help(glance.hidden ? "Left out of screenshots and screen shares: click to let them see it"
                                    : "Seen by screenshots and screen shares: click to leave it out")
                Button { glance.putAway() } label: { Label("Close", systemImage: "xmark") }
                    .buttonStyle(Pill(key: "⌘⌥U"))
                    .help("Minimize Glance and keep the conversation and recordings going")
            }
        }
        .fixedSize()
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
    }

    private func audioButton(_ source: Listener.Source, title: String, icon: String, key: String) -> some View {
        let since = glance.listeningSince(source)
        return Button { glance.listen(source) } label: {
            if let since {
                TimelineView(.periodic(from: since, by: 1)) { context in
                    Label("\(title) \(Sound.clock(context.date.timeIntervalSince(since)))", systemImage: "stop.fill")
                }
                .monospacedDigit()
            } else {
                Label(title, systemImage: icon)
            }
        }
        .buttonStyle(Pill(key: key, fill: since == nil ? nil : .red))
        .help(since == nil ? "Transcribe \(source.rawValue) audio live" : "Stop transcribing \(source.rawValue) audio")
    }

    private var field: some View {
        HStack(alignment: .firstTextBaseline, spacing: 10) {
            // A caret that does not blink: a blink would redraw the panel twice a second for nothing.
            (Text(glance.draft) + Text("|").foregroundColor(.accentColor)
                + Text(glance.draft.isEmpty ? placeholder : "")
                .foregroundColor(Color.black.opacity(0.5)))
                .font(.system(size: 17))
                .fixedSize(horizontal: false, vertical: true)
            Spacer(minLength: 0)
            Text(glance.copied ? "Copied" : glance.answering ? "…" : "↵")
                .font(.system(size: 13, weight: .medium))
                .fixedSize()
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 14)
    }

    private var placeholder: String {
        if glance.filming != nil { return " Filming the screen, ↵ to ask about it" }
        if glance.isListening { return " Listening, ↵ to ask about what was said" }
        if glance.films { return " Ask about what the screen showed" }
        if glance.hears { return " Ask about what was heard" }
        if glance.seesScreen { return " Ask about your screen" }
        return glance.turns.isEmpty ? " Ask anything" : " Ask a follow-up"
    }

    private var thread: some View {
        let replies = glance.turns.reduce(into: [UUID: [Glance.Turn]]()) { replies, turn in
            if let id = turn.replyTo { replies[id, default: []].append(turn) }
        }
        return VStack(alignment: .leading, spacing: 18) {
            if let note = glance.note { Text(note).font(.system(size: 13)).foregroundStyle(.orange) }
            ForEach(glance.turns.filter { $0.replyTo == nil }) { turn in
                if !turn.transcript.isEmpty { TranscriptView(lines: turn.transcript, replies: replies) }
                TurnView(turn: turn).id(turn.id)
            }
            if showsLiveTranscript {
                VStack(alignment: .leading, spacing: 8) {
                    Label(glance.isListening ? "Listening" : "Heard, ↵ to ask about it", systemImage: "waveform")
                        .font(.system(size: 13, weight: .medium))
                        .foregroundStyle(glance.isListening ? Color.red : .black)
                    if glance.live.isEmpty { Text("Nothing said yet.").font(.system(size: 14)) }
                    else { TranscriptView(lines: glance.live, replies: replies) }
                }
            }
        }
        .scrollTargetLayout()
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

struct TranscriptView: View {
    struct Passage: Identifiable {
        var id: UUID { lines[0].id }
        let lines: [Sound.Line]
        let replies: [Glance.Turn]
    }

    let lines: [Sound.Line]
    let replies: [UUID: [Glance.Turn]]

    var passages: [Passage] {
        var start = lines.startIndex
        var result: [Passage] = []
        for index in lines.indices {
            guard let answers = replies[lines[index].id] else { continue }
            result.append(Passage(lines: Array(lines[start...index]), replies: answers))
            start = index + 1
        }
        if start < lines.endIndex { result.append(Passage(lines: Array(lines[start...]), replies: [])) }
        return result
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(passages) { passage in
                card(passage.lines)
                ForEach(passage.replies) { turn in
                    TurnView(turn: turn).id(turn.id)
                }
            }
        }
    }

    private func card(_ lines: [Sound.Line]) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            ForEach(lines) { line in
                VStack(alignment: .leading, spacing: 2) {
                    Text(line.source == .microphone ? "Mic" : "Mac Audio")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(.secondary)
                    Text(line.text)
                        .font(.system(size: 14))
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(.white.opacity(0.6), in: RoundedRectangle(cornerRadius: 8))
        .textSelection(.enabled)
    }
}

struct TurnView: View {
    private static let replyInset: CGFloat = 40
    let turn: Glance.Turn

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if turn.replyTo == nil {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    if turn.withSound { Image(systemName: "waveform") }
                    Text(turn.question.isEmpty ? (turn.withSound ? "What was heard" : turn.withFilm ? "What the screen showed" : "What's on screen")
                                               : turn.question)
                }
                .font(.system(size: 13, weight: .medium))
            }
            if let error = turn.error {
                Text(error).font(.system(size: 14)).foregroundStyle(.red)
            } else if turn.answer.isEmpty {
                if !turn.done { Text(turn.activity).font(.system(size: 14)) }
            } else {
                HStack {
                    Spacer(minLength: Self.replyInset)
                    reply
                }
            }
        }
    }

    private var reply: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(Array(Markdown.blocks(turn.answer).enumerated()), id: \.offset) { _, block in
                switch block {
                case .text(let s):
                    Text(Markdown.inline(s)).font(.system(size: 14)).lineSpacing(2)
                case .code(let s):
                    Text(s)
                        .font(.system(size: 12.5, design: .monospaced))
                        .padding(10)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(.black.opacity(0.04), in: RoundedRectangle(cornerRadius: 8))
                        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(Glass.line, lineWidth: 1))
                }
            }
        }
        .textSelection(.enabled)
        .fixedSize(horizontal: false, vertical: true)
        .padding(10)
        .background(.white, in: RoundedRectangle(cornerRadius: 8))
    }
}

/// The panel's buttons: the watch list's rows, a whiter glass with a grey rim; red while it runs.
struct Pill: ButtonStyle {
    let key: String
    var fill: Color?

    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 5) {
            configuration.label.labelStyle(.titleAndIcon)
            Text(key).opacity(0.55)
        }
        .font(.system(size: 12, weight: .medium))
        .foregroundStyle(fill == nil ? Color.black : .white)
        .padding(.horizontal, 9)
        .padding(.vertical, 4)
        .background(fill ?? .white.opacity(configuration.isPressed ? 0.85 : 0.6), in: Capsule())
        .overlay(Capsule().strokeBorder(fill == nil ? Glass.line : .clear, lineWidth: 1))
    }
}
