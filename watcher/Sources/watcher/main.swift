import AppKit
import Carbon.HIToolbox

private nonisolated(unsafe) var toggle: (() -> Void)?

/// Carbon's `RegisterEventHotKey` rather than a global key monitor: the monitor needs Accessibility permission, this
/// needs nothing, and it consumes the chord so the app in front never sees it.
@MainActor
func registerChord() {
    var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
    InstallEventHandler(GetEventDispatcherTarget(), { _, _, _ in
        DispatchQueue.main.async { toggle?() }
        return noErr
    }, 1, &spec, nil, nil)
    var ref: EventHotKeyRef?
    let status = RegisterEventHotKey(UInt32(Inbox.chord.keyCode), Inbox.chord.modifiers,
                                     EventHotKeyID(signature: OSType(0x4543_484F), id: 1),
                                     GetEventDispatcherTarget(), 0, &ref)
    if status != noErr { NSLog("%@", "watcher: could not register \(Inbox.chord.label) (\(status)) — another app likely owns it") }
}

let args = CommandLine.arguments

if args.contains("--check-launch") { MainActor.assumeIsolated { exit(SelfCheck.launch() == 0 ? 0 : 1) } }

if args.contains("--selftest-headless") { MainActor.assumeIsolated { exit(SelfCheck.run(headless: true) == 0 ? 0 : 1) } }

if args.contains("--selftest") { MainActor.assumeIsolated { exit(SelfCheck.run() == 0 ? 0 : 1) } }

if let banner = ScriptBanner(arguments: args) { exit(banner.post() ? 0 : 1) }

// `--render <png>`: the panel offscreen, on lines that test it, and on his real checks. Never a window.
if let i = args.firstIndex(of: "--render"), i + 1 < args.count {
    MainActor.assumeIsolated {
        _ = NSApplication.shared
        let path = args[i + 1]
        func beside(_ name: String) -> String { path.replacingOccurrences(of: ".png", with: "-\(name).png") }
        func item(_ kind: String, _ subject: String, _ line: String) -> InboxItem {
            InboxItem(id: subject, at: Date().timeIntervalSince1970 * 1000 - Double(subject.count) * 3_600_000, kind: kind,
                      subject: subject, line: line, dir: "/", options: ["--resume", "x"], prompt: nil)
        }
        func tool(_ id: String, _ subject: String, _ line: String) -> InboxItem {
            InboxItem(id: id, at: Date().timeIntervalSince1970 * 1000, kind: "done", subject: subject, line: line, dir: "/", options: [], prompt: nil)
        }
        let items = [
            item("needs", "photo of her ID", "Mum sent her ID; the licence request now needs your FranceConnect login."),
            item("done", "CROUS deposit refund", "CROUS confirmed the 412 € refund, so the todo is ticked and its reply is filed with the ARPEJ papers."),
            item("done", "a line wider than the screen", String(repeating: "A finding much longer than any screen is wide. ", count: 12)),
            tool("job.backup", "backup", "The scheduled job backup keeps failing: its last run exited 1."),
            tool("trending-2026-12-22", "Trending", "Three things worth a look today."),
        ].sorted { $0.at < $1.at }
        let real = CheckEntry.load()
        Inbox.render(items, checks: real, to: path)
        Inbox.render(items, asking: true, checks: real, to: beside("asking"))
        Inbox.render(items, topic: .answers, checks: real, to: beside("answers"))
        Inbox.render(items, topic: .money, checks: real, to: beside("empty"))
        Inbox.render(items, topic: .watching, checks: real, to: beside("checks"))
        Inbox.render([], topic: .watching, checks: real, to: beside("none"))
        Inbox.render(items, topic: .watching, checks: real, on: "white", to: beside("checks-white"))
        let first = CheckGroup.of(real.entries.filter { $0.state == .waiting }).first.map { "waiting:\($0.id)" }
        Inbox.render(items, topic: .watching, checks: real, group: first, to: beside("checks-popup"))
        // His own lines: only they say whether real ones fit.
        let own = Store.fused(Store.lines(in: Store.inbox))
        for topic in Topic.allCases where own.contains(where: { Topic.of($0) == topic }) {
            Inbox.render(own, topic: topic, checks: real, to: beside("own-\(topic)"))
        }
        exit(0)
    }
}

// `--render-demo <dir>`: the README's GIF as frames, on made-up lines (Demo.swift). Never a window.
if let i = args.firstIndex(of: "--render-demo"), i + 1 < args.count {
    MainActor.assumeIsolated { Demo.render(to: URL(fileURLWithPath: args[i + 1])); exit(0) }
}

@MainActor
final class App: NSObject, NSApplicationDelegate {
    let inbox = Inbox()
    lazy var notifier = Notifier(inbox: inbox)

    func applicationDidFinishLaunching(_ note: Notification) {
        // An agent with no window is a candidate for automatic termination; that is how it would "crash" unseen.
        ProcessInfo.processInfo.disableAutomaticTermination("hotkey listener")
        ProcessInfo.processInfo.disableSuddenTermination()
        // A second copy would take the chord and stack a second menu bar item: the newer one leaves.
        let me = NSRunningApplication.current
        if NSRunningApplication.runningApplications(withBundleIdentifier: Bundle.main.bundleIdentifier ?? "")
            .contains(where: { $0 != me && ($0.launchDate ?? .distantPast) <= (me.launchDate ?? .now) }) {
            NSLog("watcher: already running")
            exit(0)
        }
        notifier.start()
        inbox.start()
        Hourly.start()
        toggle = { [inbox] in MainActor.assumeIsolated { inbox.toggle() } }
        registerChord()
    }
}

let app = NSApplication.shared
let delegate = MainActor.assumeIsolated { App() }
app.delegate = delegate
app.setActivationPolicy(.accessory)
app.run()
