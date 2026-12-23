import AppKit
import Carbon.HIToolbox
import QuartzCore
import SwiftUI

/// What the watcher found, counted in the menu bar and shown by kind on ⌘⌥K, Spotlight-like. Arrows only move, so
/// what was skipped stays; a line goes once it is opened (its session resumed in a terminal) or set aside with ⌫.
/// At 0 it opens on the checks.
@MainActor
final class Inbox: NSObject, ObservableObject {

    static let chord = (keyCode: UInt16(kVK_ANSI_K), modifiers: UInt32(cmdKey | optionKey), label: "⌘⌥K")
    /// Watcher covers the screen, under the dialog's veil; a render takes the main screen's size.
    static var screen: CGSize { NSScreen.main?.frame.size ?? CGSize(width: 1470, height: 956) }
    /// It fades in while rising these last points into its place.
    static let rise: CGFloat = 14
    static let entrance: TimeInterval = 0.22

    @Published private(set) var items: [InboxItem] = []
    /// The kind shown, and which of its lines is chosen.
    @Published private(set) var topic = Topic.needs
    @Published private(set) var index = 0
    var lines: [InboxItem] { lines(topic) }
    var current: InboxItem? { lines.indices.contains(index) ? lines[index] : nil }
    /// The checks of the hourly watcher, instead of lines.
    var settings: Bool { topic == .watching }
    /// The kind S goes back to from the checks.
    private var back = Topic.needs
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
        items = Store.fused(Store.lines(in: folder))
        // On screen, a kind that empties stays: he may be reading it.
        if panel?.isVisible != true, lines.isEmpty, !settings { topic = home }
        index = lines.firstIndex { $0.id == was } ?? min(index, max(lines.count - 1, 0))
        status?.button?.image = Self.badge(items.count)
        if loaded {
            items.filter { $0.kind != "sweeper" && !known.contains($0.id) }.forEach { notify?($0) }
        }
        loaded = true
    }

    /// Newest first.
    func lines(_ topic: Topic) -> [InboxItem] { items.filter { Topic.of($0) == topic }.reversed() }

    func count(_ topic: Topic) -> Int {
        topic == .watching ? checks.filter { $0.state == .waiting }.count : lines(topic).count
    }

    /// The kinds that hold a line, on top of the side bar.
    var pinged: [Topic] { Topic.allCases.filter { !lines($0).isEmpty } }

    /// The side bar from top to bottom: the kinds that hold a line, the checks, then the kinds that hold none.
    var order: [Topic] {
        let pinged = pinged
        return pinged + [.watching] + Topic.allCases.filter { $0 != .watching && !pinged.contains($0) }
    }

    private var home: Topic { pinged.first ?? .needs }

    func choose(_ topic: Topic) {
        if topic == .watching {
            if !settings { back = self.topic }
            loadChecks()
        }
        asking = nil
        openGroup = nil
        self.topic = topic
        index = 0
    }

    func choose(line id: String) {
        guard let item = items.first(where: { $0.id == id || $0.older?.contains(id) == true }) else { return }
        choose(Topic.of(item))
        index = lines.firstIndex { $0.id == item.id } ?? 0
    }

    /// The next kind that holds a line, or the checks.
    private func stepTopic(_ by: Int) {
        let all = order
        var i = all.firstIndex(of: topic)!
        repeat { i = (i + by + all.count) % all.count } while all[i] != .watching && lines(all[i]).isEmpty
        choose(all[i])
    }

    func loadChecks() {
        (checks, lastCheck) = CheckEntry.load(state: folder.deletingLastPathComponent())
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

    /// ⌫ asked to set the chosen line aside as done. Only ↵ (or the yes button) says yes: the same key twice, a double
    /// click, a key held down only ask again. Any other key keeps the line as it is.
    struct Ask: Equatable {
        let id: String
    }
    @Published private(set) var asking: Ask?
    /// The key just pressed on the keyboard, for a moment: its button gives under it, as under a click.
    @Published private(set) var pressed: Int?

    /// Every key the panel takes, and what each button sends; the others go on. ↵ opens, or says yes to a question;
    /// ↑↓ change kind, ←→ line, and keep every line; ⌫ asks to set the chosen one aside as done (`done/`, still on disk).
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
            case kVK_ANSI_S: if items.isEmpty { hide() } else { choose(lines(back).isEmpty ? home : back) }
            case kVK_Escape: hide()
            case kVK_UpArrow: stepTopic(-1)
            case kVK_DownArrow: stepTopic(1)
            default: return false
            }
            return true
        }
        let was = asking
        asking = nil
        switch Int(code) {
        case kVK_ANSI_S: choose(.watching)
        case kVK_Escape: if was == nil { hide() }
        case kVK_UpArrow: stepTopic(-1)
        case kVK_DownArrow: stepTopic(1)
        case kVK_LeftArrow: step(-1)
        case kVK_RightArrow: step(1)
        case kVK_Return, kVK_ANSI_KeypadEnter:
            if let was, let item = current, was.id == item.id { take(item) } else { openCurrent() }
        case kVK_Delete: if let item = current { asking = Ask(id: item.id) }
        default: return false
        }
        let code = Int(code)
        pressed = code
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { [weak self] in
            if self?.pressed == code { self?.pressed = nil }
        }
        return true
    }

    /// Add back on a check done: the newest line its follow-up left, set aside or not, is shown among the lines, ↵ away
    /// from its session. A check that left none (a quiet follow-up, a command of its own) is watched again instead.
    func addBack(_ check: CheckEntry) {
        let from = { (folder: URL) in Store.lines(in: folder).last { $0.entries?.contains(check.id) == true }?.id }
        guard let line = from(folder) ?? from(folder.appending(path: "done")).flatMap({ Store.restore($0, in: folder) ? $0 : nil })
        else { return again(check) }
        refresh(force: true)
        choose(line: line)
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
        guard !lines.isEmpty else { return }
        index = (index + by + lines.count) % lines.count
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
        if items.isEmpty { hide() } else if lines.isEmpty { choose(home) }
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
        choose(items.isEmpty ? .watching : home)
        show()
    }

    func openNotification(line: String?, check: String?) -> Bool {
        if let check,
           let entry = CheckEntry.load(state: folder.deletingLastPathComponent()).entries.first(where: { $0.id == check && $0.state == .arrived }),
           open(entry) { return true }
        refresh(force: true)
        let shown = line.flatMap { id in items.first { $0.id == id || $0.older?.contains(id) == true } }
        if let shown {
            if shown.prompt == nil, openSession(shown) { return true }
        } else if let line,
                  let item = Store.lines(in: folder.appending(path: "done")).first(where: { $0.id == line }),
                  item.prompt == nil, openSession(item) { return true }
        if let shown { choose(line: shown.id) } else { choose(.watching) }
        return false
    }

    func show() {
        if !settings { loadChecks() }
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
        if settings { choose(home) }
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
    static func render(_ items: [InboxItem], topic: Topic? = nil, asking: Bool = false,
                       checks: (entries: [CheckEntry], last: String), group: String? = nil, on backdrop: String = "light",
                       to path: String) {
        let inbox = Inbox(folder: URL(fileURLWithPath: "/nonexistent"))
        inbox.items = items
        inbox.topic = topic ?? inbox.home
        (inbox.checks, inbox.lastCheck) = checks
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

final class InboxPanel: NSPanel {
    var onKey: (UInt16, NSEvent.ModifierFlags) -> Bool = { _, _ in false }

    override var canBecomeKey: Bool { true }

    /// Ahead of every responder: the hosting view would take the arrows first.
    /// A key held down repeats only for the arrows: a repeated ⌫ answered its own question.
    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown, event.isARepeat, !(123...126).contains(event.keyCode) { return }
        if event.type == .keyDown, onKey(event.keyCode, event.modifierFlags) { return }
        super.sendEvent(event)
    }

    /// A click anywhere else puts it away, as Spotlight does.
    override func resignKey() {
        super.resignKey()
        orderOut(nil)
    }
}
