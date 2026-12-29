import AppKit
import Carbon.HIToolbox
import QuartzCore
import SwiftUI

/// What the watcher found, counted in the menu bar and shown one line at a time on ⌘⌥K, Spotlight-like. Arrows
/// only move, so what was skipped stays; a line goes once it is opened (its session resumed in a terminal) or
/// set aside with ↓. At 0 it opens on the checks.
@MainActor
final class Inbox: NSObject, ObservableObject {

    static let chord = (keyCode: UInt16(kVK_ANSI_K), modifiers: UInt32(cmdKey | optionKey), label: "⌘⌥K")
    /// The line, as wide as its text and never cut, and under it the date, the count and the round buttons with
    /// their names.
    static let barHeight: CGFloat = 56
    static let bubble: CGFloat = 38
    static let gap: CGFloat = 12
    /// Watcher covers the screen, under the dialog's veil; a render takes the main screen's size.
    static var screen: CGSize { NSScreen.main?.frame.size ?? CGSize(width: 1470, height: 956) }
    /// It fades in while rising these last points into its place.
    static let rise: CGFloat = 14
    static let entrance: TimeInterval = 0.22

    @Published private(set) var items: [InboxItem] = []
    @Published private(set) var index = 0
    var current: InboxItem? { items.indices.contains(index) ? items[index] : nil }
    /// The kinds that hold a line, in the order the arrows meet them.
    var topics: [Topic] { Topic.allCases.filter { count($0) > 0 } }
    /// S: every check of the hourly watcher, instead of the lines.
    @Published private(set) var settings = false
    @Published private(set) var checks: [CheckEntry] = []
    @Published private(set) var lastCheck = ""
    /// The tile of the checks shown in a popup, by its section and topic (`waiting:s14`).
    @Published var openGroup: String?

    /// What opening does. A stand-in in the selftest, which must not start a terminal.
    var launch: (InboxItem) -> Bool = Inbox.resume
    /// What opening a session still running does. A stand-in in the selftest, which must not raise one.
    var focus: (Store.Open) -> Void = Inbox.raise
    /// What a new line does besides the count: Notifier's banner. Nil in the selftest and the renders.
    var notify: ((InboxItem) -> Void)?
    private let folder: URL
    private var seen: Date?
    private var loaded = false
    private var status: NSStatusItem?
    private var panel: InboxPanel?

    init(folder: URL = Store.inbox) {
        self.folder = folder
    }

    /// The menu bar item, always there, 0 included. Not in `init`: `--render` builds an inbox too, and must put
    /// nothing in his menu bar.
    func start() {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        // macOS keeps a status item's last visibility in the app's defaults, and the first version of this one
        // hid itself at 0: it would come back hidden.
        item.isVisible = true
        item.button?.target = self
        item.button?.action = #selector(toggle)
        item.button?.toolTip = "Watcher: what the awaited answers brought back — \(Self.chord.label)"
        status = item
        refresh(force: true)
        Timer.scheduledTimer(withTimeInterval: 5, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.refresh() }
        }
    }

    /// Cheap enough for every tick: the folder is read again only when its date moved, which a file added or
    /// removed does (the checker renames each one into place whole).
    func refresh(force: Bool = false) {
        let date = (try? FileManager.default.attributesOfItem(atPath: folder.path))?[.modificationDate] as? Date
        guard force || date != seen else { return }
        seen = date
        let was = current?.id
        let known = Set(items.map(\.id))
        items = Self.byTopic(Store.fused(Store.lines(in: folder)))
        index = items.firstIndex { $0.id == was } ?? min(index, max(items.count - 1, 0))
        status?.button?.image = Self.badge(items.count)
        if loaded {
            items.filter { $0.kind != "sweeper" && !known.contains($0.id) }.forEach { notify?($0) }
        }
        loaded = true
    }

    /// Kind after kind, so ←→ go through one whole before the next; in time order within each.
    static func byTopic(_ lines: [InboxItem]) -> [InboxItem] {
        Topic.allCases.flatMap { topic in lines.filter { Topic.of($0) == topic } }
    }

    func count(_ topic: Topic) -> Int { items.count { Topic.of($0) == topic } }

    /// The first line of a kind.
    func choose(_ topic: Topic) {
        asking = nil
        index = items.firstIndex { Topic.of($0) == topic } ?? index
    }

    private func nextTopic() {
        guard let current, let at = topics.firstIndex(of: Topic.of(current)) else { return }
        choose(topics[(at + 1) % topics.count])
    }

    /// The count in a rounded square: drawn hollow at 0, filled with the figure cut out of it once something waits.
    /// A template, so the menu bar paints it to match itself.
    static func badge(_ count: Int) -> NSImage {
        let text = "\(count)" as NSString
        let font = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .bold)
        let size = text.size(withAttributes: [.font: font])
        let image = NSImage(size: NSSize(width: max(17, ceil(size.width) + 9), height: 16), flipped: false) { rect in
            let box = NSBezierPath(roundedRect: rect.insetBy(dx: 0.75, dy: 0.75), xRadius: 4.5, yRadius: 4.5)
            let at = NSPoint(x: rect.midX - size.width / 2, y: rect.midY - size.height / 2)
            NSColor.black.set()
            if count == 0 {
                box.lineWidth = 1.5
                box.stroke()
            } else {
                box.fill()
                NSGraphicsContext.current?.compositingOperation = .destinationOut
            }
            text.draw(at: at, withAttributes: [.font: font, .foregroundColor: NSColor.black])
            return true
        }
        image.isTemplate = true
        return image
    }

    /// ↓ asked to set the line shown aside as done. Only ↵ (or the yes button) says yes: the same key twice, a double
    /// click, a key held down only ask again. Any other key keeps the line as it is.
    struct Ask: Equatable {
        let id: String
    }
    @Published private(set) var asking: Ask?
    /// The key just pressed on the keyboard, for a moment: its button gives under it, as under a click.
    @Published private(set) var pressed: Int?

    /// Every key the panel takes, and what each button sends; the others go on. ↵ opens, or says yes to a question;
    /// ←→ move and keep every line, ↑ goes to the next kind; ↓ asks to set the shown one aside as done (`done/`, still on disk).
    func key(_ code: UInt16, flags: NSEvent.ModifierFlags = []) -> Bool {
        // The chord sometimes reaches the panel as a plain key instead of the hot key, which went unanswered: AppKit beeped.
        if flags.contains(.command), code == Self.chord.keyCode {
            NSLog("%@", "watcher: \(Self.chord.label) came in as a key\(flags.contains(.option) ? "" : " without ⌥"), not as the hot key")
            hide()
            return true
        }
        if settings {
            if openGroup != nil, [kVK_ANSI_S, kVK_Escape].contains(Int(code)) {
                openGroup = nil
                return true
            }
            switch Int(code) {
            // nothing to go back to: S closes, as Done does
            case kVK_ANSI_S: if items.isEmpty { hide() } else { showSettings(false) }
            case kVK_Escape: hide()
            default: return false
            }
            return true
        }
        let was = asking
        asking = nil
        switch Int(code) {
        case kVK_ANSI_S: showSettings(true)
        case kVK_Escape: if was == nil { hide() }
        case kVK_LeftArrow: step(-1)
        case kVK_RightArrow: step(1)
        case kVK_UpArrow: nextTopic()
        case kVK_Return, kVK_ANSI_KeypadEnter:
            if let was, let item = current, was.id == item.id { take(item) } else { openCurrent() }
        case kVK_DownArrow: if let item = current { asking = Ask(id: item.id) }
        default: return false
        }
        let code = Int(code)
        pressed = code
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { [weak self] in
            if self?.pressed == code { self?.pressed = nil }
        }
        return true
    }

    private func showSettings(_ on: Bool) {
        settings = on
        openGroup = nil
        if on { (checks, lastCheck) = CheckEntry.load(state: folder.deletingLastPathComponent()) }
    }

    /// Add back on a check done: the newest line its follow-up left, set aside or not, is shown among the lines, ↵ away
    /// from its session. A check that left none (a quiet follow-up, a command of its own) is watched again instead.
    func addBack(_ check: CheckEntry) {
        let from = { (folder: URL) in Store.lines(in: folder).last { $0.entries?.contains(check.id) == true }?.id }
        guard let line = from(folder) ?? from(folder.appending(path: "done")).flatMap({ Store.restore($0, in: folder) ? $0 : nil })
        else { return again(check) }
        refresh(force: true)
        index = items.firstIndex { $0.id == line } ?? index
        showSettings(false)
    }

    /// A check that came back, watched again from now (`checker.mjs again --keep`): shown waiting at once, and still
    /// under Done, then read back from disk once the checker is done, which drops the waiting one if it failed.
    func again(_ check: CheckEntry) {
        checks = [CheckEntry(id: check.id, name: check.name, who: check.who, watching: check.watching, channel: check.channel, state: .waiting,
                             at: Date().timeIntervalSince1970 * 1000, session: check.session, live: check.live)] + checks
        let task = Process()
        task.executableURL = URL(fileURLWithPath: "/opt/homebrew/bin/node")
        task.arguments = [NSHomeDirectory() + "/.claude/skills/checker/checker.mjs", "again", check.id, "--keep"]
        task.standardOutput = FileHandle.nullDevice
        let state = folder.deletingLastPathComponent()
        task.terminationHandler = { [weak self] task in
            if task.terminationStatus != 0 { NSLog("%@", "watcher: could not watch \(check.id) again (\(task.terminationStatus))") }
            DispatchQueue.main.async {
                guard let self, self.settings else { return }
                (self.checks, self.lastCheck) = CheckEntry.load(state: state)
            }
        }
        do { try task.run() } catch {
            NSLog("%@", "watcher: could not watch \(check.id) again — \(error)")
            (checks, lastCheck) = CheckEntry.load(state: state)
        }
    }

    /// A check clicked: the session its follow-up ended in (its newest line, waiting or set aside), else the one that
    /// asked. Still running, its terminal comes up; else it is resumed in a window of its own.
    @discardableResult
    func open(_ check: CheckEntry) -> Bool {
        let lines = Store.lines(in: folder) + Store.lines(in: folder.appending(path: "done"))
        let line = lines.filter { $0.entries?.contains(check.id) == true && $0.session != nil }.max { $0.at < $1.at }
        if let line, line.prompt == nil { return openSession(line) }
        guard let session = line?.session ?? check.session else {
            NSLog("%@", "watcher: \(check.id) names no session")
            return false
        }
        if let open = Store.open(session) {
            hide()
            focus(open)
            return true
        }
        guard let dir = Store.folder(of: session) else {
            NSLog("%@", "watcher: no transcript of \(session)")
            return false
        }
        return openSession(InboxItem(id: check.id, at: 0, kind: "", subject: "", line: "", dir: dir, options: ["--resume", session], prompt: nil))
    }

    /// The conversation a script's banner names: its window when it is open, else resumed; VCX alone when there is none.
    func open(_ thread: JobThread?) {
        guard let thread else { return Self.activate(Store.vcxFrontends().first) }
        let codex = thread.id.hasPrefix("claude:") ? [] : ["--codex"]
        _ = openSession(InboxItem(id: thread.id, at: 0, kind: "", subject: "", line: "", dir: thread.cwd,
                                  options: ["--resume", thread.id] + codex, prompt: nil))
    }

    private static func raise(_ open: Store.Open) {
        switch open {
        case .vcx(let id):
            DistributedNotificationCenter.default().postNotificationName(Notification.Name("com.mr.vcx.focus"), object: nil,
                                                                         userInfo: ["sessionId": id], deliverImmediately: true)
            activate(Store.vcxFrontends().first)
        case .pid(let pid): activate(host(of: pid))
        }
    }

    /// An app cannot take the focus from the background: the click was Watcher's, so Watcher hands it over.
    private static func activate(_ pid: pid_t?) {
        guard let app = pid.flatMap(NSRunningApplication.init(processIdentifier:)) else { return NSLog("watcher: no app to bring up") }
        NSApp.yieldActivation(to: app)
        app.activate()
    }

    /// The terminal a session runs in: the first of its parents that is an app with windows.
    static func host(of session: pid_t) -> pid_t? {
        var pid = session
        while pid > 1 {
            if NSRunningApplication(processIdentifier: pid)?.activationPolicy == .regular { return pid }
            // The short form answers for root's `login`, the parent of a terminal's shell.
            var info = proc_bsdshortinfo()
            let size = Int32(MemoryLayout<proc_bsdshortinfo>.size)
            guard proc_pidinfo(pid, PROC_PIDT_SHORTBSDINFO, 0, &info, size) == size else { return nil }
            pid = pid_t(info.pbsi_ppid)
        }
        return nil
    }

    private func step(_ by: Int) {
        guard !items.isEmpty else { return }
        index = (index + by + items.count) % items.count
    }

    /// Opened is handled: the line is set aside as done once its terminal has started.
    private func openCurrent() {
        guard let item = current else { return }
        if item.kind == "sweeper" {
            _ = openSession(item)
            return
        }
        if !item.opens || openSession(item) { take(item) }
    }

    private func openSession(_ item: InboxItem) -> Bool {
        guard item.opens else { return false }
        hide()
        // A follow-up whose session is already open in a window brings that window up instead of a second one on it.
        if item.prompt == nil, let session = item.session, let open = Store.open(session) {
            focus(open)
            return true
        }
        return launch(item)
    }

    private func take(_ item: InboxItem) {
        for id in [item.id] + (item.older ?? []) { Store.take(id, in: folder) }
        refresh(force: true)
        if items.isEmpty { hide() }
    }

    static func launchProcess(_ item: InboxItem) throws -> Process {
        let task = Process()
        task.executableURL = URL(fileURLWithPath: NSHomeDirectory() + "/.local/bin/vcx")
        var folder = URL(fileURLWithPath: item.dir, isDirectory: true).standardizedFileURL
        var directory: ObjCBool = false
        // A completed task's worktree may be removed before its notification is opened.
        while !FileManager.default.fileExists(atPath: folder.path, isDirectory: &directory) || !directory.boolValue {
            let parent = folder.deletingLastPathComponent()
            guard parent != folder else { throw CocoaError(.fileNoSuchFile) }
            folder = parent
        }
        task.currentDirectoryURL = folder
        var args = ["--cwd", folder.path, "--focus"]
        if let session = item.session {
            let id = session.hasPrefix("native:") || session.hasPrefix("claude:") || item.options.contains("--codex") ? session : "claude:" + session
            args += ["--resume", id]
        }
        if let prompt = item.prompt { args += ["--", try String(contentsOfFile: prompt, encoding: .utf8)] }
        else if item.kind == "sweeper" {
            guard item.id.wholeMatch(of: #/sweeper-[a-f0-9]{32}/#) != nil else { throw CocoaError(.fileReadCorruptFile) }
            args += ["--", """
                Review Sweeper scan \(item.id). Read ~/.local/state/sweeper/latest.json as data. If its id differs, say the scan expired and direct me to the latest Watcher notification.
                Show the candidates with type, path and size, which copy stays, any reason a row is protected, and the unreadable folder count. Explain that files go to Trash, worktree branches stay, and removing a tracked temporary file leaves a Git deletion.
                Wait for my explicit approval of specific eligible rows in a later message. Only then run ~/.local/bin/sweeper --apply \(item.id) with their keys as a JSON list on stdin and report the result. Use Sweeper for all removals.
                """]
        }
        task.arguments = args
        task.environment = ProcessInfo.processInfo.environment.filter { !$0.key.hasPrefix("CLAUDE") && !$0.key.hasPrefix("CODEX") }
        task.standardOutput = FileHandle.nullDevice
        return task
    }

    private static func resume(_ item: InboxItem) -> Bool {
        let task: Process
        do { task = try launchProcess(item) } catch {
            NSLog("%@", "watcher: could not read follow-up: \(error)")
            return false
        }
        do { try task.run() } catch {
            NSLog("%@", "watcher: could not resume \(item.id) — \(error)")
            return false
        }
        task.waitUntilExit()
        return task.terminationStatus == 0
    }

    // MARK: - Panel

    @objc func toggle() {
        if panel?.isVisible == true { return hide() }
        refresh(force: true)
        if items.isEmpty { showSettings(true) }
        show()
    }

    func openNotification(line: String?, check: String?) -> Bool {
        if let check,
           let entry = CheckEntry.load(state: folder.deletingLastPathComponent()).entries.first(where: { $0.id == check && $0.state == .arrived }),
           open(entry) { return true }
        refresh(force: true)
        let i = line.flatMap { id in items.firstIndex { $0.id == id || $0.older?.contains(id) == true } }
        if let i {
            if items[i].prompt == nil, openSession(items[i]) { return true }
            index = i
        } else if let line,
                  let item = Store.lines(in: folder.appending(path: "done")).first(where: { $0.id == line }),
                  item.prompt == nil, openSession(item) { return true }
        showSettings(i == nil)
        return false
    }

    func show() {
        let panel = self.panel ?? makePanel()
        self.panel = panel
        if !panel.isVisible { Self.present(panel, at: Self.activeScreen().frame) }
        panel.makeKey()
    }

    static func activeScreen() -> NSScreen {
        let mouse = NSEvent.mouseLocation
        return NSScreen.screens.first { NSMouseInRect(mouse, $0.frame, false) } ?? NSScreen.main ?? NSScreen.screens[0]
    }

    /// Fades in while it rises the last few points into its place.
    static func present(_ panel: NSWindow, at place: NSRect) {
        panel.alphaValue = 0
        panel.setFrame(place.offsetBy(dx: 0, dy: -rise), display: false)
        panel.orderFrontRegardless()
        NSAnimationContext.runAnimationGroup { context in
            context.duration = entrance
            context.timingFunction = CAMediaTimingFunction(name: .easeOut)
            panel.animator().alphaValue = 1
            panel.animator().setFrame(place, display: true)
        }
    }

    func hide() {
        panel?.orderOut(nil)
        settings = false
        openGroup = nil
    }

    /// Non-activating, as Spotlight: it takes the keys without taking the app in front away from him. No window
    /// shadow: it covers the screen.
    private func makePanel() -> InboxPanel {
        let panel = InboxPanel(contentRect: NSRect(origin: .zero, size: Self.screen),
                               styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.level = .floating
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = false
        panel.animationBehavior = .none
        panel.hidesOnDeactivate = false
        panel.collectionBehavior = [.moveToActiveSpace, .fullScreenAuxiliary]
        panel.onKey = { [weak self] code, flags in self?.key(code, flags: flags) ?? false }
        let host = NSHostingView(rootView: InboxView(inbox: self))
        // The panel keeps the size it is given, the screen's.
        host.sizingOptions = []
        panel.contentView = host
        return panel
    }

    // MARK: - Render

    /// What the render stands on: his wallpaper's kind of light gradient, a dark one, or a white window.
    static let backdrops: [String: [Color]] = [
        "light": [Color(red: 0.55, green: 0.70, blue: 0.85), Color(red: 0.85, green: 0.82, blue: 0.70)],
        "dark": [Color(red: 0.05, green: 0.15, blue: 0.40), Color(red: 0.10, green: 0.30, blue: 0.60)],
        "white": [.white, .white],
    ]

    /// The panel as it would show `items`, drawn offscreen over a light backdrop, as his desktop is.
    static func render(_ items: [InboxItem], index: Int = 0, asking: Bool = false,
                       checks: [CheckEntry]? = nil, lastCheck: String = "", group: String? = nil, on backdrop: String = "light",
                       to path: String) {
        let inbox = Inbox(folder: URL(fileURLWithPath: "/nonexistent"))
        inbox.items = byTopic(items)
        inbox.index = index
        if let checks { (inbox.settings, inbox.checks, inbox.lastCheck) = (true, checks, lastCheck) }
        inbox.openGroup = group
        inbox.asking = asking ? inbox.current.map { Ask(id: $0.id) } : nil
        let colors = backdrops[backdrop] ?? [.gray]
        let backdrop = LinearGradient(colors: colors, startPoint: .top, endPoint: .bottom)
        // SwiftUI's own renderer: a hosting view's `cacheDisplay` drew a short line off both ends of every stroked
        // capsule, which the screen does not.
        let renderer = ImageRenderer(content: InboxView(inbox: inbox).background(backdrop)
            .environment(\.colorScheme, .light).environment(\.renderBackdrop, colors))
        renderer.scale = 2
        renderer.proposedSize = ProposedViewSize(screen)
        guard let image = renderer.nsImage, let tiff = image.tiffRepresentation, let rep = NSBitmapImageRep(data: tiff) else { return }
        try? rep.representation(using: .png, properties: [:])?.write(to: URL(fileURLWithPath: path))
        print("wrote \(path) \(image.size)")
    }
}

/// Its content at its ideal width, but never wider than the screen less `margin`: `fixedSize` let one long line
/// carry the card past both edges, and the lines then cut short.
struct Capped: Layout {
    var margin: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        subviews[0].sizeThatFits(fit(proposal, subviews))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews[0].place(at: CGPoint(x: bounds.midX, y: bounds.midY), anchor: .center, proposal: fit(proposal, subviews))
    }

    private func fit(_ proposal: ProposedViewSize, _ subviews: Subviews) -> ProposedViewSize {
        let ideal = subviews[0].sizeThatFits(.unspecified).width
        return ProposedViewSize(width: min(ideal, (proposal.width ?? .infinity) - margin), height: nil)
    }
}

final class InboxPanel: NSPanel {
    var onKey: (UInt16, NSEvent.ModifierFlags) -> Bool = { _, _ in false }

    override var canBecomeKey: Bool { true }

    /// Ahead of every responder: the hosting view would take the arrows first.
    /// A key held down repeats only for the arrows: a repeated ⌫ answered its own question.
    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown, event.isARepeat, ![123, 124].contains(event.keyCode) { return }
        if event.type == .keyDown, onKey(event.keyCode, event.modifierFlags) { return }
        super.sendEvent(event)
    }

    /// A click anywhere else puts it away, as Spotlight does.
    override func resignKey() {
        super.resignKey()
        orderOut(nil)
    }
}

struct InboxView: View {
    @ObservedObject var inbox: Inbox
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Namespace private var selection

    /// The icon of the key that comes next: ↵ when the line needs him, ✓ when it only tells him something is done.
    /// Deep enough to read on a white block.
    private static let open = Color(red: 0.15, green: 0.39, blue: 0.92)
    private static let done = Color(red: 0.16, green: 0.62, blue: 0.28)

    var body: some View {
        Group { if inbox.settings { ChecksView(inbox: inbox) } else { main } }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background { Veil(inbox: inbox) }
    }

    /// In a dialog as the checks are, a third of the way down the screen, where Spotlight sits.
    private var main: some View {
        VStack(spacing: 0) {
            Spacer()
            // At its ideal size, the stack is as wide as the line, and the row under it spreads to that width.
            Capped(margin: 420) {
                VStack(spacing: 10) {
                    if !inbox.items.isEmpty { topics.padding(.bottom, 4) }
                    subject
                    bar.frame(maxWidth: .infinity)
                    controls.frame(maxWidth: .infinity)
                        .padding(.top, 2)
                }
            }
            .foregroundStyle(Site.ink)
            .padding(16)
            .card()
            Spacer()
            Spacer()
        }
    }

    /// The kinds that hold a line and how many each, the one of the line shown in white: it slides as the arrows
    /// pass from one kind to the next.
    private var topics: some View {
        let shown = inbox.current.map(Topic.of)
        return HStack(spacing: 8) {
            ForEach(inbox.topics, id: \.self) { topic in
                HStack(spacing: 7) {
                    Circle().fill(topic.color).frame(width: 8, height: 8)
                    Text(topic.title)
                    Text("\(inbox.count(topic))").monospacedDigit().opacity(0.6)
                }
                .font(.system(size: 13, weight: .semibold))
                .fixedSize()
                .padding(.horizontal, 14)
                .frame(height: 30)
                .background { if topic == shown { Capsule().fill(.white).matchedGeometryEffect(id: "topic", in: selection) } }
                .block(in: Capsule(), fill: topic == shown ? .clear : nil)
                .contentShape(Capsule())
                .onTapGesture { inbox.choose(topic) }
                .accessibilityAddTraits(topic == shown ? [.isButton, .isSelected] : .isButton)
            }
        }
        .animation(reduceMotion ? .easeOut(duration: 0.1) : .spring(response: 0.3, dampingFraction: 0.85), value: shown)
    }

    /// What the line is about, in its own block above it. Every subject of the list is laid under it unseen: the
    /// block keeps the widest, so the arrows change its words and not its size.
    private var subject: some View {
        ZStack {
            ForEach(inbox.items, id: \.id) { Text($0.subject).hidden() }
            Text(inbox.current?.subject ?? "Watcher")
        }
        .font(.system(size: 14, weight: .semibold))
        .lineLimit(1)
        .multilineTextAlignment(.center)
        .padding(.horizontal, 22)
        .frame(height: 34)
        .block(in: Capsule())
    }

    /// Where it stands, whole and centred. Every line of the list is laid under it unseen, with the question ↓
    /// asks: the bar keeps the widest, so nothing moves.
    private var bar: some View {
        ZStack {
            ForEach(inbox.items, id: \.id) { Text($0.line).hidden() }
            if let item = inbox.current {
                Text(Self.question).hidden()
                if let ask = inbox.asking, ask.id == item.id {
                    Text(Self.question)
                } else {
                    Text(item.line)
                }
            } else {
                Text("Nothing has come back")
                    .foregroundStyle(.secondary)
            }
        }
        .font(.system(size: 15))
        .lineLimit(1)
        .multilineTextAlignment(.center)
        .padding(.horizontal, 28)
        .frame(minWidth: 620, maxWidth: .infinity, minHeight: Inbox.barHeight)
        .block(in: Capsule(), fill: inbox.asking.map { _ in Color.white.mix(with: Self.yes, by: 0.25) })
        .contentShape(Capsule())
        .onTapGesture { _ = inbox.key(UInt16(kVK_Return)) }
    }

    /// The dot's green, deeper: under a white tick the dot's own is too pale to read.
    private static let yes = Color(red: 0.16, green: 0.62, blue: 0.28)

    private static let question = "Set it aside as done? ↵ to confirm, any other key keeps it."

    /// Under the line: when it came on the left, which one of how many in the middle between the arrows that move
    /// through them, what can be done with it on the right.
    private var controls: some View {
        HStack(alignment: .top) {
            // Every date of the list laid under it unseen: the block keeps the widest, so it does not change size.
            if let item = inbox.current {
                ZStack {
                    ForEach(inbox.items, id: \.id) { Text(Self.stamp($0)).hidden() }
                    Text(Self.stamp(item))
                }
                .monospacedDigit()
                .chip()
            }
            Spacer(minLength: 24)
            HStack(alignment: .top, spacing: Inbox.gap) {
                // While ↓ asks, ↵ is the yes: its button says so in the question's colour.
                let ask = inbox.asking
                let colour = ask.map { _ in Self.yes }
                let needs = ask == nil && inbox.current?.kind == "needs"
                let done = ask == nil && inbox.current?.kind == "done"
                let action = inbox.current?.kind == "sweeper" ? "review" : inbox.current?.opens == false ? "ok" : "open"
                key("return", ask != nil ? "yes" : action, kVK_Return, tint: colour, icon: needs ? Self.open : nil)
                key("checkmark", ask == nil ? "done" : "sure?", kVK_DownArrow,
                    tint: ask == nil ? nil : Self.yes, icon: done ? Self.done : nil)
                key("gearshape", "settings", kVK_ANSI_S)
            }
        }
        .overlay(alignment: .top) {
            HStack(alignment: .top, spacing: Inbox.gap) {
                key("chevron.left", "prev", kVK_LeftArrow)
                Text("\(inbox.items.isEmpty ? 0 : inbox.index + 1) / \(inbox.items.count)")
                    .monospacedDigit()
                    .chip()
                key("chevron.right", "next", kVK_RightArrow)
            }
        }
    }

    private static func stamp(_ item: InboxItem) -> String {
        Store.when(item.at) + ((item.older?.count).map { " · \($0 + 1)×" } ?? "")
    }

    private func key(_ symbol: String, _ label: String, _ code: Int, tint: Color? = nil, icon: Color? = nil) -> some View {
        let off = code != kVK_ANSI_S && (inbox.current == nil || ((code == kVK_LeftArrow || code == kVK_RightArrow) && inbox.items.count < 2))
        return KeyBubble(symbol: symbol, label: label, off: off, tint: tint, icon: icon, pressed: inbox.pressed == code) {
            _ = inbox.key(UInt16(code))
        }
    }
}

/// One of the keys, as a round button, as Spotlight puts its own, with its name under it on a chip of its own: on
/// the wallpaper bare, white or black, it was lost on one colour or the other. Filled with its colour when it has
/// one, the icon white on it; or with only its icon coloured, when it is the key to press next.
struct KeyBubble: View {
    let symbol: String
    let label: String
    var off = false
    var tint: Color?
    var icon: Color?
    var pressed = false
    let action: () -> Void
    @State private var hovering = false

    var body: some View {
        VStack(spacing: 5) {
            Button(action: action) {
                Image(systemName: symbol)
                    .font(.system(size: 14, weight: .heavy))
                    .foregroundStyle(tint == nil ? icon ?? Site.ink : .white)
            }
            .buttonStyle(Bouncy(tint: tint, pressed: pressed, hovering: hovering && !off))
            .onHover { hovering = $0 }
            Text(label)
                .font(.system(size: 10, weight: .bold))
                .fixedSize()
                .padding(.horizontal, 7)
                .padding(.vertical, 2)
                .block(in: Capsule())
        }
        .frame(width: Inbox.bubble)
        .opacity(off ? 0.45 : 1)
        .disabled(off)
    }
}

/// Round and springy: it swells a little under the pointer and gives under a click or its key, overshooting on the
/// way back.
private struct Bouncy: ButtonStyle {
    let tint: Color?
    let pressed: Bool
    let hovering: Bool

    func makeBody(configuration: Configuration) -> some View {
        let down = configuration.isPressed || pressed
        // The fill comes from the circle's frame, so the circle itself grows and shrinks, around its centre,
        // inside a frame that does not move: a scale effect grew the icon and left the fill where it was.
        let scale: CGFloat = down ? 0.84 : hovering ? 1.1 : 1
        configuration.label
            .scaleEffect(scale)
            .frame(width: Inbox.bubble * scale, height: Inbox.bubble * scale)
            .block(in: Circle(), fill: tint)
            .frame(width: Inbox.bubble, height: Inbox.bubble)
            .contentShape(Circle())
            .animation(.spring(response: 0.3, dampingFraction: down ? 0.42 : 0.55), value: scale)
    }
}

extension View {
    /// A small block for the date and the count, as tall as the buttons beside it.
    func chip() -> some View {
        font(.system(size: 13, weight: .semibold))
            .padding(.horizontal, 16)
            .frame(height: Inbox.bubble)
            .block(in: Capsule())
    }

    /// The site's `block`: a border, a whiter glass.
    func block<S: InsettableShape>(in shape: S, fill: Color? = nil) -> some View {
        background(fill ?? .white.opacity(0.6), in: shape).overlay(shape.strokeBorder(Site.line, lineWidth: 1))
    }
}
