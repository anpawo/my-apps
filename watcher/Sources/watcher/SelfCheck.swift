import AppKit
import Carbon.HIToolbox
import Foundation

/// `watcher --selftest`: the panel's rules against files as the checker writes them, and its entrance read frame by
/// frame on a panel put off every screen. `swift test` runs nothing without Xcode, so it is a flag.
@MainActor
enum SelfCheck {

    static func launch() -> Int {
        let folder = FileManager.default.temporaryDirectory.appending(path: "watcher-launch-\(UUID())")
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            defer { try? FileManager.default.removeItem(at: folder) }
            let prompt = folder.appending(path: "prompt")
            let text = "Fix the check.\nKeep '$HOME' and `quotes` literal."
            try text.write(to: prompt, atomically: true, encoding: .utf8)
            let stub = folder.appending(path: "vcx")
            try "#!/bin/sh\nprintf '%s\\0' \"$@\" > \"$0.args\"\n".write(to: stub, atomically: true, encoding: .utf8)
            try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: stub.path)
            for (kind, options, file, expected) in [
                ("needs", [String](), prompt.path, ["--", text]),
                ("needs", ["--resume", "native:saved"], "", ["--resume", "native:saved"]),
                ("needs", ["--resume", "legacy"], "", ["--resume", "claude:legacy"]),
                ("needs", ["--codex", "--resume", "legacy"], "", ["--resume", "legacy"]),
            ] {
                let item = InboxItem(id: "fixture", at: 0, kind: kind, subject: "Check", line: "line", dir: folder.path,
                                     options: options, prompt: file.isEmpty ? nil : file)
                let task = try Inbox.launchProcess(item)
                guard task.executableURL?.path == NSHomeDirectory() + "/.local/bin/vcx" else {
                    print("FAIL: notification launches a terminal instead of the VCX app")
                    return 1
                }
                guard task.arguments == ["--cwd", folder.path, "--focus"] + expected else {
                    print("FAIL: notification lost its conversation or task text")
                    return 1
                }
                guard task.environment != nil, task.environment!.keys.allSatisfy({ !$0.hasPrefix("CLAUDE") && !$0.hasPrefix("CODEX") }) else {
                    print("FAIL: notification inherits the launching agent's state")
                    return 1
                }
                task.executableURL = stub
                try task.run(); task.waitUntilExit()
                let captured = try String(contentsOfFile: stub.path + ".args", encoding: .utf8)
                guard task.terminationStatus == 0, captured == (["--cwd", folder.path, "--focus"] + expected).joined(separator: "\0") + "\0" else {
                    print("FAIL: notification arguments changed at the process boundary")
                    return 1
                }
            }
            print("PASS: 4 notification paths open the VCX app with their conversation and task intact")
            return missingFolder()
        } catch { print("FAIL: launcher check: \(error)"); return 1 }
    }

    private static func missingFolder() -> Int {
        let folder = FileManager.default.temporaryDirectory.appending(path: "watcher-missing-\(UUID())").resolvingSymlinksInPath()
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            defer { try? FileManager.default.removeItem(at: folder) }
            let item = InboxItem(id: "fixture", at: 0, kind: "done", subject: "Check", line: "line",
                                 dir: folder.appending(path: "deleted/worktree").path,
                                 options: ["--resume", "native:saved"], prompt: nil)
            let task = try Inbox.launchProcess(item)
            let output = Pipe()
            task.executableURL = URL(fileURLWithPath: "/bin/pwd")
            task.standardOutput = output
            task.arguments = []
            try task.run()
            task.waitUntilExit()
            let actual = String(decoding: output.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
                .trimmingCharacters(in: .whitespacesAndNewlines)
            let args = try Inbox.launchProcess(item).arguments
            guard task.terminationStatus == 0, URL(fileURLWithPath: actual).resolvingSymlinksInPath() == folder.resolvingSymlinksInPath(),
                  args == ["--cwd", folder.path, "--focus", "--resume", "native:saved"] else {
                print("FAIL: a notification from a deleted worktree cannot open its saved conversation")
                return 1
            }
            print("PASS: a notification from a deleted worktree opens from its existing parent")
            return 0
        } catch { print("FAIL: a notification from a deleted worktree could not start its launcher"); return 1 }
    }

    static func run(headless: Bool = false) -> Int {
        if headless { NSApplication.shared.setActivationPolicy(.prohibited) }
        var failures = 0
        func expect<T: Equatable>(_ got: T, _ want: T, _ what: String) {
            if got == want { print("  ok    \(what)") } else {
                print("  FAIL  \(what)\n        want \(want)\n        got  \(got)")
                failures += 1
            }
        }
        expect(launch(), 0, "Notifications open the VCX app")
        sweeper(expect)
        jobs(expect)
        scriptBanner(expect)
        inbox(expect, headless: headless)
        glass(expect)
        let at = { (h: Int, m: Int) in Calendar.current.date(bySettingHour: h, minute: m, second: 0, of: Date())! }
        expect(Hourly.slot(before: at(14, 5)), at(14, 3), "check: at 14:05 the slot owed is 14:03")
        expect(Hourly.slot(before: at(14, 6)), at(14, 6), "check: at 14:06 it is 14:06")
        if headless { expect(NSApplication.shared.windows.allSatisfy { !$0.isVisible }, true, "headless checks never display a window") }
        print(failures == 0 ? "\nall ok" : "\n\(failures) FAILED")
        return failures
    }

    private static func jobs(_ expect: (Bool, Bool, String) -> Void) {
        let installed: Set = ["job.a", "job.b"], late = Jobs.patience
        func judge(_ exits: [String: Int], _ known: [String: Jobs.Failure], _ now: Double) -> Jobs.Change {
            Jobs.judge(exits, known: known, installed: installed, now: now)
        }
        let first = judge(["job.a": 1, "job.b": Jobs.putOff], [:], 0)
        expect(first.tell.isEmpty && Array(first.failures.keys) == ["job.a"], true, "jobs: a first failure waits, a run put off for want of network is none")
        let second = judge(["job.a": 1], first.failures, late)
        expect(second.tell == ["job.a"], true, "jobs: one still failed ten minutes on is told")
        expect(judge(["job.a": 1], second.failures, late * 9).tell.isEmpty, true, "jobs: a failure is told once")
        expect(judge([:], second.failures, late * 9) == Jobs.Change(failures: second.failures), true, "jobs: one launchd does not list has not passed")
        expect(judge(["job.a": 0], second.failures, late * 9) == Jobs.Change(failures: [:], clear: ["job.a"]), true, "jobs: a run that passes clears the line")
        expect(judge(["job.a": 0], first.failures, 60).failures.isEmpty, true, "jobs: one that passes in time is never told")
        expect(Jobs.judge([:], known: second.failures, installed: [], now: 0).clear == ["job.a"], true, "jobs: a job removed takes its line along")
        expect(Jobs.exits("PID\tStatus\tLabel\n-\t1\tjob.a\n12\t-15\tjob.b\n") == ["job.a": 1, "job.b": -15], true, "jobs: launchctl's list is read")
        putOff(expect)
        let state = FileManager.default.temporaryDirectory.appending(path: "watcher-jobs-\(getpid())")
        defer { try? FileManager.default.removeItem(at: state) }
        try? Jobs.tell("job.a", exit: 3, since: 0, state: state, now: Date())
        let line = Store.lines(in: state.appending(path: "inbox")).first
        let args = line.flatMap { try? Inbox.launchProcess($0).arguments }
        expect(line?.kind == "needs" && line?.opens == true && args?.last?.contains("`job.a`") == true, true, "jobs: the line opens a session on the failed job")
    }

    private static func putOff(_ expect: (Bool, Bool, String) -> Void) {
        let exits = ["job.a": Jobs.putOff, "job.b": 1, "job.c": Jobs.putOff]
        func due(_ network: Reach.Look, waiting: [String: Double] = [:], now: Double = 0) -> [String] {
            Jobs.restarts(exits, running: ["job.c"], waiting: waiting, network: network, now: now).start
        }
        expect(due(.init(up: true, back: true)) == ["job.a"], true, "put off: the network's return starts it, not a failed job nor one already running")
        expect(due(.init(up: true)).isEmpty, true, "put off: it waits while the network was up all along")
        expect(due(.init(up: true), waiting: ["job.a": 0], now: Jobs.retryEvery) == ["job.a"], true, "put off: started again after an hour")
        expect(due(.init(), waiting: ["job.a": 0], now: Jobs.retryEvery).isEmpty, true, "put off: never started with no network")
        let once = Jobs.restarts(exits, running: [], waiting: ["job.a": 0], network: .init(up: true), now: Jobs.retryEvery).waiting
        expect(once["job.a"] == Jobs.retryEvery, true, "put off: the next hour counts from the last try")
        expect(Jobs.running("PID\tStatus\tLabel\n-\t1\tjob.a\n12\t-15\tjob.b\n") == ["job.b"], true, "put off: a job with a pid is running")
        let reach = Reach()
        reach.note(true)
        let first = reach.take()
        reach.note(false)
        let cut = reach.take()
        reach.note(true)
        expect(first == .init(up: true) && cut == .init() && reach.take() == .init(up: true, back: true) && reach.take() == .init(up: true), true,
               "put off: a return is told once, and the first network is none")
    }

    private static func scriptBanner(_ expect: (Bool, Bool, String) -> Void) {
        let plain = ScriptBanner(arguments: ["w", "--banner", "T", "B"])
        let opening = ScriptBanner(arguments: ["w", "--banner", "T", "B", "--open", "/tmp/x.err"])
        expect(plain?.target == ["job": ""] && opening?.target == ["open": "/tmp/x.err"] && ScriptBanner(arguments: ["w", "--banner", "T"]) == nil, true,
               "script banner: its click opens what the script gave")
        expect(opening.flatMap { ScriptBanner($0.info) } == opening && opening != nil, true, "script banner: read back as it was sent")
        let folder = FileManager.default.temporaryDirectory.appending(path: "watcher-threads-\(getpid())")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        func write(_ name: String, _ text: String) { try? Data(text.utf8).write(to: folder.appending(path: name + ".jsonl")) }
        write("reader", #"{"timestamp":"2026-12-22T02:00:00Z","sessionId":"r","cwd":"/r","text":"job-a job-b failed"}"#)
        write("claude", #"{"timestamp":"2026-12-22T01:00:00Z","sessionId":"c","cwd":"/c","text":"ran job-a"}"#)
        write("codex", #"{"type":"session_meta","payload":{"id":"x","cwd":"/x"}}"# + "\n" + #"{"timestamp":"2026-12-22T01:30:00Z","text":"ran job-b"}"#)
        func find(_ job: String) -> JobThread? { JobThread.find(job, in: [folder.path]) }
        expect(find("job-a") == JobThread(id: "claude:c", cwd: "/c") && find("job-b") == JobThread(id: "x", cwd: "/x") && find("job-z") == nil, true,
               "script banner: the Claude or Codex session that named the job first")
    }

    private static func sweeper(_ expect: (Bool, Bool, String) -> Void) {
        let folder = FileManager.default.temporaryDirectory.appending(path: "watcher-sweeper-\(UUID())")
        let id = "sweeper-0123456789abcdef0123456789abcdef"
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            defer { try? FileManager.default.removeItem(at: folder) }
            let inbox = Inbox(folder: folder)
            var announced: [String] = []
            inbox.notify = { announced.append($0.id) }
            inbox.refresh(force: true)
            try Data(#"{"id":"\#(id)","at":1,"kind":"sweeper","subject":"Sweeper","line":"1 eligible","dir":"/","options":[]}"#.utf8)
                .write(to: folder.appending(path: "\(id).json"))
            inbox.refresh(force: true)
            expect(inbox.current?.id == id && announced.isEmpty, true, "Sweeper scans appear in Watcher without a banner")
            var launched: [String] = []
            inbox.launch = { item in
                let task = try? Inbox.launchProcess(item)
                if task?.executableURL?.path == NSHomeDirectory() + "/.local/bin/vcx",
                   task?.arguments?.last?.contains(id) == true { launched.append(item.id) }
                return true
            }
            let opened = inbox.openNotification(line: id, check: nil)
            expect(opened && launched == [id], true, "Sweeper notification opens its scan in VCX")
            _ = inbox.key(UInt16(kVK_Return))
            expect(launched == [id, id], true, "Sweeper review opens its scan in VCX")
            expect(inbox.current?.id == id, true, "Opening Sweeper keeps the scan available for review")
        } catch { expect(false, true, "Sweeper notification fixture: \(error)") }
    }

    /// The checks' glass, in a window never shown: its backdrop takes the site's filters and the material's tints
    /// are hidden. A macOS that renames these private layers fails here, not on his screen.
    private static func glass(_ expect: (Bool, Bool, String) -> Void) {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 300, height: 200), styleMask: [.borderless], backing: .buffered, defer: false)
        let view = Glass(blur: 40, tone: Glass.matrix, radius: 14)
        view.frame = NSRect(x: 0, y: 0, width: 300, height: 200)
        window.contentView = view
        window.displayIfNeeded()
        view.layoutSubtreeIfNeeded()
        view.display()
        let layers = view.layer?.sublayers?.flatMap { $0.sublayers ?? [] } ?? []
        let backdrop = layers.first { $0.name == "backdrop" }
        let names = (backdrop?.filters ?? []).compactMap { ($0 as? NSObject)?.value(forKey: "name") as? String }
        expect(Array(names.suffix(2)) == ["cssBlur", "colorMatrix"], true, "glass: the backdrop blurs, then saturates and brightens as the site does (\(names))")
        var m = [Float](repeating: 0, count: 20)
        ((backdrop?.filters?.last as? NSObject)?.value(forKey: "inputColorMatrix") as? NSValue)?.getValue(&m, size: 80)
        expect(m == Glass.pack(Glass.matrix), true, "glass: the backdrop holds the CSS matrix as given (\(m.prefix(3)))")
        expect(layers.filter { $0 !== backdrop }.allSatisfy(\.isHidden) && layers.count > 1, true, "glass: the material's own tints are hidden")
    }

    /// The watcher's lines: in time order, ←→ wrap and take nothing away, ↵ opens and sets the line aside in `done/`
    /// once its terminal has started; ⌫ only asks, however often, and only ↵ says yes (to `done/`).
    private static func inbox(_ expect: (Bool, Bool, String) -> Void, headless: Bool) {
        let folder = FileManager.default.temporaryDirectory.appending(path: "watcher-inbox-\(getpid())")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        for (id, at) in [("b", 2), ("a", 1), ("d", 4), ("c", 3)] {
            try? Data(#"{"id":"\#(id)","at":\#(at),"kind":"done","subject":"\#(id)","line":"l","dir":"/","options":["--resume","x"]}"#.utf8)
                .write(to: folder.appending(path: "\(id).json"))
        }
        try? Data("{".utf8).write(to: folder.appending(path: ".e"))
        let inbox = Inbox(folder: folder)
        var opened: [String] = [], starts = false
        inbox.launch = { opened.append($0.id); return starts }
        let kept = { (id: String) in FileManager.default.fileExists(atPath: folder.appending(path: "done/\(id).json").path) }
        func press(_ code: Int) { _ = inbox.key(UInt16(code)) }
        inbox.refresh()
        expect(inbox.items.map(\.id) == ["a", "b", "c", "d"], true, "inbox: read in time order, a file not yet renamed in left out")
        expect(inbox.lines.map(\.id) == ["d", "c", "b", "a"] && inbox.current?.id == "d", true, "inbox: a kind shows its newest line first")
        press(kVK_LeftArrow)
        expect(inbox.current?.id == "a" && inbox.items.count == 4, true, "inbox: ← from the first wraps to the last, nothing taken")
        press(kVK_RightArrow)
        press(kVK_Return)
        expect(opened == ["d"] && inbox.items.count == 4, true, "inbox: an open whose terminal did not start keeps its line")
        starts = true
        press(kVK_Return)
        expect(inbox.items.map(\.id) == ["a", "b", "c"] && kept("d"), true, "inbox: an open that started sets its line aside as done")
        press(kVK_Delete)
        expect(inbox.items.count == 3 && inbox.asking == Inbox.Ask(id: "c"), true, "inbox: ⌫ only asks")
        press(kVK_Return)
        expect(inbox.items.map(\.id) == ["a", "b"] && kept("c") && opened.count == 2, true, "inbox: ↵ after ⌫ sets it aside as done, opening nothing")
        starts = false
        press(kVK_Delete)
        press(kVK_Escape)
        press(kVK_Return)
        expect(inbox.items.map(\.id) == ["a", "b"] && opened.count == 3, true, "inbox: Esc after ⌫ keeps it, and ↵ then opens")
        press(kVK_Delete)
        press(kVK_Delete)
        expect(inbox.items.count == 2 && inbox.asking == Inbox.Ask(id: "b") && !kept("b"), true, "inbox: ⌫ again at once (a double click, a held key) still asks")
        press(kVK_UpArrow)
        expect(inbox.settings && inbox.asking == nil, true, "inbox: ↑ passes the kinds that hold nothing, the checks aside, and drops the question")
        press(kVK_DownArrow)
        expect(inbox.topic == .answers && inbox.current?.id == "b", true, "inbox: ↓ from the checks comes back to the first kind that holds a line")
        press(kVK_Delete)
        press(kVK_Return)
        expect(inbox.items.map(\.id) == ["a"] && kept("b"), true, "inbox: only ↵ says yes")
        expect(inbox.key(UInt16(kVK_ANSI_A)), false, "inbox: a letter is left to go on")
        var announced: [String] = []
        inbox.notify = { announced.append($0.id) }
        try? Data(#"{"id":"sweeper-0123456789abcdef0123456789abcdef","at":5,"kind":"sweeper","subject":"Sweeper","line":"1 eligible","dir":"/","options":[]}"#.utf8)
            .write(to: folder.appending(path: "sweeper-0123456789abcdef0123456789abcdef.json"))
        inbox.refresh(force: true)
        expect(inbox.items.map(\.id) == ["a", "sweeper-0123456789abcdef0123456789abcdef"] && inbox.current?.id == "a" && announced.isEmpty, true,
               "inbox: a new Sweeper line is added silently and leaves the selection alone")
        starts = true
        press(kVK_DownArrow)
        press(kVK_Return)
        expect(inbox.items.map(\.id) == ["a", "sweeper-0123456789abcdef0123456789abcdef"] && opened.last == "sweeper-0123456789abcdef0123456789abcdef", true, "inbox: ↵ on a Sweeper line opens its review and keeps the line")
        Store.take("sweeper-0123456789abcdef0123456789abcdef", in: folder)
        inbox.refresh(force: true)
        for (id, at) in [("r2", 7), ("r1", 6), ("r3", 8)] {
            try? Data(#"{"id":"\#(id)","at":\#(at),"kind":"needs","subject":"mac-recon","line":"\#(id)","dir":"/","options":[]}"#.utf8)
                .write(to: folder.appending(path: "\(id).json"))
        }
        inbox.refresh(force: true)
        expect(inbox.items.map(\.id) == ["a", "r3"] && inbox.items.last?.older == ["r1", "r2"], true,
               "inbox: lines of one subject show once, the newest")
        expect(inbox.topic == .answers && inbox.count(.needs) == 1, true, "inbox: a line of another kind is counted, the kind shown stays")
        expect(inbox.order == [.needs, .answers, .watching], true, "inbox: the kinds that hold a line come first, then the checks, no empty one")
        let none = Inbox(folder: folder.appending(path: "none"))
        expect(none.order == [.needs, .watching], true, "inbox: the kind shown stays in the side bar when it empties")
        none.choose(.watching)
        expect(none.order == [.watching], true, "inbox: only the checks are left when no line waits")
        press(kVK_UpArrow)
        press(kVK_Delete)
        press(kVK_Return)
        expect(inbox.items.map(\.id) == ["a"] && kept("r1") && kept("r2") && kept("r3"), true, "inbox: setting the fused line aside takes them all")
        expect(inbox.topic == .answers, true, "inbox: a kind emptied gives way to the first that holds a line")
        func line(_ id: String, _ subject: String, _ entries: [String]? = nil, kind: String = "needs") -> InboxItem {
            InboxItem(id: id, at: 0, kind: kind, subject: subject, line: "", dir: "/", options: [], prompt: nil, entries: entries)
        }
        expect([line("recon-mac-0a1b2c", "Mac recon, start of day"), line("recon-mac-3d4e5f", "Mac recon, end of day"),
                line("plan-2026-11-21", "Allocation"), line("plan-2026-11-22", "Allocation, again"),
                line("aaaaaa", "Task 2 slot 06:02", ["e1"]), line("bbbbbb", "Task 2 slot 07:12", ["e2"]),
                line("check-e3", "Restart worker", ["e3"]), line("check-e4", "BofA notices", ["e4"])]
                .map(Store.kind) ==
               ["tool recon-mac", "tool recon-mac", "tool plan", "tool plan", "Task 2 slot", "Task 2 slot", "Restart worker", "BofA notices"], true, "inbox: one kind, one line: a tool's by its id, a follow-up's without its clock time")
        expect([line("job.backup", ""), line("audit-20261222", ""), line("trending-2026-12-22-20h", "", kind: "done"),
                line("scout-hypecheck-2026-12-22-18h", "", kind: "done"), line("stock-2026-11-18", "", kind: "done"),
                line("sweeper-0a1b2c", "", kind: "sweeper"), line("autoship-2037", ""), line("6dda69", "", ["e"], kind: "done"),
                line("audit-e3", "", ["e3"])].map(Topic.of)
               == [.errors, .errors, .news, .news, .money, .upkeep, .needs, .answers, .needs], true,
               "topics: a tool's line goes to its kind, any other by whether it waits on him")
        do {
            let records = FileManager.default.temporaryDirectory.appending(path: "watcher-native-\(getpid())")
            let saved = Store.nativeRecords
            defer { Store.nativeRecords = saved; try? FileManager.default.removeItem(at: records) }
            try? FileManager.default.createDirectory(at: records.appending(path: "f"), withIntermediateDirectories: true)
            for record in ["R1", "R2"] {
                try? Data(#"{"threadId":"claude:t-1","rows":[]}"#.utf8).write(to: records.appending(path: "f/\(record).json"))
            }
            Store.nativeRecords = [records]
            func resuming(_ id: String, _ subject: String, _ session: String) -> InboxItem {
                InboxItem(id: id, at: 0, kind: "needs", subject: subject, line: "", dir: "/", options: ["--resume", session], prompt: nil, entries: ["e"])
            }
            let kinds = [resuming("aaaaaa", "Recon breaks", "native:R1"), resuming("bbbbbb", "Ask Bas", "native:R2"),
                         resuming("cccccc", "Recon rerun", "claude:t-1"), resuming("dddddd", "Other", "native:R9")].map(Store.kind)
            expect(kinds == ["conversation t-1", "conversation t-1", "conversation t-1", "conversation native:R9"], true,
                   "inbox: follow-ups of one conversation are one line, whatever their subject and record")
        }
        let state = FileManager.default.temporaryDirectory.appending(path: "watcher-checks-\(getpid())")
        try? FileManager.default.createDirectory(at: state.appending(path: "fired"), withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: state) }
        try? FileManager.default.createDirectory(at: state.appending(path: "checks"), withIntermediateDirectories: true)
        try? Data(#"{"id":"w","name":"W","chat":"Maman","since":5}"#.utf8).write(to: state.appending(path: "checks/w.json"))
        try? Data(#"{"id":"a","name":"A","cmd":"x","since":1,"fired":{"at":9}}"#.utf8).write(to: state.appending(path: "fired/a.json"))
        try? Data(#"{"id":"d","name":"D","chat":"Maman","since":1,"dropped":3}"#.utf8).write(to: state.appending(path: "fired/d.json"))
        let checks = CheckEntry.load(state: state)
        expect(checks.entries.map { "\($0.id)\($0.state.rawValue)" } == ["wwaiting", "ddropped", "aarrived"], true,
               "checks: waiting, then dropped, then arrived, a dropped one marked")
        expect(checks.entries.map(\.channel) == [.whatsapp, .whatsapp, .command], true, "checks: a chat is WhatsApp, a cmd a command")
        func parts(_ name: String, _ who: String?) -> [String]? {
            CheckEntry(id: "p", name: name, who: who, watching: "", channel: .gmail, state: .waiting, at: 0).parts.map { [$0.before, $0.who, $0.after] }
        }
        expect(checks.entries.map(\.who) == ["Maman", "Maman", nil] && parts("Claude invoice for Caroline", "caroline") == ["Claude invoice for ", "Caroline", ""]
               && parts("who redoes the poster", "EIP") == ["", "EIP", " who redoes the poster"] && parts("Windows session rename", nil) == nil, true,
               "checks: the one awaited from, a chat's title by default, pilled where the name says it, else in front")
        func logo(_ channel: CheckEntry.Channel, _ how: String) -> String {
            CheckEntry(id: "l", name: "", who: nil, watching: how, channel: channel, state: .waiting, at: 0).logo
        }
        expect(logo(.whatsapp, "") == "whatsapp" && logo(.gmail, "") == "gmail" && logo(.command, "mo@ inbox: a BofA reply") == "outlook"
               && logo(.command, "ssh to mo-recon") == "server.rack" && logo(.command, "a quiet Mac") == "terminal"
               && logo(.outlook, "") == "outlook" && logo(.page, "") == "globe" && logo(.github, "") == "github" && logo(.timer, "") == "clock", true,
               "checks: each shows the logo of what it reads, a command's by a word of its how")
        let missing = (["whatsapp", "gmail", "terminal", "globe", "github", "datadog"] + CheckEntry.logos.map(\.1)).filter {
            Bundle.main.url(forResource: $0, withExtension: "png", subdirectory: "logos") == nil && NSImage(systemSymbolName: $0, accessibilityDescription: nil) == nil
        }
        expect(missing.isEmpty, true, "checks: every logo is in the app or among the SF Symbols \(missing)")
        func entry(_ id: String, _ channel: CheckEntry.Channel, _ group: String?) -> CheckEntry {
            CheckEntry(id: id, name: id, who: nil, watching: "", channel: channel, state: .waiting, at: 0, group: group)
        }
        let groups = CheckGroup.of([entry("1", .gmail, nil), entry("2", .github, "datadog"), entry("3", .outlook, "s14 recon"),
                                    entry("4", .command, "s14-prs"), entry("5", .gmail, "Jobs"), entry("6", .outlook, "s14 teams"),
                                    entry("7", .gmail, "job applications")])
        expect(groups.map { "\($0.title) \($0.logos.joined(separator: "+")) \($0.entries.count)" }
               == ["Datadog github+datadog 1", "S14 outlook 3", "Jobs gmail 2", "Other gmail 1"], true,
               "checks: one tile per first word of the group, its most read logo, then its own, Other last")
        let watcher = Inbox(folder: state.appending(path: "inbox"))
        expect(watcher.key(UInt16(kVK_ANSI_S)) && watcher.settings && watcher.checks.count == 3, true, "inbox: S shows the checks")
        expect(watcher.key(UInt16(kVK_RightArrow)), false, "inbox: in the checks, other keys go on")
        watcher.openGroup = "waiting:other"
        expect(watcher.key(UInt16(kVK_Escape)) && watcher.settings && watcher.openGroup == nil, true, "inbox: Esc in a tile's popup closes the popup alone")
        expect(watcher.key(UInt16(kVK_Escape)) && !watcher.settings, true, "inbox: Esc in the checks closes Watcher")
        _ = watcher.key(UInt16(kVK_ANSI_S))
        expect(watcher.key(UInt16(kVK_ANSI_K), flags: [.command, .option]) && !watcher.settings, true,
               "inbox: ⌘⌥K come in as a plain key closes Watcher, as the hot key does")
        // Add back runs the real checker, on this folder: the fixture has no todo, so nothing leaves the Mac.
        setenv("AWAIT_STATE", state.path, 1)
        _ = watcher.key(UInt16(kVK_ANSI_S))
        watcher.addBack(checks.entries[2]) // it left no line: watched again
        expect(watcher.checks.first.map { "\($0.id)\($0.state.rawValue)" } == "awaiting", true, "checks: Add back shows it waiting at once")
        let given = Date().addingTimeInterval(10)
        while Date() < given, !FileManager.default.fileExists(atPath: state.appending(path: "checks/a.json").path) {
            RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        }
        RunLoop.main.run(until: Date().addingTimeInterval(0.2))
        unsetenv("AWAIT_STATE")
        let disk = CheckEntry.load(state: state).entries
        expect(disk.first { $0.id == "a" }?.state == .waiting && watcher.checks == disk, true,
               "checks: Add back has the checker watch it again, and the list is read back from disk")
        expect(disk.filter { $0.id == "a" }.map(\.state) == [.waiting, .arrived], true, "checks: Add back keeps it under done too")
        // A check whose follow-up left a line he set aside: Add back brings the line back, shown, and watches nothing.
        try? FileManager.default.createDirectory(at: state.appending(path: "inbox/done"), withIntermediateDirectories: true)
        try? Data(#"{"id":"b","name":"B","cmd":"x","since":1,"fired":{"at":8}}"#.utf8).write(to: state.appending(path: "fired/b.json"))
        try? Data(#"{"id":"r","at":8,"kind":"needs","subject":"B","line":"L","dir":"/","options":["--resume","s"],"entries":["b"]}"#.utf8)
            .write(to: state.appending(path: "inbox/done/r.json"))
        expect(watcher.settings, true, "checks: still on the watch list before Add back")
        watcher.addBack(CheckEntry.load(state: state).entries.first { $0.id == "b" }!)
        expect(watcher.current?.id == "r" && !watcher.settings && !FileManager.default.fileExists(atPath: state.appending(path: "checks/b.json").path), true,
               "checks: Add back brings back the line its follow-up left, shown, and watches nothing again")
        // A check clicked: the session its follow-up ended in, else the one that asked; raised while it runs, else
        // resumed in the folder its transcript names.
        let claude = state.appending(path: "claude"), real = Store.claude
        try? FileManager.default.createDirectory(at: claude.appending(path: "projects/p"), withIntermediateDirectories: true)
        try? FileManager.default.createDirectory(at: claude.appending(path: "sessions"), withIntermediateDirectories: true)
        try? Data(#"{"type":"summary"}\#n{"cwd":"/tmp/a \"b\"","sessionId":"asked"}"#.utf8).write(to: claude.appending(path: "projects/p/asked.jsonl"))
        try? Data(#"{"pid":\#(getpid()),"sessionId":"live"}"#.utf8).write(to: claude.appending(path: "sessions/\(getpid()).json"))
        Store.claude = claude
        var resumed: [String] = [], raised: [Store.Open] = []
        watcher.launch = { resumed = [$0.dir] + $0.options; return true }
        watcher.focus = { raised.append($0) }
        try? Data(#"{"id":"c","name":"C","cmd":"x","since":1,"fired":{"at":7},"session":"asked"}"#.utf8).write(to: state.appending(path: "fired/c.json"))
        let c = CheckEntry.load(state: state).entries.first { $0.id == "c" }!
        watcher.open(c)
        expect(resumed == ["/tmp/a \"b\"", "--resume", "asked"] && raised.isEmpty, true, "checks: a click resumes the session that asked, in its folder")
        resumed = []
        let resumedCheck = watcher.openNotification(line: nil, check: c.id)
        expect(resumedCheck && resumed == ["/tmp/a \"b\"", "--resume", "asked"] && !watcher.settings, true,
               "notifications: an arrival click resumes the session that asked")
        try? Data(#"{"id":"f","at":9,"kind":"done","subject":"C","line":"L","dir":"/","options":["--resume","live"],"entries":["c"]}"#.utf8)
            .write(to: state.appending(path: "inbox/done/f.json"))
        watcher.open(c)
        expect(raised == [.pid(getpid())] && resumed.count == 3, true, "checks: a click raises the session its follow-up ended in, still running")
        // The same session open in a VCX window: that window comes up, from its check or its line, and no second one opens.
        let (vcx, frontends) = (Store.vcx, Store.vcxFrontends)
        Store.vcx = claude
        Store.vcxFrontends = { [getpid()] }
        try? Data(#"{"sessions":[{"pid":\#(getpid()),"sessionId":"W","threadId":"claude:live"}]}"#.utf8).write(to: claude.appending(path: "\(getpid()).json"))
        raised = []
        watcher.open(c)
        expect(raised == [.vcx("W")] && resumed.count == 3, true, "checks: a click raises the VCX window holding its session")
        let lines = state.appending(path: "lines")
        try? FileManager.default.createDirectory(at: lines, withIntermediateDirectories: true)
        try? Data(#"{"id":"g","at":1,"kind":"done","subject":"G","line":"L","dir":"/","options":["--resume","live"]}"#.utf8).write(to: lines.appending(path: "g.json"))
        try? Data(#"{"id":"h","at":2,"kind":"done","subject":"H","line":"L","dir":"/","options":["--resume","other"]}"#.utf8).write(to: lines.appending(path: "h.json"))
        let lineInbox = Inbox(folder: lines)
        var lineOpened: [String] = []
        lineInbox.launch = { lineOpened.append($0.id); return true }
        lineInbox.focus = { raised.append($0) }
        lineInbox.refresh()
        _ = lineInbox.key(UInt16(kVK_RightArrow))
        _ = lineInbox.key(UInt16(kVK_Return))
        expect(raised == [.vcx("W"), .vcx("W")] && lineOpened.isEmpty && lineInbox.items.map(\.id) == ["h"], true,
               "inbox: ↵ on a line whose session is open raises its window and sets the line aside")
        _ = lineInbox.key(UInt16(kVK_Return))
        expect(lineOpened == ["h"] && raised.count == 2, true, "inbox: ↵ on a line whose session is not open resumes it in a new window")
        // The same session in another window, its record in a folder apart from the terminal sessions'.
        let moved = state.appending(path: "vcx")
        try? FileManager.default.createDirectory(at: moved, withIntermediateDirectories: true)
        try? Data(#"{"sessions":[{"pid":\#(getpid()),"sessionId":"R","threadId":"claude:live"}]}"#.utf8).write(to: moved.appending(path: "\(getpid()).json"))
        Store.vcx = moved
        raised = []
        watcher.open(c)
        expect(raised == [.vcx("R")] && resumed.count == 3, true, "checks: a click raises the VCX window holding its session, in its own folder")
        raised = []
        let focusedCheck = watcher.openNotification(line: nil, check: c.id)
        expect(focusedCheck && raised == [.vcx("R")] && !watcher.settings, true, "notifications: an arrival click raises its existing follow-up window")
        let nativeRecords = Store.nativeRecords
        try? FileManager.default.createDirectory(at: moved.appending(path: "native"), withIntermediateDirectories: true)
        try? Data(#"{"threadId":"claude:live"}"#.utf8).write(to: moved.appending(path: "native/N.json"))
        Store.nativeRecords = [moved]
        try? Data(#"{"id":"f","at":9,"kind":"done","subject":"C","line":"L","dir":"/","options":["--resume","native:N"],"entries":["c"]}"#.utf8)
            .write(to: state.appending(path: "inbox/done/f.json"))
        raised = []
        let focusedLine = watcher.openNotification(line: "f", check: nil)
        expect(focusedLine && raised == [.vcx("R")] && !watcher.settings, true, "notifications: a set-aside follow-up still raises its VCX window")
        try? Data(#"{"id":"retry","at":10,"kind":"needs","subject":"Retry","line":"L","dir":"/","options":["--resume","live"],"prompt":"/retry"}"#.utf8)
            .write(to: state.appending(path: "inbox/retry.json"))
        let openedRetry = watcher.openNotification(line: "retry", check: nil)
        expect(!openedRetry && watcher.current?.id == "retry" && resumed.count == 3 && raised == [.vcx("R")], true,
               "notifications: a failed follow-up opens its line for review before retrying")
        Store.nativeRecords = nativeRecords
        (Store.vcx, Store.vcxFrontends) = (vcx, frontends)
        Store.claude = real
        press(kVK_Delete)
        press(kVK_Return)
        expect(inbox.items.isEmpty && kept("a"), true, "inbox: the last line set aside leaves none")
        var noon = DateComponents(calendar: .current, year: 2026, month: 10, day: 14, hour: 12)
        let now = noon.date!
        noon.hour = 9; noon.minute = 5
        let morning = noon.date!.timeIntervalSince1970 * 1000
        expect(Store.when(morning, now: now) == "09h05" && Store.when(morning - 86_400_000, now: now) == "13/10 09h05", true,
               "inbox: today's line by its hour, written 09h05; an older one with its day")

        guard !headless else { return }
        // The entrance, read at every frame on a panel put off every screen, where nothing of it can be seen.
        NSApplication.shared.setActivationPolicy(.accessory)
        let panel = NSPanel(contentRect: NSRect(x: 0, y: 0, width: 400, height: 100),
                            styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        let place = NSRect(x: -30000, y: -30000, width: 400, height: 100)
        Inbox.present(panel, at: place)
        var alphas: [CGFloat] = [], ys: [CGFloat] = []
        let end = Date().addingTimeInterval(Inbox.entrance + 0.15)
        while Date() < end {
            RunLoop.main.run(until: Date().addingTimeInterval(1.0 / 120))
            alphas.append(panel.alphaValue)
            ys.append(panel.frame.minY)
        }
        panel.orderOut(nil)
        let oneWay = zip(alphas, alphas.dropFirst()).allSatisfy { $0 <= $1 } && zip(ys, ys.dropFirst()).allSatisfy { $0 <= $1 }
        print("        entrance: \(Set(alphas).count) alphas, \(Set(ys).count) heights over \(alphas.count) frames")
        expect(oneWay && alphas.last == 1 && ys.last == place.minY && Set(ys).count > 3 && Set(alphas).count > 3, true,
               "inbox: fades in while it rises into its place, in steps, each going one way only")
    }
}
