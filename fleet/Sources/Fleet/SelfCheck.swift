import AppKit
import Carbon.HIToolbox
import Foundation

/// `fleet --selftest`. The pieces of this app whose rules only ever meet at runtime — whether a
/// sub-agent is still working, which sessions are ghosts — read from files written by something
/// else, so checked against files rather than mocks.
@MainActor
enum SelfCheck {

    static func run() -> Int {
        var failures = 0
        func expect<T: Equatable>(_ got: T, _ want: T, _ what: String) {
            if got == want { print("  ok    \(what)") } else {
                print("  FAIL  \(what)\n        want \(want)\n        got  \(got)")
                failures += 1
            }
        }

        subagents(expect)
        cutLine(expect)
        queuedPrompt(expect)
        freshSession(expect)
        rescuedBinding(expect)
        twinBinding(expect)
        twinStates(expect)
        vcxWaiting(expect)
        heldPrompt(expect)
        ghosts(expect)
        ports(expect)
        reels(expect)
        crons(expect)
        judging(expect)
        repairs(expect)
        money(expect)
        plugins(expect)
        grid(expect)
        projects(expect)
        ProjectGroupingCheck.run(expect)
        reads(expect)
        codexRollout(expect)
        codexBinding(expect)
        vcx(expect)
        vcxStateRoot(expect)
        diskGrowth(expect)
        diskRefresh(expect)
        sleepGuard(expect)

        print(failures == 0 ? "\nall ok" : "\n\(failures) FAILED")
        return failures
    }

    private static func sleepGuard(_ expect: (Bool, Bool, String) -> Void) {
        expect(SleepGuard.allowed(networkUp: true, onAC: false, battery: 11), true, "sleep guard: holds on battery above 10%")
        expect(SleepGuard.allowed(networkUp: true, onAC: false, battery: 10), false, "sleep guard: lets it sleep at 10%")
        expect(SleepGuard.allowed(networkUp: true, onAC: true, battery: 5), true, "sleep guard: holds on the charger whatever the battery")
        expect(SleepGuard.allowed(networkUp: false, onAC: true, battery: 90), false, "sleep guard: lets it sleep without Wi-Fi or Ethernet")
        expect(SleepGuard.working(.running) && !SleepGuard.working(.ready) && !SleepGuard.working(.awaitingAnswer), true,
               "sleep guard: a session at its prompt or waiting on you is no task")
    }

    /// A child that grew is named, its parent only for what grew beside it, and the free space
    /// no folder accounts for comes last.
    private static func diskGrowth(_ expect: (String, String, String) -> Void) {
        let gb: Int64 = 1_000_000_000 / 1024
        let old = ["/Library": 10 * gb, "/Library/A": 2 * gb, "/Library/B": 1 * gb]
        let new = ["/Library": 16 * gb, "/Library/A": 3 * gb, "/Library/B": gb + gb / 10, "/Library/C": 2 * gb]
        let rows = DiskGrowth.growth(from: old, to: new, freeDrop: 7 * gb * 1024)
            .map { "\($0.path) \(($0.bytes + 50_000_000) / 100_000_000)" }.joined(separator: ", ")
        expect(rows, "/Library 30, /Library/C 20, /Library/A 10, System, snapshots, other 10", "disk growth: deepest first, parent's rest, unexplained")
    }

    private static func diskRefresh(_ expect: (Bool, Bool, String) -> Void) {
        let minute: TimeInterval = 60
        let reclaimed: Int64 = 2_000_000_000
        expect(DiskGrowth.scanDue(elapsed: 5 * minute, freeChange: reclaimed), true,
               "disk growth refreshes after space is reclaimed")
        expect(DiskGrowth.scanDue(elapsed: 5 * minute, freeChange: -reclaimed), true,
               "disk growth refreshes after space is consumed")
        expect(DiskGrowth.scanDue(elapsed: minute / 2, freeChange: reclaimed), false,
               "disk growth limits scans during large writes")
        expect(DiskGrowth.scanDue(elapsed: 59 * minute, freeChange: 0), false,
               "disk growth retains hourly scans without a large change")
        expect(DiskGrowth.scanDue(elapsed: 60 * minute, freeChange: 0), true,
               "disk growth scans hourly without a large change")
    }

    private static func vcxStateRoot(_ expect: (Bool, Bool, String) -> Void) {
        let parent = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString).path
        let legacy = parent + "/cx", current = parent + "/vcx"
        defer { try? FileManager.default.removeItem(atPath: parent) }
        try! FileManager.default.createDirectory(atPath: current, withIntermediateDirectories: true)
        expect(VCX.stateRoot(in: parent) == current, true,
               "VCX reads the current state directory after migration")
        try! FileManager.default.createDirectory(atPath: legacy, withIntermediateDirectories: true)
        expect(VCX.stateRoot(in: parent) == legacy, true,
               "VCX reads the legacy state directory while both directories exist")
        try! FileManager.default.removeItem(atPath: legacy)
        try! FileManager.default.createSymbolicLink(atPath: legacy, withDestinationPath: "vcx")
        expect(VCX.stateRoot(in: parent) == current, true,
               "VCX follows the current state directory once the legacy name is a link")
        try! FileManager.default.removeItem(atPath: legacy)
        expect(VCX.stateRoot(in: parent) == current, true,
               "VCX keeps the current state directory after the compatibility link is removed")
    }

    private static func vcx(_ expect: (Bool, Bool, String) -> Void) {
        var record: [String: Any] = ["pid": 42, "startedAt": 100, "cwd": "/tmp/project", "state": "ready",
                                     "prompt": "Fix the layout", "lastPromptAt": 105.0, "updatedAt": 110.0,
                                     "preview": [["kind": "user", "text": "Fix the layout"],
                                                 ["kind": "tool", "text": "swift build"],
                                                 ["kind": "assistant", "text": "Fixed"]]]
        let data = try! JSONSerialization.data(withJSONObject: record)
        record = try! JSONSerialization.jsonObject(with: data) as! [String: Any]
        func read(_ pid: pid_t = 42, _ started: UInt64 = 100) -> Session? {
            VCX.session(record, pid: pid, startedAt: started, path: "/tmp/42.json")
        }
        let session = read()
        expect(session?.proc.vcx == true && session?.proc.tty == "" && session?.state == .ready,
               true, "VCX: a native window is a ready session without a terminal")
        expect(session?.topic == "layout" && session?.steps.map(\.text) == ["Fix the layout", "swift build", "Fixed"],
               true, "VCX: the card summarizes the task and keeps its conversation data")
        expect(session?.lastTouched == Date(timeIntervalSince1970: 105), true,
               "VCX: prompt time sorts the native card with terminal sessions")
        record["prompt"] = "Please investigate why the native VCX window has a very long prompt instead of a short card name"
        let unnamed = read()
        expect((unnamed?.label ?? unnamed?.topic ?? "").split(whereSeparator: \.isWhitespace).count <= 3, true,
               "VCX: an unavailable short-name generator never displays the full prompt")
        expect(VCX.shortTitle("Please inspect the windows and fix the session labels").contains("please"), false,
               "VCX: local titles name the task instead of keeping the prompt's opening words")
        expect(VCX.shortTitle("").split(whereSeparator: \.isWhitespace).count <= 3, true,
               "VCX: an empty prompt still has a short name")
        expect(VCX.shortTitle("Plan a trip to New York City and Los Angeles").split(whereSeparator: \.isWhitespace).count <= 3, true,
               "VCX: names spanning several words still fit the three-word limit")
        Session.labels["/tmp/42.json"] = "Old cached name"
        record["context"] = "  Fix Fleet names\n"
        expect(read()?.label == "Fix Fleet names" && read()?.topic == "Fix Fleet names", true,
               "VCX: the session's own context overrides its long prompt and cached name")
        record["context"] = "Waiting for user decision with extra words"
        expect(read()?.label == "Waiting for user", true, "VCX: context stays within the three-word card limit")
        record["context"] = "\n "
        expect(read()?.context == nil, true, "VCX: empty context uses the existing naming fallback")
        Session.labels.removeValue(forKey: "/tmp/42.json")
        expect(read(43) == nil && read(42, 101) == nil, true,
               "VCX: stale records cannot attach to a different or recycled process")
        for (value, state) in [("working", SessionState.running), ("waiting", .awaitingAnswer), ("failed", .apiError), ("fresh", .fresh), ("pending", .delegated)] {
            record["state"] = value
            expect(read()?.state == state, true, "VCX: \(value) uses the existing card state")
        }
        var first = record, second = record
        first["sessionId"] = "00000000-0000-0000-0000-000000000001"
        second["sessionId"] = "00000000-0000-0000-0000-000000000002"
        first["windowId"] = 101
        second["windowId"] = 102
        let windows = VCX.sessions(["sessions": [first, second, first]], pid: 42, startedAt: 100, path: "/tmp/vcx.json")
        expect(windows.count == 2 && Set(windows.map(\.id)).count == 2 && windows.allSatisfy { $0.proc.pid == 42 }, true,
               "VCX keeps separate stable session identities for windows sharing a frontend process")
        expect(windows.map(\.runtimeWindowID) == [101, 102] && windows.map(\.sid) == [first["sessionId"] as? String, second["sessionId"] as? String], true,
               "VCX retains each runtime identity and exact native window for focus and desktop mapping")
        var replacement = first
        replacement["pid"] = pid_t(43); replacement["startedAt"] = UInt64(101)
        expect(VCX.session(replacement, pid: 43, startedAt: 101, path: "/tmp/new.json")?.id == windows.first?.id, true,
               "VCX identity survives frontend process replacement")
        first["sessionId"] = "invalid"
        expect(VCX.sessions(["sessions": [first]], pid: 42, startedAt: 100, path: "/tmp/vcx.json").isEmpty, true,
               "VCX rejects invalid runtime identities in aggregate presence records")
        do {
            // A VCX Rust process's record, as vcx-app's fleet.rs writes it, in a folder of its own.
            let folder = NSTemporaryDirectory() + "fleet-vcx-rust-\(getpid())"
            try? FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
            defer { try? FileManager.default.removeItem(atPath: folder) }
            let me = getpid(), started = ProcessScanner.bsdInfo(me)!.pbi_start_tvsec
            let window = #"{"pid":\#(me),"startedAt":\#(started),"sessionId":"6f1b7e9c-2c1d-4a8e-9b70-3d5c4e2a1f00","cwd":"/tmp","state":"ready","prompt":"Port the code edit","preview":[{"kind":"user","text":"Port the code edit"}],"updatedAt":1.5,"windowId":7}"#
            let body = String(window.dropLast()) + #","sessions":["# + window + "]}"
            try? Data(body.utf8).write(to: URL(fileURLWithPath: folder + "/\(me).json"))
            let rust = VCX.rustSessions(folder: folder, pids: [me])
            expect(rust.count == 1 && rust.first?.proc.pid == me && rust.first?.runtimeSessionID == "6f1b7e9c-2c1d-4a8e-9b70-3d5c4e2a1f00"
                   && rust.first?.runtimeWindowID == 7 && rust.first?.state == .ready, true,
                   "VCX Rust: a window of the Rust app is a session Fleet can focus by its runtime id")
            try? Data(body.replacingOccurrences(of: "\(started)", with: "\(started - 1)").utf8).write(to: URL(fileURLWithPath: folder + "/\(me).json"))
            expect(VCX.rustSessions(folder: folder, pids: [me]).isEmpty, true,
                   "VCX Rust: a record left by an earlier process with this pid shows no window")
        }
        record["state"] = "invalid"
        expect(read() == nil, true, "VCX: an unknown bridge state is rejected")
        record["state"] = "ready"; record["cwd"] = "relative"
        expect(read() == nil, true, "VCX: an invalid working directory is rejected")
    }

    // MARK: - Codex

    private static func codexBinding(_ expect: (Bool, Bool, String) -> Void) {
        let id = "00000000-0000-0000-0000-000000000001"
        expect(SessionRegistry.resumeID(in: ["codex", "resume", id], codex: true) == id,
               true, "codex: positional resume names the thread instead of guessing")
        expect(SessionRegistry.resumeID(in: ["claude", "--resume", id], codex: false) == id,
               true, "Claude's resume flag still names its transcript")
        expect(SessionRegistry.resumeID(in: ["codex", "resume", "--last"], codex: true) == nil,
               true, "codex: a resume option is not a thread id")
        let root = NSTemporaryDirectory() + "fleet-codex-binding-\(getpid())"
        let now = Date()
        let d = Calendar.current.dateComponents([.year, .month, .day], from: now)
        let dir = String(format: "%@/%04d/%02d/%02d", root, d.year!, d.month!, d.day!)
        try? FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(atPath: root) }
        for (name, source) in ["cli": #""cli""#, "app": #""vscode""#,
                               "exec": #""exec""#,
                               "reviewer": #"{"subagent":{"thread_spawn":{"parent_thread_id":"parent"}}}"#] {
            let json = #"{"type":"session_meta","payload":{"cwd":"/tmp","source":\#(source)}}"# + "\n"
            try? json.write(toFile: dir + "/rollout-" + name + ".jsonl", atomically: true, encoding: .utf8)
        }
        let files = TranscriptStore().codexRollouts(cwd: "/tmp", since: now, root: root)
        expect(Set(files.map { ($0.path as NSString).lastPathComponent }) == ["rollout-cli.jsonl", "rollout-app.jsonl"],
               true, "codex: reviewers and exec runs cannot become terminal cards")
    }

    /// A Codex rollout read as a session: its prompt among the messages Codex files as yours,
    /// a call in flight, then the turn closed by `task_complete`.
    private static func codexRollout(_ expect: (Bool, Bool, String) -> Void) {
        let path = NSTemporaryDirectory() + "rollout-selftest-\(getpid()).jsonl"
        defer { try? FileManager.default.removeItem(atPath: path) }
        func line(_ type: String, _ payload: String) -> String {
            #"{"timestamp":"2026-11-03T12:42:58.000Z","type":"\#(type)","payload":\#(payload)}"# + "\n"
        }
        func user(_ text: String) -> String {
            line("response_item", #"{"type":"message","role":"user","content":[{"type":"input_text","text":"\#(text)"}]}"#)
        }
        let asked = line("session_meta", #"{"cwd":"/tmp","source":"cli"}"#)
            + line("event_msg", #"{"type":"task_started"}"#)
            + line("turn_context", #"{"cwd":"/tmp","approval_policy":"never"}"#)
            + user("# AGENTS.md instructions for /tmp") + user("<environment_context>x</environment_context>")
            + user("fix the build")
            + line("response_item", #"{"type":"custom_tool_call","call_id":"c1","name":"exec","input":"x"}"#)
        try? asked.write(toFile: path, atomically: true, encoding: .utf8)
        let store = TranscriptStore()
        let working = store.info(for: path)
        expect(working?.turnOpen == true && working?.hasPendingTool == true
               && working?.lastPrompt == "fix the build" && working?.permissionMode == "bypassPermissions",
               true, "codex: the prompt is yours, not AGENTS.md, and the call is in flight")
        let done = line("response_item", #"{"type":"custom_tool_call_output","call_id":"c1"}"#)
            + line("event_msg", #"{"type":"item_completed","item":{"type":"CommandExecution","parsed_cmd":[{"cmd":"swift build"}]}}"#)
            + line("response_item", #"{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Built."}]}"#)
            + line("event_msg", #"{"type":"task_complete"}"#)
        if let handle = FileHandle(forWritingAtPath: path) {
            handle.seekToEndOfFile()
            handle.write(Data(done.utf8))
            try? handle.close()
        }
        let ended = store.info(for: path)
        expect(ended?.turnOpen == false && ended?.hasPendingTool == false
               && ended?.preview.map(\.text) == ["fix the build", "Shell swift build", "Built."],
               true, "codex: task_complete ends the turn, the command and the answer are on the rail")
        let thinking = line("event_msg", #"{"type":"task_started"}"#)
        if let handle = FileHandle(forWritingAtPath: path) {
            handle.seekToEndOfFile()
            handle.write(Data(thinking.utf8))
            try? handle.close()
        }
        let info = store.info(for: path)
        let start = Date(timeIntervalSince1970: 0)
        let later = (info?.lastWord ?? Date()).addingTimeInterval(300)
        expect(SessionRegistry.derivedState(info: info, cpu: 0, startedAt: start, now: later) == .running,
               true, "codex: an explicit open turn stays working during a silent thought")
        expect(SessionRegistry.derivedState(info: info, cpu: 0, startedAt: later, now: later) == .running,
               true, "codex: reconnecting the terminal does not end the server's active turn")
        expect(SessionRegistry.derivedState(info: ended, cpu: 100, startedAt: start, now: later) == .ready,
               true, "codex: an explicit completion stays ready despite CPU activity")
        for name in ["request_user_input", "functions.request_user_input"] {
            let question = line("response_item", #"{"type":"function_call","call_id":"q1","name":"\#(name)","arguments":"{}"}"#)
            if let handle = FileHandle(forWritingAtPath: path) {
                handle.seekToEndOfFile()
                handle.write(Data(question.utf8))
                try? handle.close()
            }
            expect(SessionRegistry.derivedState(info: store.info(for: path), cpu: 0,
                                               startedAt: start, now: later) == .awaitingAnswer,
                   true, "codex: a pending \(name) needs you")
        }
    }

    // MARK: - Reads

    /// What stands between Fleet and the day's Firestore reads: a run that does not read is
    /// handed the kept copy, a kept copy young enough spares the read, a spent share refuses.
    private static func reads(_ expect: (Bool, Bool, String) -> Void) {
        let real = (Firestore.store, Firestore.reads)
        defer { (Firestore.store, Firestore.reads) = real }
        Firestore.store = FileManager.default.temporaryDirectory.appending(path: "fleet-selftest-\(getpid())")
        try? FileManager.default.removeItem(at: Firestore.store)
        defer { try? FileManager.default.removeItem(at: Firestore.store) }
        func outcome(_ age: TimeInterval) -> String {
            do { return try Firestore.withoutAsking("mail", reusing: age).map { "kept \($0.count)" } ?? "ask" }
            catch { return "\(error)" }
        }

        Firestore.reads = false
        expect(outcome(0) == "unread", true, "reads: a run that does not read, with nothing kept, is refused")
        Firestore.reads = true
        expect(outcome(600) == "ask", true, "reads: with nothing kept, the app asks Firestore")

        // A copy read two hours ago.
        try? FileManager.default.createDirectory(at: Firestore.store, withIntermediateDirectories: true)
        let copy = Firestore.store.appending(path: "mail.json")
        try? Data(#"{"documents":[{"name":"p/mail/a","fields":{}}]}"#.utf8).write(to: copy)
        try? FileManager.default.setAttributes([.modificationDate: Date().addingTimeInterval(-7200)],
                                               ofItemAtPath: copy.path)
        expect(outcome(6 * 3600) == "kept 1", true, "reads: a copy two hours old spares the six-hourly read")
        expect(outcome(600) == "ask", true, "reads: and is too old for a panel that opens")
        expect(outcome(.infinity) == "kept 1", true, "reads: a restart with the reads refused draws it, however old")
        Firestore.reads = false
        expect(outcome(0) == "kept 1", true, "reads: a render draws the kept copy and never asks")
        Firestore.reads = true

        let stamp = ISO8601DateFormatter()
        expect(Firestore.quotaDay(stamp.date(from: "2026-10-12T06:59:00Z")!) == "2026-10-11"
               && Firestore.quotaDay(stamp.date(from: "2026-10-12T07:00:00Z")!) == "2026-10-12", true,
               "reads: Firestore's day turns at 09:00 in Paris")
        Firestore.spend(Firestore.dailyReads - 1)
        expect(outcome(600) == "ask", true, "reads: one document short of the share, still asking")
        Firestore.spend(1)
        expect(outcome(600) == "budget", true, "reads: the share spent, refused before the network")
        expect(Firestore.spent(Date().addingTimeInterval(86_400)) == 0, true, "reads: and a new day starts at nothing")

        // The stamp: one read that says whether the kept copy still stands.
        let hourAgo = Date().addingTimeInterval(-3600)
        expect(Firestore.stands((7, hourAgo), against: 7), true, "stamp: nothing written since the copy was read, it stands")
        expect(Firestore.stands((7, hourAgo), against: 8), false, "stamp: one write since, it is read again")
        expect(Firestore.stands((7, hourAgo), against: nil), false, "stamp: a count not every writer keeps proves nothing")
        expect(Firestore.stands(nil, against: 7), false, "stamp: a copy from the mirror has no count to stand on")
        expect(Firestore.stands((7, Date().addingTimeInterval(-7 * 3600)), against: 7), false,
               "stamp: after six hours a writer that does not count gets its read")
        let stampDoc = try? JSONDecoder().decode(Firestore.Document.self, from: Data(
            #"{"name":"p/settings/stamp","fields":{"todos":{"integerValue":"12"},"phone":{"booleanValue":true},"fleet":{"booleanValue":true}}}"#.utf8))
        let read = Firestore.Stamp(stampDoc)
        expect(read.counts == ["todos": 12] && read.sure, true, "stamp: counts are the integers, and the phone's flag makes them sure")
        expect(Firestore.Stamp(nil).sure, false, "stamp: no document yet, nothing is sure")
        let mirrored = try? JSONDecoder().decode(Firestore.Page.self, from: Data(
            #"{"readAt":"2026-10-12T04:05:19.000Z","documents":[]}"#.utf8))
        expect(mirrored?.readAt == stamp.date(from: "2026-10-12T04:05:19Z"), true, "mirror: its page says when Firestore was read")
    }

    // MARK: - Grid

    /// How the grid stands its directories: each one column wide, a cell down for each session.
    private static func grid(_ expect: (Bool, Bool, String) -> Void) {
        // The panel's own grid: three columns of a card and two gaps of 26.
        let tileW = SessionTile.width, w = 3 * tileW + 2 * 26
        func size(_ count: Int, across: Int = 1) -> CGSize {
            GroupTile.size(holding: [count], across: across, in: w, spacing: 26)
        }
        func near(_ a: CGFloat, _ b: CGFloat) -> Bool { abs(a - b) < 0.001 }
        let cell = GroupTile.cell(w, spacing: 26)
        expect(cell == CGSize(width: tileW, height: SessionTile.height)
               && size(2).width == tileW && size(5).width == tileW
               && near(size(3).height, 3 * (GroupTile.card(holding: [3], in: w, spacing: 26).height + GroupTile.inset) + GroupTile.inset + GroupTile.nameBand), true,
               "grid: a directory stands in one of the grid's columns, a card down for each session, its name's band on top")
        expect(Set([[1], [2], [3], [5]].map { GroupTile.card(holding: $0, in: w, spacing: 26).height })
                   .union([GroupTile.card(holding: [5], across: 2, in: w, spacing: 26).height,
                           GroupTile.card(holding: [1, 2], in: w, spacing: 26).height]).count == 1, true,
               "grid: every group's cards are one height, so rows side by side line up (2026-11-09)")
        expect(GroupTile.card(holding: [1], in: w, spacing: 26).height >= 0.5 * SessionTile.height, true,
               "grid: a group's card keeps at least half a session's height (shorter asked 2026-11-09)")
        let card = GroupTile.card(holding: [3], in: w, spacing: 26)
        expect(near(card.width + 2 * GroupTile.inset, tileW)
               && near(3 * card.height + 4 * GroupTile.inset + GroupTile.nameBand, size(3).height), true,
               "grid: its cards inside its border, the one gap all round, its name in a band over them")
        var grid = FleetLayout(tile: CGSize(width: tileW, height: SessionTile.height), spacing: 26, columns: 3)
        // Five and two, three sessions: all three in the column right of both, none under the
        // two (asked 2026-10-16).
        grid.wide = [size(5), size(2), nil, nil, nil]
        let right = grid.rest(5)
        expect(zip(right.frames[2...].map(\.origin), 0 ..< 3).allSatisfy {
                   near($0.x, 2 * (tileW + 26)) && near($0.y, CGFloat($1) * (cell.height + 26))
               }, true,
               "grid: sessions stand right of every directory before they take the cells under a shorter one")
        // Four, two and three: every column holds one, the session under the shortest. With
        // room, the groups keep the order they come in (asked 2026-11-22).
        grid.wide = [size(4), size(2), size(3), nil]
        let ordered = grid.rest(4)
        expect(ordered.frames[0...2].map(\.minX).map { ($0 / (tileW + 26)).rounded() } == [0, 1, 2]
               && near(ordered.frames[3].minX, tileW + 26), true,
               "grid: with room, directories keep the order they come in, a session under the shortest")
        // Short of room, the tallest first.
        grid.tallestFirst = true
        let under = grid.rest(4)
        expect(near(under.frames[3].minX, 2 * (tileW + 26)) && under.frames[3].minY >= size(2).height + 26, true,
               "grid: with a directory in every column, a session takes the cell under the shortest")
        expect(under.frames[0...2].map(\.minX).map { ($0 / (tileW + 26)).rounded() } == [0, 2, 1], true,
               "grid: directories stand from the most rows on the left to the fewest")
        grid.wide = [size(2), size(3), size(3)]
        expect(grid.rest(3).frames.map(\.minX).map { ($0 / (tileW + 26)).rounded() } == [2, 0, 1], true,
               "grid: two of a height keep the order they come in")
        grid.tallestFirst = false
        // Two across beside a taller one, then two across again: it rises to the first one's foot.
        grid.wide = [size(4, across: 2), size(6), size(4, across: 2), size(2)]
        let risen = grid.rest(4).frames
        expect(near(risen[2].minY, size(4, across: 2).height + 26) && near(risen[3].minY, risen[2].maxY + 26)
               && risen[3].minY < size(6).height + 26, true,
               "grid: a directory stands at the foot of its own columns, not under a taller one beside them")
        grid.wide = [size(4), size(2), size(2), size(2)]
        let filled = grid.rest(4).frames
        expect(near(filled[3].minX, tileW + 26) && near(filled[3].minY, size(2).height + 26), true,
               "grid: a directory takes the shallowest column, rows fill before one column grows")
        grid.wide = [size(6), size(3), size(2), size(2), size(1), size(1), size(1), size(1)]
        let packed = grid.rest(8).frames
        let feet = (0 ..< 3).map { c in
            packed.dropLast().filter { near($0.minX, CGFloat(c) * (tileW + 26)) }.map(\.maxY).max()! + 26
        }
        expect(near(packed.last!.minY, feet.min()!), true,
               "grid: the last directory takes the shallowest column (2026-11-10: fleet under mr, not under the left one)")

        // Two across (asked 2026-10-28): only where one column runs past the room.
        func standing(_ counts: [Int], room: CGFloat) -> [Int] {
            let laid = FleetLayout(tile: grid.tile, spacing: 26, columns: 3).widening([counts.map { [$0] }], room: room) {
                GroupTile.size(holding: $0, across: $1, in: w, spacing: 26)
            }[0]
            return laid.wide.map { $0.map { laid.taken($0.width) } ?? 0 }
        }
        expect(standing([5, 1], room: size(5).height) == [1, 1], true,
               "grid: a directory that fits in one column stays in one")
        expect(standing([5, 1], room: size(5).height - 1) == [2, 1], true,
               "grid: one that does not stands two across, the session beside it")
        expect(standing([5, 2, 1, 1, 1], room: size(3, across: 2).height) == [1, 1, 1, 1, 1], true,
               "grid: not when two across pushes another card past the room")
        expect(standing([8, 1], room: size(8, across: 2).height - 1) == [2, 1], true,
               "grid: past the room either way, two across when that pushes no other card out")
        expect(standing([2, 1], room: 10) == [1, 1], true, "grid: never a directory of two")
        expect(standing([3, 6, 1], room: size(6).height - 1) == [1, 2, 1], true,
               "grid: the one with the most sessions stands two across first")
        // One grid a desktop (asked 2026-10-31): the room is theirs together.
        let desks = FleetLayout(tile: grid.tile, spacing: 26, columns: 3)
            .widening([[[5]], [[3]]], room: size(5, across: 2).height + size(3).height) {
                GroupTile.size(holding: $0, across: $1, in: w, spacing: 26)
            }
        expect(desks.map { $0.wide.map { $0.map { desks[0].taken($0.width) } ?? 0 } } == [[2], [1]], true,
               "grid: desktops share the room, the most sessions on any of them two across first")
        let nested = GroupTile.card(holding: [1, 2], in: w, spacing: 26)
        expect(near(3 * nested.height + 4 * GroupTile.inset + GroupTile.nameBand + GroupTile.subBand + GroupTile.inset,
                    GroupTile.size(holding: [1, 2], in: w, spacing: 26).height), true,
               "grid: a repo inside the group's adds its line and name to the group, its cards keep their height")
        let pair = GroupTile.card(holding: [5], across: 2, in: w, spacing: 26)
        expect(near(2 * pair.width + 3 * GroupTile.inset, size(5, across: 2).width)
               && pair.height >= 0.5 * SessionTile.height, true,
               "grid: two across, its cards keep half a session's height")

        // Four in one column, two under them: closing two of the four leaves the two in place.
        var column = FleetLayout(tile: grid.tile, spacing: 26, columns: 1)
        column.wide = [size(4), size(2)]
        let was = column.rest(2).frames
        column.wide = [size(2), size(2)]
        let kept = FleetLayout.holding([column], ids: [["a", "b"]], room: 10_000,
                                       before: ["a": was[0].origin, "b": was[1].origin])
        expect(near(kept.layouts[0].rest(2).frames[1].minY, was[1].minY), true,
               "grid: a group stays where it stood when the one above it shrinks and there is room")
        let refit = FleetLayout.holding([column], ids: [["a", "b"]], room: was[1].minY,
                                        before: ["a": was[0].origin, "b": was[1].origin])
        expect(near(refit.layouts[0].rest(2).frames[1].minY, size(2).height + 26), true,
               "grid: short of room, it rises to fit")
        column.wide = [size(4), size(2), size(1)]
        let added = FleetLayout.holding([column], ids: [["a", "b", "c"]], room: 10_000,
                                        before: ["a": was[0].origin, "b": was[1].origin])
        expect(near(added.layouts[0].rest(3).frames[1].minY, was[1].minY)
               && added.layouts[0].rest(3).frames[2].minY > was[1].maxY, true,
               "grid: a new group takes a free spot, the others stay")
    }

    // MARK: - Projects

    /// What names sessions under `~/self`: the nearest repository, or the top folder; and what
    /// groups them: the outermost repository.
    private static func projects(_ expect: (String, String, String) -> Void) {
        let root = FileManager.default.temporaryDirectory.appending(path: "fleet-projects-\(getpid())").path + "/"
        defer { try? FileManager.default.removeItem(atPath: root) }
        for dir in ["repo/.git", "repo/sub/.git", "repo/wt", "plain/a/.git", "plain/b"] {
            try? FileManager.default.createDirectory(atPath: root + dir, withIntermediateDirectories: true)
        }
        FileManager.default.createFile(atPath: root + "repo/wt/.git", contents: Data("gitdir: x".utf8))
        try? FileManager.default.createDirectory(atPath: root + "temp/far", withIntermediateDirectories: true)
        FileManager.default.createFile(atPath: root + "temp/far/.git",
                                       contents: Data("gitdir: \(root)repo/sub/.git/worktrees/far\n".utf8))
        expect(Session.project(for: root + "temp/far/src", under: root), "sub",
               "projects: a worktree outside its repo is named by the repo it was cut from")
        expect(Session.project(for: root + "temp/far", under: root, outermost: true), "repo",
               "projects: and sits in that repo's group")
        expect(Session.project(for: root + "plain/a/src", under: root), "a",
               "projects: a repo inside a plain folder is its own group, named alone")
        expect(Session.project(for: root + "plain/b", under: root), "plain",
               "projects: a folder with no repo up to the top stays in the top folder's group")
        expect(Session.project(for: root + "plain", under: root), "plain",
               "projects: the plain folder itself is its group")
        expect(Session.project(for: root + "repo/sub", under: root), "sub",
               "projects: a repo inside a repo is named by itself")
        expect(Session.project(for: root + "repo/sub/src", under: root, outermost: true), "repo",
               "projects: and sits in the group of the repo around it")
        expect(Session.project(for: root + "plain/a/src", under: root, outermost: true), "a",
               "projects: a plain folder around a repo gathers nothing")
        expect(Session.project(for: root + "repo/wt/src", under: root), "repo",
               "projects: a worktree stays in the group of the repo it was cut from")
        for dir in ["mono/.git", "mono/app/src", "mono/lib/deep/x", "mono/other", "repo/own/src"] {
            try? FileManager.default.createDirectory(atPath: root + dir, withIntermediateDirectories: true)
        }
        FileManager.default.createFile(atPath: root + "mono/.fleet", contents: Data("app\n lib/deep/ \n\n".utf8))
        FileManager.default.createFile(atPath: root + "repo/own/.fleet", contents: Data())
        expect(Session.project(for: root + "mono/app/src", under: root, outermost: true), "app",
               "projects: a sub-folder a .fleet names is its own group")
        expect(Session.project(for: root + "mono/lib/deep/x", under: root, outermost: true), "deep",
               "projects: a .fleet line can be a path, named by its last folder")
        expect(Session.project(for: root + "mono/other", under: root, outermost: true), "mono",
               "projects: a sub-folder the .fleet does not name stays in the repo's group")
        expect(Session.project(for: root + "mono", under: root, outermost: true), "mono",
               "projects: the folder holding the .fleet keeps its group")
        expect(Session.project(for: root + "repo/own/src", under: root, outermost: true), "own",
               "projects: an empty .fleet makes its own folder a group")
    }

    // MARK: - Plugins

    /// An empty group kept to drop into, the file's order kept, an empty block and a broken file
    /// not drawn; an item carried to another group or taken out, the file's other keys kept.
    private static func plugins(_ expect: (Bool, Bool, String) -> Void) {
        let json = #"{"title":"T","groups":[{"title":"a","items":[]},"#
            + #"{"title":"b","items":[{"text":"B"},{"text":"A","detail":"x"}]}]}"#
        let block = PluginStore.decode(Data(json.utf8), id: "t.json")
        expect(block?.groups.map(\.title) == ["a", "b"], true, "plugins: a group with nothing in it kept")
        expect(block?.groups.last?.items.map(\.text) == ["B", "A"], true, "plugins: the file's order kept")
        expect(PluginStore.decode(Data(#"{"title":"T","groups":[{"items":[]}]}"#.utf8), id: "e") == nil, true,
               "plugins: a block with nothing in it is not drawn")
        expect(PluginStore.decode(Data(#"{"groups":[]"#.utf8), id: "b") == nil, true,
               "plugins: a broken file is not drawn")

        let folder = FileManager.default.temporaryDirectory.appending(path: "fleet-selfcheck-\(getpid())")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appending(path: "t.json")
        try? Data((String(json.dropLast()) + #","by":"p"}"#).utf8).write(to: file)
        let store = PluginStore()
        store.folder = folder
        let a = PluginBlock.Item(text: "A", detail: "x")
        store.rewrite(.init(block: "t.json", group: 1, item: a), to: 0)
        expect(store.blocks.first?.groups.map { $0.items.map(\.text) } == [["A"], ["B"]], true,
               "plugins: a carried item lands at the end of the group it is let go over")
        store.hovered = .init(block: "t.json", group: 1, item: PluginBlock.Item(text: "B"))
        expect(store.removeHovered(), true, "plugins: ⌘⌫ takes out the item under the pointer")
        expect(store.blocks.first?.groups.map { $0.items.map(\.text) } == [["A"], []], true,
               "plugins: nothing else goes with it")
        expect(store.removeHovered(), false, "plugins: ⌘⌫ over nothing goes on to the field")
        store.rewrite(.init(block: "t.json", group: 1, item: a), to: 0)
        expect(store.blocks.first?.groups.first?.items.count == 1, true,
               "plugins: an item no longer where it was seen is left alone")
        let root = (try? Data(contentsOf: file)).flatMap { try? JSONSerialization.jsonObject(with: $0) } as? [String: Any]
        expect(root?["by"] as? String == "p", true, "plugins: a key Fleet does not know survives the write")

        let item = PluginStore.decode(Data(##"{"title":"T","groups":[{"items":[{"text":"x","tint":"#3C9A5F","open":{"cwd":"/tmp","prompt":"p"}}]}]}"##.utf8), id: "o")?
            .groups.first?.items.first
        expect(item?.open == PluginBlock.Launch(cwd: "/tmp", prompt: "p") && PluginBlock.color(item?.tint) != nil, true,
               "plugins: an item carries its colour and the session a click starts")
        var heard: [String] = []
        store.onNotice = { heard.append($0.id) }
        let noticed = #"{"title":"M","notify":[{"id":"n1","title":"Mat","body":"hi"}],"groups":[{"items":[{"text":"m"}]}]}"#
        try? Data(noticed.utf8).write(to: folder.appending(path: "m.json"))
        store.rereadIfWritten()
        try? Data(noticed.replacingOccurrences(of: "\"m\"", with: "\"m2\"").utf8).write(to: folder.appending(path: "m.json"))
        store.rereadIfWritten()
        expect(heard == ["n1"], true, "plugins: a notice is posted once, however often its file is written")

        let todos = (1 ... 4).map { Todo(pending: "t\($0)", order: Double($0)) }
        expect(TodoColumn.picks(todos, spotlight: todos[3].id).map(\.name) == ["t1", "t2", "t4"], true,
               "todo: the two first and the spotlit one")
        expect(TodoColumn.picks(todos, spotlight: todos[0].id).map(\.name) == ["t1", "t2", "t3"], true,
               "todo: three picks when the spotlit one is already in")
        expect(TodoColumn.picks(Array(todos.prefix(1)), spotlight: nil).count == 1, true, "todo: a short list picks what it has")
        expect(VCX.folder(for: "zz qq nothing here") == NSHomeDirectory() + "/self", true, "todo: no folder named, ~/self")
        expect(VCX.folder(for: "Fix the Fleet panel").hasSuffix("/fleet"), true, "todo: a folder named, that folder")
        expect(OverlayView.expansion(held: true, expanded: nil, under: "mail") == "mail", true, "⌘: expands the block under the pointer")
        expect(OverlayView.expansion(held: true, expanded: "mail", under: "todo") == "todo", true, "⌘ held: the block under the pointer expands")
        expect(OverlayView.expansion(held: true, expanded: "mail", under: nil) == nil, true, "⌘ held, pointer off: folds back")
        expect(OverlayView.expansion(held: false, expanded: "mail", under: "mail") == "mail", true, "⌘ up: stays while the pointer is on it")
        expect(OverlayView.expansion(held: false, expanded: "mail", under: "todo") == nil, true, "⌘ up, pointer off: folds back")
        expect(OverlayView.expansion(held: false, expanded: nil, under: "mail") == nil, true, "no ⌘: nothing expands")
    }

    // MARK: - Money

    /// What the SPENDING block makes of an export: a category that carries a comma stays one
    /// field, a credit is not spending, and the newest month comes first.
    private static func money(_ expect: (Bool, Bool, String) -> Void) {
        let csv = """
        date,amount,category,merchant
        2026-09-30,-10.00,"Restaurants, fast food & coffee",A
        2026-10-01,-4.50,Train,B
        2026-10-02,-250.00,Loan repayment,C
        2026-10-02,20.00,Salary,D
        2026-10-02,-1.00,Vet,E
        2026-10-03,-2.50,Shopping,F,x,100,104
        2026-10-04,-2.50,Shopping,F,x,100,104
        2026-10-04,-3.00,Shopping,F,x,100,106
        2026-10-05,-40.00,Own savings,G
        """
        let read = Money.months(csv: csv)
        expect(read.months.map(\.id) == ["2026-10", "2026-09"], true, "money: the newest month first")
        expect(read.months.first?.spent
               == [.train: 4.5, .loan: 250.00, .health: 1, .clothes: 5, .shopping: 3], true,
               "money: a month cut by kind, a credit and a move to savings left out, clothes by the bank's code")
        expect(read.months.last?.spent == [.restaurants: 10], true, "money: a quoted category keeps its comma")
        let ai = Money.months(csv: "date,amount,category,merchant\n2026-11-01,-20.00,Subscriptions & apps,Anthropic* Clau\n2026-11-02,-5.00,Other,Openai *chatgpt\n2026-11-03,-3.00,Subscriptions & apps,Spotify\n2026-11-06,-20.00,Transfers to people,VIREMENT,VIR SEPA BOURSE DIRECT PEA\n")
        expect(ai.months.first?.spent == [.claude: 20, .codex: 5, .subscriptions: 3], true,
               "money: Claude and Codex are split by merchant")
        let detail = Money.months(csv: """
        date,amount,category,merchant,wording,bank_category,bank_subcategory
        2026-11-01,-2500.00,Groceries & bakeries,Grocer,x,100,101
        2026-11-02,-2.90,Groceries & bakeries,Casino,CB CASINO SHOP,x,101
        2026-11-03,-2.90,Groceries & bakeries,Grocer,x,100,101
        2026-11-04,-20.00,Food delivery,Uber Eats,x,700,703
        2026-11-05,-15.00,Uber,Uber,x,800,808
        2026-11-06,-2.05,Shopping,Shop,x,100,106
        2026-11-07,-128.70,Shopping,EBAY,x,100,106
        """).months.first
        expect(detail?.spent == [.groceries: 2502.9, .possibleMonster: 2.9, .uberEats: 20,
                                 .uber: 15, .smallShopping: 2.05, .ebay: 128.7], true,
               "money: separates delivery, rides, shopping and possible Monster purchases")
        expect(detail?.groups.map(\.kind) == [.food, .shopping, .transport]
               && detail?.groups.flatMap(\.rows).map(\.kind) == [.groceries, .uberEats, .possibleMonster, .ebay, .smallShopping, .uber], true,
               "money: keeps subcategories together and shows small purchases")
        let groceryMeals = Money.months(csv: """
        date,amount,category,merchant
        2026-11-01,-20.00,Restaurants,La Pizza Verte
        2026-11-02,-20.01,Groceries,La Pizza Verte
        2026-11-03,-20.00,Restaurants,Nguyen Thanh
        2026-11-04,-20.01,Groceries,Nguyen Thanh
        """).months.first
        expect(groceryMeals?.spent == [.groceries: 40, .restaurants: 40.02], true,
               "money: classifies each Pizza Verte and Nguyen Thanh purchase by the 20 euro limit")
        let bistro = Money.months(csv: """
        date,amount,category,merchant,wording
        2026-11-01,-14.00,Restaurants,Newrest,
        2026-11-02,-6.00,Restaurants,Card payment,CB NEWREST WAGONS
        2026-11-03,-28.00,Restaurants,Cafe,
        2026-11-04,-10.00,Groceries,Bakery,
        """).months.first
        expect(bistro?.spent == [.trainBistro: 20, .restaurants: 28, .groceries: 10]
               && bistro?.groups.map(\.kind) == [.restaurants, .food]
               && bistro?.groups.first?.rows.map(\.title) == ["Cafe", "Train bistro"], true,
               "money: groups Newrest purchases under Restaurants as Train bistro")
        let broker = Money.months(csv: "date,amount,category,merchant\n2026-11-01,-9.00,Train,C\n2026-11-18,-3000.00,Transfers to people,Me\n", invested: ["Me"])
        expect(broker.months.first?.total == 9, true, "money: a transfer to his own broker is invested, not spent")
        let moved = Money.months(csv: "date,amount,category,merchant,wording\n2026-11-01,-9.00,Train,C,x\n2026-11-23,2500.00,Other income,Mme X,x\n2026-11-23,-600.00,Transfers to people,VIR,VIR SEPA EMIS MYSELF\n2026-11-24,-2500.00,Transfers to people,VIR,VIR SEPA EMIS MUM DAD\n", income: ["Mme X"], own: ["myself"], returned: ["mum dad"])
        expect(moved.months.first?.total == 9 && moved.months.first?.earned == 0, true,
               "money: a transfer to his own account is not spent, and money sent back to an income sender comes off earned")
        let earned = Money.months(csv: "date,amount,category,merchant\n2026-11-01,-1.00,Train,C\n2026-11-02,100.00,Salary,S14\n2026-11-03,30.00,Other income,Mme X\n2026-11-04,5.00,Other income,Y\n", income: ["Mme X"])
        expect(earned.months.first?.earned == 130 && earned.months.first?.salaried == true, true,
               "money: earned is the salary and what an income sender sent")
        moneyRepayments(expect)
        moneyMerchantRows(expect)
        moneySmallRows(expect)
        let sport = Money.months(csv: "date,amount,category,merchant\n2026-11-01,-53.00,Leisure & sport,Climb,x,700,705\n2026-11-02,-9.00,Leisure & sport,Bowling,x,700,701\n")
        expect(sport.months.first?.spent == [.sport: 53, .other: 9], true, "money: sport is Leisure's code 705, the rest of it Other")
        expect(read.latest == "2026-10-05", true, "money: the day of the newest line, spent or not")
        expect(read.months.first?.groups.flatMap(\.rows).map(\.share).reduce(0, +) == 100, true,
               "money: the displayed shares add up to 100 percent")
        expect(read.months.last?.groups.first?.rows.first?.share == 100, true,
               "money: one row alone is the whole month")
        let rows = read.months.first?.groups.flatMap(\.rows)
        expect(rows?.map(\.kind) == [.loan, .clothes, .train, .shopping, .health] && rows?.last?.share == 0, true,
               "money: groups are ordered by spending and purchases below one percent stay visible")
        let passing = Money.months(csv: """
        date,amount,category,merchant
        2026-08-10,-250.00,Loan repayment,A
        2026-08-12,-30.00,Train,C
        2026-08-28,260.00,"Parents, loan instalment cover",B
        2026-09-10,-250.00,Loan repayment,A
        2026-09-20,100.00,"Parents, loan instalment cover",B
        2026-10-10,-250.00,Loan repayment,A
        2026-10-11,-5.00,Train,C
        """).months
        expect(passing.map(\.spent) == [[.train: 5], [.loan: 150], [.train: 30]], true,
               "money: a debit a credit was sent to cover is not spent, past what the credit paid, nor one whose cover is to come")
        expect(passing[1].groups.first?.rows.first?.amount == 150, true,
               "money: a partially covered category renders its net amount")

        let rules = try? JSONDecoder().decode([Money.Rule].self, from: Data("""
        [{"who": "S14", "match": "anthropic", "from": "2026-09-16"},
         {"who": "S14", "match": "bus", "share": 0.5, "atLeast": 20, "from": "2026-10"},
         {"who": "Parents", "match": "bus"}, {"who": "Parents", "match": "train"}]
        """.utf8))
        let back = Money.months(csv: """
        date,amount,category,merchant,wording,bank_category,bank_subcategory
        2026-09-15,-100.00,Subscriptions & apps,Anthropic* Clau
        2026-09-20,-10.00,Subscriptions & apps,Anthropic* Clau
        2026-10-05,-100.00,"Bus, metro & parking",B Gr Aix
        2026-10-06,-2.50,"Bus, metro & parking",La Metropole Mo
        2026-10-07,-20.00,Train,Sncf
        2026-10-15,-216.00,Subscriptions & apps,Anthropic* Clau
        2026-10-16,-130.00,"Restaurants, fast food & coffee",X
        2026-10-12,50.25,Other income,Air Transat,x,1200,1209
        2026-10-22,130.96,Other income,Himself,x,1200,1214
        """, rules: rules ?? []).months
        expect(back.first?.back == ["S14": 266, "Parents": 72.5] && back.last?.back == ["S14": 10], true,
               "money: a debit goes back to who its rules name, a pass in two halves, none before a rule's day")
        expect(back.first?.backByKind == [.claude: ["S14": 216], .transit: ["S14": 50, "Parents": 52.5],
                                         .train: ["Parents": 20]],
               true, "money: category reimbursements use each payer's share of its debits")
        expect(back.first?.yours == 130, true,
               "money: one-time credits leave recurring reimbursements and personal spending unchanged")
    }

    private static func moneyMerchantRows(_ expect: (Bool, Bool, String) -> Void) {
        let rules = [Money.Rule(who: "S14", match: "Villa Medici", share: nil, atLeast: nil, from: nil)]
        let month = Money.months(csv: """
        date,amount,category,merchant
        2026-11-02,-36.50,Restaurants,Villa Medici
        2026-11-03,-26.50,Restaurants, VILLA MEDICI
        2026-11-04,-24.00,Restaurants,Cafe
        2026-11-05,-19.00,Groceries,Bakery
        2026-11-06,-8.00,Groceries,Market
        2026-11-07,-1.00,Groceries,
        2026-11-08,63.00,Other income,Employer
        """, rules: rules, payers: ["S14": ["Employer"]]).months.first
        let restaurants = month?.groups.first(where: { $0.kind == .restaurants })?.rows
        let food = month?.groups.first(where: { $0.kind == .food })?.rows
        expect(restaurants?.map(\.title) == ["Villa Medici", "Cafe"] && restaurants?.map(\.amount) == [63, 24]
               && food?.map(\.title) == ["Bakery", "€10 and under"] && food?.map(\.amount) == [19, 9], true,
               "money: combines matching merchant names and splits each group into merchant rows")
        expect(restaurants?.map(\.payers) == [["S14"], []] && month?.paidBackByKind == [.restaurants: ["S14"]], true,
               "money: shows reimbursement badges on the merchant rows that qualify")
    }

    private static func moneySmallRows(_ expect: (Bool, Bool, String) -> Void) {
        let rules = [
            Money.Rule(who: "S14", match: "City transit", share: 0.5, atLeast: nil, from: nil),
            Money.Rule(who: "Parents", match: "Bus", share: nil, atLeast: nil, from: nil),
            Money.Rule(who: "Parents", match: "Train", share: nil, atLeast: nil, from: nil),
        ]
        let month = Money.months(csv: """
        date,amount,category,merchant
        2026-11-01,-10.00,Restaurants,Cafe
        2026-11-02,-2.50,Restaurants,Bistro
        2026-11-03,-10.01,Restaurants,Dinner
        2026-11-04,-15.80,Restaurants,L Etalon Noir
        2026-11-05,-5.00,Train,SNCF
        2026-11-06,-6.00,Bus,City transit
        2026-11-07,3.00,Other income,Employer
        2026-11-08,5.00,Other income,Relative
        """, rules: rules, payers: ["S14": ["Employer"], "Parents": ["Relative"]]).months.first
        let restaurants = month?.groups.first(where: { $0.kind == .restaurants })?.rows
        let drinks = month?.groups.first(where: { $0.kind == .drinks })?.rows
        let transport = month?.groups.first(where: { $0.kind == .transport })?.rows
        expect(restaurants?.map(\.title) == ["Dinner", "€10 and under"] && restaurants?.map(\.amount) == [10.01, 12.5],
               true, "money: combines separate rows of ten euros or less within a spending group")
        expect(drinks?.map(\.title) == ["L Etalon Noir"], true,
               "money: files Etalon Noir under Drinks when the bank calls it a restaurant")
        expect(transport?.count == 1 && transport?.first?.amount == 11
               && transport?.first?.payers == ["S14", "Parents"] && transport?.first?.waitingPayers == ["Parents"], true,
               "money: a combined row shows a payer waiting if any part is unpaid")
    }

    private static func moneyRepayments(_ expect: (Bool, Bool, String) -> Void) {
        let rules = [
            Money.Rule(who: "S14", match: "Anthropic", share: nil, atLeast: nil, from: nil),
            Money.Rule(who: "S14", match: "OpenAI", share: nil, atLeast: nil, from: nil),
            Money.Rule(who: "Parents", match: "Train", share: nil, atLeast: nil, from: nil),
        ]
        let months = Money.months(csv: """
        date,amount,category,merchant
        2026-09-10,-100.00,Subscriptions,Anthropic
        2026-09-11,-15.00,Subscriptions,OpenAI
        2026-09-12,-80.00,Train,Sncf
        2026-10-02,100.00,Other income,Employer
        2026-10-03,15.00,Salary,Employer
        2026-10-04,15.00,Loan instalment cover,Employer
        2026-10-05,15.00,Other income,Stranger
        2026-10-06,500.00,Other income,Relative
        2026-10-07,80.00,Other income,Relative
        2026-10-10,-100.00,Subscriptions,Anthropic
        2026-11-10,-90.00,Subscriptions,Anthropic
        2026-11-11,-35.00,Subscriptions,OpenAI
        2026-11-12,125.00,Other income,Employer
        """, rules: rules, payers: ["S14": ["Employer"], "Parents": ["Relative"]]).months
        expect(months.last?.paidBackByKind == [.claude: ["S14"], .train: ["Parents"]], true,
               "money: exact credits settle the right payer and category")
        expect(months.first(where: { $0.id == "2026-10" })?.paidBack == false, true,
               "money: a credit cannot settle an identical charge twice")
        expect(months.first?.paidBackByKind == [.claude: ["S14"], .codex: ["S14"]]
               && months.first?.paidBack == true, true, "money: a combined reimbursement settles its categories")
    }

    // MARK: - Reels

    /// When a Reel that failed is tried again, and when it is given up on and named in ALERT.
    private static func reels(_ expect: (Bool, Bool, String) -> Void) {
        let now = Date()
        func reel(tries: Int?, triedAgo: TimeInterval?, status: String = "pending") -> Reel {
            var fields = ["status": ["stringValue": status]]
            if let tries { fields["fleetTries"] = ["integerValue": String(tries)] }
            if let triedAgo {
                fields["fleetTriedAt"] = ["timestampValue":
                    ISO8601DateFormatter().string(from: now.addingTimeInterval(-triedAgo))]
            }
            let json = try! JSONSerialization.data(withJSONObject: ["name": "factcheck/x", "fields": fields])
            return Reel(try! JSONDecoder().decode(Firestore.Document.self, from: json))
        }
        expect(reel(tries: nil, triedAgo: nil).needsCheck(at: now), true, "a Reel never tried is checked")
        expect(reel(tries: 1, triedAgo: 600).needsCheck(at: now), false,
               "a Reel that failed ten minutes ago waits")
        expect(reel(tries: 1, triedAgo: 3600).needsCheck(at: now), true,
               "a Reel that failed an hour ago is tried again")
        expect(reel(tries: nil, triedAgo: 3600).needsCheck(at: now), true,
               "a failure from before the count gets its retries")
        expect(reel(tries: Reel.maxTries, triedAgo: 86_400).needsCheck(at: now), false,
               "a Reel out of tries is left alone")
        expect(reel(tries: Reel.maxTries, triedAgo: 86_400).givenUp, true, "and is the one ALERT names")
        expect(reel(tries: 2, triedAgo: 600).givenUp, false, "a Reel with a try left is not in ALERT")
        expect(reel(tries: 1, triedAgo: 3600, status: "done").needsCheck(at: now), false,
               "a checked Reel is not checked again")
    }

    // MARK: - Crons

    /// When a routine's run is hung: past its next slot, within the floor and the ceiling —
    /// see `Launchd.allowance`. The age is `ps`'s etime, which has three shapes.
    private static func crons(_ expect: (TimeInterval?, TimeInterval?, String) -> Void) {
        expect(Launchd.parseElapsed("02-16:12:30"), 2 * 86400 + 16 * 3600 + 12 * 60 + 30, "etime with days")
        expect(Launchd.parseElapsed("16:12:30"), 16 * 3600 + 12 * 60 + 30, "etime with hours")
        expect(Launchd.parseElapsed("00:23"), 23, "etime under an hour")
        expect(Launchd.parseElapsed("1-2-03:04"), nil, "etime that is not one")
        let me = Int(getpid())
        expect(Launchd.elapsed([me])[me].map { $0 < 600 ? 1 : 0 }, 1, "ps answers for a live pid")

        let v3: [String: Any] = ["StartCalendarInterval": ["Minute": 5]]
        let epitech: [String: Any] = ["StartCalendarInterval": [8, 14, 20].map { ["Hour": $0, "Minute": 0] }]
        let weekdays: [String: Any] = ["StartCalendarInterval": (1...5).map { ["Weekday": $0, "Hour": 18, "Minute": 30] }]
        expect(Launchd.allowance(v3), 3600, "an hourly calendar job has an hour")
        expect(Launchd.allowance(epitech), 6 * 3600, "8h, 14h, 20h: the shortest gap, six hours")
        expect(Launchd.allowance(weekdays), 6 * 3600, "weekdays at 18:30: a day, down to the ceiling")
        expect(Launchd.allowance(["StartInterval": 60]), 300, "every minute: up to the floor")
        expect(Launchd.allowance(["StartInterval": 43200]), 6 * 3600, "every 12h: down to the ceiling")
        expect(Launchd.allowance(["WatchPaths": ["/tmp/x"]]), 6 * 3600, "a watched path: the ceiling")
        let online = ["/Users/mr/.local/bin/online", "/bin/bash", "routine.sh"]
        var v3online = v3
        v3online["ProgramArguments"] = online
        expect(Launchd.allowance(v3online), 3600 + 3 * 1295, "hourly under online: an hour and three waits of 21.5 min")
        expect(Launchd.hung(Launchd.parseElapsed("01:05:00"), v3online), nil,
               "a 20-min wait then a 45-min run is not hung")
        v3online["EnvironmentVariables"] = ["ONLINE_WAIT": "300"]
        expect(Launchd.allowance(v3online), 3600 + 3 * 395, "ONLINE_WAIT from the plist is the wait")
        var epitechOnline = epitech
        epitechOnline["ProgramArguments"] = online
        expect(Launchd.allowance(epitechOnline), 6 * 3600, "epitech under online: still the ceiling")
        v3online["ProgramArguments"] = ["/Users/mr/.local/bin/catchup"] + online
        expect(Launchd.allowance(v3online), 3600 + 3 * 395, "online behind catchup still waits")
        expect(Launchd.hung(Launchd.parseElapsed("02:10:00"), v3), 7800, "an hourly routine running 2h10 is hung")
        expect(Launchd.hung(Launchd.parseElapsed("40:00"), v3), nil, "one running 40 min is not")
        expect(Launchd.hung(Launchd.parseElapsed("04:00"), ["StartInterval": 60]), nil,
               "the mounts running 4 min are slow, not hung")
        expect(Launchd.hung(nil, v3), nil, "a routine between two runs is not hung")
        let session: TimeInterval = 8.5 * 3600
        expect(Launchd.allowance(weekdays, own: session), session, "an allowance from routines.json passes the ceiling")
        expect(Launchd.hung(Launchd.parseElapsed("06:10:00"), weekdays, own: session), nil,
               "a weekday routine 6h10 into its own 8h30 is not hung")
        expect(Launchd.hung(Launchd.parseElapsed("09:00:00"), weekdays, own: session), 9 * 3600,
               "nor spared past them")

        let now = Date()
        expect(Launchd.awake(3 * 3600, now: now, wake: now - 600), 600,
               "a run 3h old that slept through the night is 10 min awake")
        expect(Launchd.hung(Launchd.awake(3 * 3600, now: now, wake: now - 600), v3), nil,
               "and the routine is not hung for it")
        expect(Launchd.awake(1800, now: now, wake: now - 7200), 1800, "a run started after the wake keeps its etime")
        expect(Launchd.awake(1800, now: now, wake: nil), 1800, "no wake since boot: etime as is")
        expect(Launchd.wakeTime().map { $0 < now ? 1 : 0 } ?? 1, 1, "kern.waketime reads as a past date or nothing")
    }

    /// What a plist and one `launchctl list` line make of a card and of ALERT.
    private static func judging(_ expect: (Bool, Bool, String) -> Void) {
        let hourly: [String: Any] = ["StartCalendarInterval": ["Minute": 5]]
        let resident: [String: Any] = ["KeepAlive": true]
        let late = Launchd.judge("s14.x", hourly, (nil, 75), age: nil)
        expect(late.deferred && !late.failing && late.ok, true, "exit 75: deferred, not failing, still ok")
        let failed = Launchd.judge("s14.x", hourly, (nil, 1), age: nil)
        expect(failed.failing && !failed.ok && !failed.deferred, true, "exit 1: failing, not ok")
        expect(Launchd.judge("s14.x", hourly, (nil, -15), age: nil).failing, true, "a kill is a failure")
        expect(Launchd.judge("s14.x", hourly, nil, age: nil).ok, false, "a routine launchd does not list is not ok")
        let stuck = Launchd.judge("s14.x", hourly, (42, 0), age: 7800)
        expect(stuck.hung == 7800 && !stuck.ok && stuck.busy, true, "running 2h10 on an hourly slot: hung, not ok")
        let up = Launchd.judge("s14.web", resident, (42, 78), age: 3 * 86400)
        expect(up.ok && up.hung == nil, true, "a resident up for days with an old 78 is ok, never hung")
        expect(Launchd.judge("s14.web", resident, (nil, 0), age: nil).ok, false, "a resident with no pid is not ok")
        expect(Launchd.judge("s14.web", resident, (42, 75), age: nil).deferred, false,
               "a resident whose last exit was 75 is not deferred")
        let onRequest: [String: Any] = ["Sockets": ["Listeners": ["SockServiceName": "8769"]]]
        expect(Launchd.judge("s14.web", onRequest, (nil, 0), age: nil).ok, true,
               "a server launchd starts at the first request is ok with no pid between two")
        expect(Launchd.judge("s14.web", onRequest, (nil, 1), age: nil).ok, false, "one that crashed is not")

        var retrying = failed
        retrying.repairing = true
        let lines = AlertsBlock.cronAlerts([stuck, failed, retrying, late, up,
                                            Launchd.judge("s14.web", resident, (nil, 1), age: nil)])
        expect(lines == ["s14.x hung 2h", "s14.x"], true,
               "ALERT: the hung one with its age, the failed one by name, nothing else (got \(lines))")

        expect(Fixer.subject("s14.x hung 2h") == "s14.x", true,
               "a fix is filed under the routine, not under its age")
        expect(Fixer.prompt("s14.x hung 2h", crons: [stuck]).contains("LaunchAgents/s14.x.plist"), true,
               "a routine's fixer is pointed at its plist")
        expect(Fixer.prompt("edsquare", crons: [stuck]).contains("never discord.mjs"), true,
               "an Epitech reader's fixer is told to leave Discord alone")

        // The same Claude, without the click.
        expect(Fixer.subject("scan 16h old") == Fixer.subject("scan 15h old"), true,
               "a stale scan is the same alert an hour later")
        var auto = Fixer.Auto()
        expect(auto.due(["edsquare"], failing: [], now: 0).isEmpty, true,
               "an alert just up waits: most clear by themselves")
        expect(auto.due(["edsquare"], failing: [], now: Fixer.autoAfter) == ["edsquare"], true,
               "ten minutes on, a Claude goes out on it")
        expect(auto.due(["edsquare"], failing: [], now: 90_000).isEmpty, true,
               "and no second one for as long as it stands")
        _ = auto.due([], failing: [], now: 90_010)
        _ = auto.due(["edsquare"], failing: [], now: 90_020)
        expect(auto.due(["edsquare"], failing: [], now: 90_020 + Fixer.autoAfter).isEmpty, true,
               "off the bar for the seconds of a restart, it has not gone")
        _ = auto.due([], failing: [], now: 91_000)
        _ = auto.due([], failing: [], now: 91_000 + Fixer.autoAfter)
        _ = auto.due(["edsquare"], failing: [], now: 91_610)
        expect(auto.due(["edsquare"], failing: [], now: 91_610 + Fixer.autoAfter).count == 1, true,
               "ten minutes off it and back is a new failure: another")
        _ = auto.due([], failing: [], now: 93_000)
        _ = auto.due([], failing: [], now: 93_000 + Fixer.autoAfter)
        _ = auto.due(["edsquare"], failing: [], now: 93_610)
        expect(auto.due(["edsquare"], failing: [], now: 93_610 + Fixer.autoAfter).isEmpty, true,
               "but not within three hours of the last")
        expect(auto.due(["edsquare"], failing: [], now: 92_210 + Fixer.autoGap).count == 1, true,
               "three hours after it, yes")
        var routine = Fixer.Auto()
        _ = routine.due(["s14.x"], failing: ["s14.x"], now: 0)
        _ = routine.due(["s14.x"], failing: ["s14.x"], now: Fixer.autoAfter)
        _ = routine.due([], failing: ["s14.x"], now: 20_000)
        _ = routine.due(["s14.x"], failing: ["s14.x"], now: 20_010)
        expect(routine.due(["s14.x"], failing: ["s14.x"], now: 40_000).isEmpty, true,
               "a routine off the bar while Fleet retries it has not gone")

        // What that Claude is sent on is the scan's file as it is now, not as the last fetch
        // read it.
        let root = NSTemporaryDirectory() + "fleet-selftest-scan-\(getpid())"
        try? FileManager.default.createDirectory(atPath: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(atPath: root) }
        let state = URL(fileURLWithPath: root + "/state.json")
        let stamp = ISO8601DateFormatter().string(from: Date())
        func verdicts(discord: Int, at: Date) {
            let sources = root + "/sources.json"
            try? #"{"at":"\#(stamp)","scan":0,"edsquare":0,"outlook":0,"discord":\#(discord),"calendar":0}"#
                .write(toFile: sources, atomically: true, encoding: .utf8)
            try? FileManager.default.setAttributes([.modificationDate: at], ofItemAtPath: sources)
        }
        try? #"{"generatedAt":"\#(stamp)","sessionOk":true,"errors":[],"registrations":[],"deadlines":[]}"#
            .write(to: state, atomically: true, encoding: .utf8)
        let hub = HubStore()
        verdicts(discord: 1, at: Date())
        hub.rereadEpitechIfWritten(state)
        expect(hub.epitech?.failure == "discord", true, "a reader that failed is on the bar")
        verdicts(discord: 0, at: Date().addingTimeInterval(60))
        hub.rereadEpitechIfWritten(state)
        expect(hub.epitech?.failure == nil, true,
               "and off it once a later run has written a 0, with no fetch in between")
    }

    /// The retry state machine, on labels launchd does not have, with the kickstart counted
    /// rather than sent: what is checked is what Fleet remembers and what ALERT waits for.
    private static func repairs(_ expect: (Bool, Bool, String) -> Void) {
        let key = "cronRetries", deferredKey = "cronDeferred"
        let saved = UserDefaults.standard.object(forKey: key)
        let savedDeferred = UserDefaults.standard.object(forKey: deferredKey)
        defer {
            UserDefaults.standard.set(saved, forKey: key)
            UserDefaults.standard.set(savedDeferred, forKey: deferredKey)
        }
        let store = LaunchdStore()
        store.repairs = true
        var kicked: [String] = []
        store.kick = { kicked.append($0); return true }
        func job(_ id: String, enabled: Bool = true, failing: Bool = false, busy: Bool = false,
                 deferred: Bool = false, hung: TimeInterval? = nil, allowance: TimeInterval = 3600) -> Launchd.Job {
            Launchd.Job(id: id, name: id, schedule: "", enabled: enabled, failing: failing,
                        triggered: true, ok: !failing, note: "", busy: busy, deferred: deferred, hung: hung,
                        allowance: allowance)
        }
        func remembers(_ id: String, _ key: String = key) -> Bool {
            UserDefaults.standard.dictionary(forKey: key)?[id] != nil
        }
        let now = Date()
        var out = store.repair([job("selftest.a", failing: true), job("selftest.b", deferred: true)], now: now)
        expect(out[0].repairing && remembers("selftest.a") && kicked == ["selftest.a"], true,
               "a failed routine is started again, and ALERT waits")
        expect(remembers("selftest.b"), false, "a deferred one is not started again")
        _ = store.repair([job("selftest.a", enabled: false)], now: now)
        expect(remembers("selftest.a"), true, "launchd listing nothing does not forget the retry")
        out = store.repair([job("selftest.a", failing: true)], now: now + 120)
        expect(out[0].repairing, false, "the retry failed too: not started a third time, ALERT names it")
        out = store.repair([job("selftest.a", failing: true, busy: true, hung: 7200)], now: now + 120)
        expect(out[0].repairing, false, "a retry that hangs is not waited for")
        _ = store.repair([job("selftest.e", busy: true, hung: 7200)], now: now)
        expect(remembers("selftest.e"), true, "a hung run spends the retry")
        _ = store.repair([job("selftest.e", busy: true, hung: 7210)], now: now + 10)
        expect(remembers("selftest.e"), true, "and keeps it spent while it hangs on an exit 0")
        out = store.repair([job("selftest.e", failing: true)], now: now + 20)
        expect(!out[0].repairing && !kicked.contains("selftest.e"), true,
               "killed by hand, it is named in ALERT, not started again")
        _ = store.repair([job("selftest.a")], now: now + 180)
        expect(remembers("selftest.a"), false, "a clean run forgets the retry")
        _ = store.repair([job("selftest.c", failing: true)], now: now)
        _ = store.repair([job("selftest.d")], now: now)
        expect(remembers("selftest.c"), false, "a routine gone from the folder is forgotten")
        _ = store.repair([job("selftest.h", failing: true)], now: now)
        _ = store.repair([], now: now, files: ["selftest.h"])
        expect(remembers("selftest.h"), true, "a plist that does not parse keeps its retry")
        var writes = 0
        let watch = NotificationCenter.default.addObserver(forName: UserDefaults.didChangeNotification,
                                                           object: nil, queue: nil) { _ in writes += 1 }
        _ = store.repair([job("selftest.h", failing: true)], now: now + 1)
        expect(writes == 0, true, "nothing changed, nothing written (\(writes) writes)")
        _ = store.repair([job("selftest.h")], now: now + 2)
        NotificationCenter.default.removeObserver(watch)
        expect(writes > 0, true, "a change is written (\(writes) writes)")

        out = store.repair([job("selftest.f", deferred: true)], now: now)
        expect(out[0].deferredFor == nil && remembers("selftest.f", deferredKey), true,
               "a first deferred run is remembered, not in ALERT")
        out = store.repair([job("selftest.f", deferred: true)], now: now + 5 * 3600)
        expect(out[0].deferredFor == nil, true, "deferred for 5h on an hourly slot: still a wifi outage")
        out = store.repair([job("selftest.f", deferred: true)], now: now + 7 * 3600)
        expect(AlertsBlock.cronAlerts(out) == ["selftest.f deferred 7h"], true,
               "deferred for 7h: ALERT says so (got \(AlertsBlock.cronAlerts(out)))")
        out = store.repair([job("selftest.f", deferred: true, allowance: 3 * 3600)], now: now + 7 * 3600)
        expect(out[0].deferredFor == nil, true, "a 3h allowance waits for 9h")
        _ = store.repair([job("selftest.f", enabled: false)], now: now + 7 * 3600)
        expect(remembers("selftest.f", deferredKey), true, "launchd listing nothing does not reset it")
        _ = store.repair([job("selftest.f", failing: true)], now: now + 8 * 3600)
        expect(remembers("selftest.f", deferredKey), false, "any other exit does")
        _ = store.repair([job("selftest.g", deferred: true)], now: now)
        _ = store.repair([job("selftest.d")], now: now)
        expect(remembers("selftest.g", deferredKey), false, "a deferred routine gone from the folder is forgotten")
        _ = store.repair([job("epitech.scan", failing: true)], now: now)
        expect(kicked.contains("epitech.scan"), false, "epitech.scan is not started again")
        var returns = 0
        store.onNetworkBack = { returns += 1 }
        store.network(true)
        _ = store.repair([job("selftest.w", deferred: true)], now: now)
        expect(kicked.contains("selftest.w"), false, "a network up all along starts no deferred run at once")
        store.network(false)
        store.network(true)
        expect(returns == 1, true, "the network back is told once to what waits on it outside the store")
        _ = store.repair([job("selftest.w", deferred: true), job("selftest.x", busy: true, deferred: true)], now: now)
        expect(kicked.filter { $0 == "selftest.w" }.count == 1 && !kicked.contains("selftest.x"), true,
               "the network back starts a deferred run once, not one already going")
        _ = store.repair([job("selftest.w", deferred: true)], now: now)
        expect(kicked.filter { $0 == "selftest.w" }.count == 1, true, "and only on that return")
        _ = store.repair([job("selftest.w", deferred: true)], now: now + LaunchdStore.deferredRetry)
        expect(kicked.filter { $0 == "selftest.w" }.count == 2, true,
               "still deferred an hour on with the network up: started again")
        store.network(false)
        _ = store.repair([job("selftest.w", deferred: true)], now: now + 3 * LaunchdStore.deferredRetry)
        expect(kicked.filter { $0 == "selftest.w" }.count == 2, true, "not while the network is down")
    }

    // MARK: - Listening ports

    /// Where a KeepAlive job answers is read out of `lsof`, and the one rule that is not
    /// obvious is which port wins when a process holds several: the lowest, not the first
    /// printed. `lsof` prints in file-descriptor order, so tailscaled's SOCKS proxy came
    /// after whatever it had dialled out on.
    private static func ports(_ expect: (Int, Int, String) -> Void) {
        let captured = """
        COMMAND     PID USER   FD   TYPE             DEVICE SIZE/OFF NODE NAME
        Python    52741   mr    3u  IPv4 0x1a2b3c4d5e6f7080      0t0  TCP 127.0.0.1:8766 (LISTEN)
        Python    52802   mr    3u  IPv4 0x1a2b3c4d5e6f7081      0t0  TCP 127.0.0.1:8767 (LISTEN)
        Python    52860   mr    4u  IPv4 0x1a2b3c4d5e6f7082      0t0  TCP 127.0.0.1:8768 (LISTEN)
        tailscal  51900   mr   11u  IPv6 0x1a2b3c4d5e6f7083      0t0  TCP [::1]:41641 (LISTEN)
        tailscal  51900   mr   12u  IPv4 0x1a2b3c4d5e6f7084      0t0  TCP 127.0.0.1:1055 (LISTEN)
        """
        let found = Launchd.parseListening(captured)
        expect(found[52741] ?? 0, 8766, "the first server's port comes off its pid")
        expect(found[52802] ?? 0, 8767, "the second server's port comes off its pid")
        expect(found[52860] ?? 0, 8768, "the third server's port comes off its pid")
        expect(found[51900] ?? 0, 1055, "a process on two ports shows the lower one")
        expect(found[1] ?? 0, 0, "a pid that listens on nothing has no port")
    }

    // MARK: - Hooks against the transcript

    /// A prompt typed during a turn is queued: its hook fires as it is typed, the turn's Stop
    /// then says ready, and the queued prompt starts 42 ms later with no hook of its own.
    /// A first prompt held behind the SessionStart hooks: the screen of 01-10, when one of them
    /// hung for its 60 s timeout and the tile said READY throughout.
    private static func heldPrompt(_ expect: (Bool, Bool, String) -> Void) {
        let box = """
        ────────────────
        ❯
        ────────────────
          fleet | Opus 5.5 – xhigh | 0% token – 1M | @main – up to date
          ▸▸ bypass permissions on (shift+tab to cycle)
        """
        let held = "❯ fleet should have a way\n\n+ Marinating… (running SessionStart hooks… 6/7 · 10s)\n\n" + box
        expect(TerminalWatch.read(held) == .working, true, "a prompt held behind SessionStart hooks is work")
        expect(TerminalWatch.read(box) == .unknown, true, "the same screen with no spinner says nothing")
        // The screen of 07-10: eight minutes into one thought, the tile said NEEDS YOU.
        let thinking = "❯ then the next one\n\n· Roosting… (8m 37s · ↓ 15.0k tokens · deep in thought with xhigh effort)\n\n" + box
        expect(TerminalWatch.read(thinking) == .working, true, "a long thought, words after the token counter, is work")
        let writing = "❯ call it spending\n\n· Precipitating… (3m 7s · ↓ 12.0k tokens)\n\n" + box
        expect(TerminalWatch.read(writing) == .working, true, "the plain spinner is still work")
        // The screen of 12-10: a first thought, no token counter until its block lands.
        let silent = "❯ make the circle bigger\n\n✱ Billowing… (4m 39s · deep in thought with xhigh effort)\n\n" + box
        expect(TerminalWatch.read(silent) == .working, true, "a spinner with no token counter yet is work")
        let quoted = "❯ why blue on Billowing… (4m 39s · deep in thought with xhigh effort)\n\n" + box
        expect(TerminalWatch.read(quoted) == .unknown, true, "a spinner quoted in a prompt is not one")
        let codex = "Working (38m 20s · esc to interrupt)"
        expect(TerminalWatch.read(codex) == .working, true, "Codex's working spinner is recognized")
    }

    private static func queuedPrompt(_ expect: (Int, Int, String) -> Void) {
        let path = NSTemporaryDirectory() + "fleet-selftest-queued-\(getpid()).jsonl"
        defer { try? FileManager.default.removeItem(atPath: path) }
        // Half a second past a whole one: a Stop is kept to the second, and a prompt 42 ms after
        // a Stop taken in the last 42 ms of its second fell in the next one (2 runs in 40).
        let stop = Date(timeIntervalSince1970: floor(Date().timeIntervalSince1970) - 9.5)
        func stamp(_ d: Date) -> String {
            let f = ISO8601DateFormatter()
            f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
            return f.string(from: d)
        }
        try? (#"{"type":"user","timestamp":"\#(stamp(stop.addingTimeInterval(0.042)))","cwd":"/tmp","message":{"content":[{"type":"text","text":"why does the bar move"}]}}"# + "\n")
            .write(toFile: path, atomically: true, encoding: .utf8)
        let info = TranscriptStore().info(for: path)
        let ready = Hooks.Record(state: .ready, at: Date(timeIntervalSince1970: floor(stop.timeIntervalSince1970)), pids: [])
        expect(SessionRegistry.ranked(ready, heuristic: .running, info: info, cpu: 0, now: Date()) == .running ? 1 : 0, 1,
               "a queued prompt starting just after the Stop is work, not ready")
        let before = Hooks.Record(state: .ready, at: Date(timeIntervalSince1970: floor(stop.timeIntervalSince1970) + 1), pids: [])
        expect(SessionRegistry.ranked(before, heuristic: .running, info: info, cpu: 0, now: Date()) == .ready ? 1 : 0, 1,
               "and a Stop after the prompt still reads ready")
        let later = Date().addingTimeInterval(60)
        expect(SessionRegistry.derivedState(info: info, cpu: 0, startedAt: stop.addingTimeInterval(-60), now: later) == .awaitingAnswer ? 1 : 0, 1,
               "a turn owed and silent reads as a question")
        expect(SessionRegistry.derivedState(info: info, cpu: 0, startedAt: Date(), now: later) == .ready ? 1 : 0, 1,
               "and the same turn owed from before a resume reads ready")
    }

    /// A session resumed in a renamed folder is bound to its file in the old one. The next file
    /// born in the new folder (a headless run's) is not its, and once took its place (22-10).
    private static func rescuedBinding(_ expect: (Bool, Bool, String) -> Void) {
        let cwd = NSTemporaryDirectory() + "fleet-selftest-bind-\(getpid())"
        let dir = TranscriptStore.projectDirectory(for: cwd)
        let old = cwd + ".jsonl"
        try? FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
        defer {
            try? FileManager.default.removeItem(atPath: dir)
            try? FileManager.default.removeItem(atPath: old)
        }
        try? "".write(toFile: old, atomically: true, encoding: .utf8)
        try? "".write(toFile: dir + "/headless.jsonl", atomically: true, encoding: .utf8)
        let registry = SessionRegistry()
        // No such pid: macOS stops at 99998, so nothing names a `--resume` for it.
        let proc = ClaudeProcess(pid: 999_999, ppid: 1, cwd: cwd, tty: "",
                                 startedAt: Date().addingTimeInterval(-3600), cpuNanos: 0)
        registry.bindings[proc.pid] = old
        registry.bind([proc])
        expect(registry.bindings[proc.pid] == old, true,
               "a session bound outside its folder keeps its file when a new one appears there")
    }

    /// Two windows on one conversation write the same record in turn; each keeps the file, and
    /// a pid that only guessed it loses it (26-10: the twin showed as an empty NEW card).
    private static func twinBinding(_ expect: (Bool, Bool, String) -> Void) {
        let path = NSTemporaryDirectory() + "fleet-selftest-twin-\(getpid()).jsonl"
        try? "".write(toFile: path, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(atPath: path) }
        let hour = Date().addingTimeInterval(-3600)
        let procs = [99_997, 99_998, 99_999].map {
            ClaudeProcess(pid: $0, ppid: 1, cwd: "/tmp", tty: "", startedAt: hour, cpuNanos: 0)
        }
        let registry = SessionRegistry()
        registry.bindings[99_999] = path
        for (pid, ago) in [(pid_t(99_997), 20.0), (99_998, 10)] {
            registry.bindFromHooks(procs, records: ["twin": Hooks.Record(
                state: .running, at: Date().addingTimeInterval(-ago), pids: [pid], transcriptPath: path)])
        }
        expect(registry.bindings[99_997] == path && registry.bindings[99_998] == path, true,
               "both windows resumed on one conversation keep its file")
        expect(registry.bindings[99_999] == nil, true, "a guess on that file gives it up")
    }

    /// Each of two windows on one conversation shows its own state (30-10: both said NEEDS
    /// YOU when one was asking).
    private static func twinStates(_ expect: (Bool, Bool, String) -> Void) {
        let status: [pid_t: String] = [1: "idle", 2: "waiting", 3: "waiting"]
        let states = SessionRegistry.twinStates([1: "a", 2: "a", 3: "b"]) { status[$0] }
        expect(states[1] == .ready && states[2] == .awaitingAnswer, true,
               "twins on one conversation: only the one asking needs you")
        expect(states[3] == nil, true, "a session alone on its file keeps the hook's state")
    }

    private static func vcxWaiting(_ expect: (Bool, Bool, String) -> Void) {
        let dir = NSTemporaryDirectory() + "fleet-selftest-vcx-\(getpid())"
        try? FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(atPath: dir) }
        func write(_ states: [String], at second: TimeInterval) {
            let path = dir + "/1.json"
            let body = #"{"sessions":["# + states.map { #"{"state":"\#($0)"}"# }.joined(separator: ",") + "]}"
            try? body.write(toFile: path, atomically: true, encoding: .utf8)
            try? FileManager.default.setAttributes([.modificationDate: Date(timeIntervalSince1970: second)], ofItemAtPath: path)
        }
        write(["working"], at: 1)
        _ = VCX.newlyWaiting(in: dir)
        write(["waiting"], at: 2)
        expect(VCX.newlyWaiting(in: dir), true, "a VCX session that starts waiting refreshes at once")
        write(["waiting", "working"], at: 3)
        expect(VCX.newlyWaiting(in: dir), false, "one already waiting does not refresh again")
        write(["waiting", "waiting"], at: 4)
        expect(VCX.newlyWaiting(in: dir), true, "a second window waiting in the same process does")

        let rust = dir + "-rust"
        defer { try? FileManager.default.removeItem(atPath: rust) }
        var raised = false
        let retry = VCX.missingFolderRetry
        VCX.missingFolderRetry = 0.1
        defer { VCX.missingFolderRetry = retry }
        VCX.watchWaiting(rust) { raised = true }
        try? FileManager.default.createDirectory(atPath: rust, withIntermediateDirectories: true)
        RunLoop.main.run(until: Date() + 0.5)
        try? #"{"sessions":[{"state":"waiting"}]}"#.write(toFile: rust + "/1.json", atomically: true, encoding: .utf8)
        let deadline = Date() + 3
        while !raised && Date() < deadline { RunLoop.main.run(until: Date() + 0.1) }
        expect(raised, true, "VCX Rust: a session waiting in a fleet folder made after Fleet started refreshes at once")
        expect(VCX.newlyWaiting(in: dir), false, "VCX Rust: its folder's counts leave the Swift app's untouched")
    }

    private static func freshSession(_ expect: (Int, Int, String) -> Void) {
        let path = NSTemporaryDirectory() + "fleet-selftest-fresh-\(getpid()).jsonl"
        defer { try? FileManager.default.removeItem(atPath: path) }
        let local = #"{"type":"user","timestamp":"2026-10-13T09:00:00.000Z","cwd":"/tmp","message":{"content":[{"type":"text","text":"<command-name>/model</command-name>"}]}}"# + "\n"
        try? local.write(toFile: path, atomically: true, encoding: .utf8)
        expect(TranscriptStore().info(for: path)?.untouched == true ? 1 : 0, 1,
               "a session that has only run a local command is still new")
        let reply = #"{"type":"assistant","timestamp":"2026-10-13T09:00:05.000Z","cwd":"/tmp","message":{"id":"m1","content":[{"type":"text","text":"Done."}]}}"# + "\n"
        try? (local + reply).write(toFile: path, atomically: true, encoding: .utf8)
        expect(TranscriptStore().info(for: path)?.untouched == false ? 1 : 0, 1,
               "and one Claude has answered is not")
        let summary = #"{"type":"user","timestamp":"2026-10-13T09:00:00.000Z","isCompactSummary":true,"isVisibleInTranscriptOnly":true,"message":{"content":"This session is being continued from a previous conversation that ran out of context."}}"# + "\n"
        try? summary.write(toFile: path, atomically: true, encoding: .utf8)
        expect(TranscriptStore().info(for: path)?.untouched == false ? 1 : 0, 1,
               "nor one whose tail holds only a compaction's summary")
    }

    // MARK: - Sub-agents

    /// A cold read starts `transcriptTailBytes` from the end, inside a line, and that line was in
    /// neither the head nor the tail. When it was the notification ending an agent, the tile
    /// counted the agent until the next restart (30-09: epitech, SUB-AGENTS 1 while READY).
    private static func cutLine(_ expect: (Int, Int, String) -> Void) {
        let root = NSTemporaryDirectory() + "fleet-selftest-cut-\(getpid())"
        let session = root + "/session.jsonl"
        let agents = root + "/session/subagents"
        try? FileManager.default.createDirectory(atPath: agents, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(atPath: root) }
        try? #"{"agentType":"general-purpose","description":"Fares","toolUseId":"toolu_cut"}"#
            .write(toFile: agents + "/agent-c.meta.json", atomically: true, encoding: .utf8)
        try? "".write(toFile: agents + "/agent-c.jsonl", atomically: true, encoding: .utf8)

        let stamp = ISO8601DateFormatter().string(from: Date())
        let ended = #"{"type":"user","timestamp":"\#(stamp)","message":{"content":"<task-notification>\n<tool-use-id>toolu_cut</tool-use-id>\n<status>completed</status>\n</task-notification>"}}"# + "\n"
        var text = #"{"type":"assistant","timestamp":"\#(stamp)","message":{"id":"m1","content":[{"type":"tool_use","id":"toolu_cut","name":"Agent","input":{"description":"Fares"}}]}}"# + "\n"
            + #"{"type":"user","timestamp":"\#(stamp)","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_cut","content":[{"type":"text","text":"Async agent launched successfully."}]}]}}"# + "\n"
            + ended
        // After it, exactly the tail's size less half of it: the cold read starts mid-notification.
        func filler(_ n: Int) -> String {
            #"{"type":"assistant","timestamp":"\#(stamp)","message":{"id":"p","content":[{"type":"text","text":""#
                + String(repeating: "x", count: n) + #""}]}}"# + "\n"
        }
        let overhead = filler(0).utf8.count
        var rest = Config.transcriptTailBytes - ended.utf8.count / 2
        while rest > 4000 + 2 * overhead {
            text += filler(4000)
            rest -= filler(4000).utf8.count
        }
        text += filler(rest - overhead)
        try? text.write(toFile: session, atomically: true, encoding: .utf8)
        expect(TranscriptStore().info(for: session)?.unfinishedAgentIDs.count ?? -1, 0,
               "a notification cut by a cold read's start still ends its agent")
    }

    /// A transcript with an agent launched into the background, written the way Claude Code
    /// writes one: the call is answered at once, the agent's own file lives in a sibling
    /// directory, and the only thing that ever says it finished is a `<task-notification>`
    /// arriving turns later.
    private static func subagents(_ expect: (Int, Int, String) -> Void) {
        let root = NSTemporaryDirectory() + "fleet-selftest-\(getpid())"
        let session = root + "/session.jsonl"
        let agents = root + "/session/subagents"
        try? FileManager.default.createDirectory(atPath: agents, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(atPath: root) }

        let call = "toolu_selftest"
        func stamp(_ secondsAgo: TimeInterval) -> String {
            ISO8601DateFormatter().string(from: Date().addingTimeInterval(-secondsAgo))
        }
        func append(_ line: String) {
            let data = Data((line + "\n").utf8)
            if let handle = FileHandle(forWritingAtPath: session) {
                handle.seekToEndOfFile()
                handle.write(data)
                try? handle.close()
            } else {
                try? data.write(to: URL(fileURLWithPath: session))
            }
            // The store skips a file whose size and mtime have not moved, and a test that
            // writes twice in the same millisecond would read its own stale cache.
            try? FileManager.default.setAttributes([.modificationDate: Date()],
                                                   ofItemAtPath: session)
        }

        try? #"{"agentType":"general-purpose","description":"Audit the palette","toolUseId":"\#(call)"}"#
            .write(toFile: agents + "/agent-x.meta.json", atomically: true, encoding: .utf8)
        try? #"""
        {"type":"assistant","isSidechain":true,"timestamp":"\#(stamp(30))","message":{"id":"m1","content":[{"type":"tool_use","id":"toolu_inner","name":"Grep","input":{"pattern":"contrast"}}]}}
        """#.write(toFile: agents + "/agent-x.jsonl", atomically: true, encoding: .utf8)

        append(#"{"type":"user","timestamp":"\#(stamp(120))","cwd":"/tmp","message":{"content":[{"type":"text","text":"audit the palette"}]}}"#)
        append(#"{"type":"assistant","timestamp":"\#(stamp(119))","message":{"id":"m2","content":[{"type":"tool_use","id":"\#(call)","name":"Agent","input":{"description":"Audit the palette"}}]}}"#)
        append(#"{"type":"user","timestamp":"\#(stamp(118))","message":{"content":[{"type":"tool_result","tool_use_id":"\#(call)","content":[{"type":"text","text":"Async agent launched successfully."}]}]}}"#)
        append(#"{"type":"assistant","timestamp":"\#(stamp(117))","message":{"id":"m3","content":[{"type":"text","text":"Started it."}]}}"#)

        let store = TranscriptStore()
        let launched = store.info(for: session)
        expect(launched?.unfinishedAgentIDs.count ?? -1, 1,
               "an answered Agent call is still an agent out")
        expect(launched?.subagents.count ?? -1, 1,
               "and its own transcript is found and read")
        expect(launched?.hasPendingTool == true ? 1 : 0, 0,
               "with nothing pending on the main thread")

        // A VCX window names its Claude conversation; its hook record names the file.
        let thread = "00000000-0000-0000-0000-00000000f1ee"
        let hook = (Hooks.stateDirectory as NSString).appendingPathComponent(thread + ".json")
        try? #"{"state":"ready","at":\#(Date().timeIntervalSince1970),"transcript":"\#(session)"}"#
            .write(toFile: hook, atomically: true, encoding: .utf8)
        let window: [String: Any] = ["pid": pid_t(42), "startedAt": UInt64(100), "cwd": "/tmp", "state": "pending",
                                     "prompt": "audit", "threadId": "claude:" + thread]
        expect(VCX.session(window, pid: 42, startedAt: 100, path: "/tmp/42.json")?.subagents.count ?? -1, 1,
               "a VCX window counts the agents of its Claude conversation")
        try? FileManager.default.removeItem(atPath: hook)

        append(#"{"type":"user","timestamp":"\#(stamp(5))","message":{"content":[{"type":"text","text":"<task-notification>\n<tool-use-id>\#(call)</tool-use-id>\n<status>completed</status>\n</task-notification>"}]}}"#)

        let done = store.info(for: session)
        expect(done?.unfinishedAgentIDs.count ?? -1, 0,
               "a task-notification ends it")
        expect(done?.subagents.count ?? -1, 0,
               "and the tile stops counting it")

        // Woken up again by a SendMessage: its meta still names the ended spawn.
        append(#"{"type":"assistant","timestamp":"\#(stamp(5))","message":{"id":"m3b","content":[{"type":"tool_use","id":"toolu_resume","name":"SendMessage","input":{"to":"x","message":"round 2"}}]}}"#)
        append(#"{"type":"user","timestamp":"\#(stamp(5))","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_resume","content":[{"type":"text","text":"{\"success\":true,\"message\":\"Resuming agent x\",\"resumedAgentId\":\"x\"}"}]}]}}"#)
        expect(store.info(for: session)?.subagents.count ?? -1, 1,
               "an agent resumed by SendMessage is out again")
        append(#"{"type":"user","timestamp":"\#(stamp(5))","message":{"content":[{"type":"text","text":"<task-notification>\n<tool-use-id>toolu_resume</tool-use-id>\n<status>completed</status>\n</task-notification>"}]}}"#)
        expect(store.info(for: session)?.subagents.count ?? -1, 0,
               "until the notification naming the SendMessage")

        // Spawned further back than a cold read's tail, and nothing has ended it since.
        try? #"{"agentType":"general-purpose","description":"Fix the corners","toolUseId":"toolu_old"}"#
            .write(toFile: agents + "/agent-y.meta.json", atomically: true, encoding: .utf8)
        try? FileManager.default.copyItem(atPath: agents + "/agent-x.jsonl", toPath: agents + "/agent-y.jsonl")
        append(#"{"type":"assistant","timestamp":"\#(stamp(4))","message":{"id":"m3c","content":[{"type":"tool_use","id":"toolu_old","name":"Agent","input":{"description":"Fix the corners"}}]}}"#)
        append(#"{"type":"user","timestamp":"\#(stamp(4))","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_old","content":[{"type":"text","text":"Async agent launched successfully.\nagentId: y (internal ID)"}]}]}}"#)
        // Run in the foreground: its report is the tool_result, and no notification follows.
        append(#"{"type":"assistant","timestamp":"\#(stamp(4))","message":{"id":"m3e","content":[{"type":"tool_use","id":"toolu_fg","name":"Agent","input":{"description":"Review it"}}]}}"#)
        append(#"{"type":"user","timestamp":"\#(stamp(4))","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_fg","content":[{"type":"text","text":"PASS"}]}]},"toolUseResult":{"status":"completed","agentId":"z"}}"#)
        let padding = #"{"type":"assistant","timestamp":"\#(stamp(3))","message":{"id":"m3d","content":[{"type":"text","text":"\#(String(repeating: "x", count: 4000))"}]}}"#
        for _ in 0 ..< (Config.transcriptTailBytes / 4000 + 2) { append(padding) }
        expect(TranscriptStore().info(for: session)?.subagents.count ?? -1, 1,
               "an agent spawned before the parsed tail is still out after a restart")
        expect(TranscriptStore().info(for: session)?.unfinishedAgentIDs.contains("toolu_fg") == true ? 1 : 0, 0,
               "a foreground agent that reported back before the parsed tail is not out")

        // Taken down with its session: the resume names it by its own id, and no call.
        append(#"{"type":"user","timestamp":"\#(stamp(2))","queueTranscriptOnly":true,"message":{"content":"<task-notification>\n<task-id>y</task-id>\n<status>stopped</status>\n<summary>1 background agent didn't finish before the previous session ended</summary>\n</task-notification>"}}"#)
        expect(TranscriptStore().info(for: session)?.subagents.count ?? -1, 0,
               "an agent its session took down with it is out no longer")

        // A shell moved to the background and then stopped by hand: no notification follows.
        append(#"{"type":"assistant","timestamp":"\#(stamp(4))","message":{"id":"m4","content":[{"type":"tool_use","id":"toolu_sh","name":"Bash","input":{"command":"sleep 99"}}]}}"#)
        append(#"{"type":"user","timestamp":"\#(stamp(3))","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_sh","content":"Command did not complete within its 120s timeout and was moved to the background (ID: b1x2y3z). Output is being written to: /tmp/x"}]}}"#)
        expect(store.info(for: session)?.backgroundShellsStartedAt.count ?? -1, 1,
               "a shell moved to the background is a shell out")
        append(#"{"type":"assistant","timestamp":"\#(stamp(2))","message":{"id":"m5","content":[{"type":"tool_use","id":"toolu_stop","name":"TaskStop","input":{"task_id":"b1x2y3z"}}]}}"#)
        append(#"{"type":"user","timestamp":"\#(stamp(1))","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_stop","content":"{\"message\":\"Successfully stopped task: b1x2y3z (sleep 99)\",\"task_id\":\"b1x2y3z\"}"}]}}"#)
        expect(store.info(for: session)?.backgroundShellsStartedAt.count ?? -1, 0,
               "and TaskStop ends it")

        // Finished while a turn was running: the notification is queued, and written as an
        // attachment rather than a user entry. A prompt typed over a working session, likewise.
        append(#"{"type":"assistant","timestamp":"\#(stamp(4))","message":{"id":"m6","content":[{"type":"tool_use","id":"toolu_sh2","name":"Bash","input":{"command":"sleep 99"}}]}}"#)
        append(#"{"type":"user","timestamp":"\#(stamp(3))","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_sh2","content":"Command running in background with ID: b2x2y2z. Output is being written to: /tmp/y"}]}}"#)
        expect(store.info(for: session)?.backgroundShellsStartedAt.count ?? -1, 1,
               "a shell started in the background is a shell out")
        append(#"{"type":"attachment","timestamp":"\#(stamp(2))","attachment":{"type":"queued_command","commandMode":"task-notification","prompt":"<task-notification>\n<task-id>b2x2y2z</task-id>\n<tool-use-id>toolu_sh2</tool-use-id>\n<status>completed</status>\n</task-notification>"}}"#)
        expect(store.info(for: session)?.backgroundShellsStartedAt.count ?? -1, 0,
               "and a queued task-notification ends it")
        // Done before its own tool_result is written: the notification is stamped first.
        append(#"{"type":"attachment","timestamp":"\#(stamp(4))","attachment":{"type":"queued_command","commandMode":"task-notification","prompt":"<task-notification>\n<task-id>b4x4y4z</task-id>\n<tool-use-id>toolu_sh4</tool-use-id>\n<status>completed</status>\n</task-notification>"}}"#)
        append(#"{"type":"user","timestamp":"\#(stamp(3))","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_sh4","content":"Command running in background with ID: b4x4y4z. Output is being written to: /tmp/w"}]}}"#)
        expect(store.info(for: session)?.backgroundShellsStartedAt.count ?? -1, 0,
               "a notification stamped before its shell's launch still ends it")
        // A workflow reports back the same way a background shell does, and its journal says
        // how far it has got: the phase of the last agent started, that phase's agents done.
        // The last line is half-written, as it is while an agent is being started.
        let wf = root + "/session/subagents/workflows/wf_1"
        try? FileManager.default.createDirectory(atPath: wf, withIntermediateDirectories: true)
        try? #"export const meta = { name: 'break-history-audit', phases: [{ title: 'Map' }, { title: 'Verify', detail: 'x' }, { title: 'Synthesize' }] }"#
            .write(toFile: root + "/wf.js", atomically: true, encoding: .utf8)
        try? [#"{"type":"launched"}"#,
              #"{"type":"started","key":"k1","agentId":"a1","label":"map","phase":"Map"}"#,
              #"{"type":"result","key":"k1","value":"long"}"#,
              #"{"type":"started","key":"k2","agentId":"a2","label":"v:1","phase":"Verify"}"#,
              #"{"type":"started","key":"k3","agentId":"a3","label":"v:2","phase":"Verify"}"#,
              #"{"type":"result","key":"k2","value":"long"}"#,
              #"{"type":"started","key":"k4""#].joined(separator: "\n")
            .write(toFile: wf + "/journal.jsonl", atomically: true, encoding: .utf8)
        append(#"{"type":"assistant","timestamp":"\#(stamp(4))","message":{"id":"m7","content":[{"type":"tool_use","id":"toolu_wf","name":"Workflow","input":{"script":"x"}}]}}"#)
        append(#"{"type":"user","timestamp":"\#(stamp(3))","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_wf","content":"Workflow launched in background. Task ID: w087be80a\nSummary: audit\nTranscript dir: \#(wf)\nScript file: \#(root)/wf.js\n"}]}}"#)
        expect(store.info(for: session)?.backgroundShellsStartedAt.count ?? -1, 1,
               "a workflow launched is a task out")
        let pill = store.info(for: session)?.workflow?.pill() ?? "none"
        expect(pill == "50% · 0m left" ? 1 : 0, 1,
               "its journal reads as how far along and time to go (got \(pill))")
        append(#"{"type":"user","timestamp":"\#(stamp(2))","message":{"content":"<task-notification>\n<task-id>w087be80a</task-id>\n<tool-use-id>toolu_wf</tool-use-id>\n<status>completed</status>\n</task-notification>"}}"#)
        expect(store.info(for: session)?.backgroundShellsStartedAt.count ?? -1, 0,
               "and its task-notification ends it")
        let before = store.info(for: session)?.lastPromptAt
        append(#"{"type":"attachment","timestamp":"\#(stamp(1))","attachment":{"type":"queued_command","commandMode":"prompt","prompt":[{"type":"text","text":"and the icons"}]}}"#)
        let after = store.info(for: session)
        expect(after?.lastPromptAt != nil && after?.lastPromptAt != before ? 1 : 0, 1,
               "a prompt queued over a running turn counts as a prompt")
        expect(after?.preview.last?.text == "and the icons" ? 1 : 0, 1,
               "and shows on the tile")

        // What a resume writes for a shell its last process took down: for the record, no turn.
        append(#"{"type":"assistant","timestamp":"\#(stamp(1))","message":{"id":"m8","content":[{"type":"text","text":"Done."}]}}"#)
        append(#"{"type":"user","timestamp":"\#(stamp(0))","queueTranscriptOnly":true,"origin":{"kind":"task-notification"},"message":{"content":"<task-notification>\n<task-id>b9x9y9z</task-id>\n<tool-use-id>toolu_gone</tool-use-id>\n<status>stopped</status>\n<summary>Background shell command didn't finish before the previous session ended</summary>\n</task-notification>"}}"#)
        let resumed = store.info(for: session)
        expect(resumed?.turnOpen == false ? 1 : 0, 1,
               "a transcript-only notification after a resume opens no turn")
        expect(resumed?.preview.last?.text == "Done." ? 1 : 0, 1,
               "and is not a line on the tile")

        // What a compaction writes when it runs on a session idle at its prompt.
        append(#"{"type":"user","timestamp":"\#(stamp(0))","isCompactSummary":true,"isVisibleInTranscriptOnly":true,"message":{"content":"This session is being continued from a previous conversation that ran out of context."}}"#)
        let compacted = store.info(for: session)
        expect(compacted?.turnOpen == false ? 1 : 0, 1,
               "the summary of an idle compaction opens no turn")
        expect(compacted?.preview.last?.text == "Done." ? 1 : 0, 1,
               "and is not a line on the tile")

        // A shell started well before the tail a cold read covers, and nothing ending it since:
        // a Fleet started now must still count it.
        append(#"{"type":"assistant","timestamp":"\#(stamp(4))","message":{"id":"m8","content":[{"type":"tool_use","id":"toolu_sh3","name":"Bash","input":{"command":"sleep 99"}}]}}"#)
        append(#"{"type":"user","timestamp":"\#(stamp(3))","message":{"content":[{"type":"tool_result","tool_use_id":"toolu_sh3","content":"Command running in background with ID: b3x3y3z. Output is being written to: /tmp/z"}]}}"#)
        let filler = #"{"type":"assistant","timestamp":"\#(stamp(2))","message":{"id":"m9","content":[{"type":"text","text":"\#(String(repeating: "x", count: 4000))"}]}}"#
        for _ in 0 ..< (Config.transcriptTailBytes / 4000 + 2) { append(filler) }
        expect(TranscriptStore().info(for: session)?.backgroundShellsStartedAt.count ?? -1, 1,
               "a shell started before the parsed tail is still a shell out after a restart")
    }

    // MARK: - Ghosts

    /// Two real processes, told apart only by the `CLAUDE_PID` they were started with: one names
    /// a pid nothing holds, the other names this process, which is alive and started first.
    private static func ghosts(_ expect: (Bool, Bool, String) -> Void) {
        var dead: pid_t = 99_000
        while kill(dead, 0) == 0 { dead += 1 }
        let installed = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("fleet-check/Applications/sleep")
        try? FileManager.default.createDirectory(at: installed.deletingLastPathComponent(), withIntermediateDirectories: true)
        try? FileManager.default.removeItem(at: installed)
        try? FileManager.default.copyItem(atPath: "/bin/sleep", toPath: installed.path)
        func spawn(owner: pid_t, from binary: String = "/bin/sleep") -> Process {
            let p = Process()
            p.executableURL = URL(fileURLWithPath: binary)
            p.arguments = ["30"]
            p.environment = ["CLAUDE_PID": String(owner)]
            try? p.run()
            return p
        }
        // ~/Applications is a symlink, and the kernel reports the real path under it.
        let linked = URL(fileURLWithPath: NSHomeDirectory() + "/Applications")
            .resolvingSymlinksInPath().appendingPathComponent(".fleet-check-sleep")
        try? FileManager.default.removeItem(at: linked)
        try? FileManager.default.copyItem(atPath: "/bin/sleep", toPath: linked.path)
        let orphan = spawn(owner: dead), child = spawn(owner: getpid())
        let app = spawn(owner: dead, from: installed.path)
        let userApp = spawn(owner: dead, from: linked.path)
        defer {
            orphan.terminate(); child.terminate(); app.terminate(); userApp.terminate()
            try? FileManager.default.removeItem(at: linked)
        }
        usleep(200_000)

        let found = Dictionary(uniqueKeysWithValues: Reaper.candidates().map { ($0.pid, $0.kind) })
        expect(found[orphan.processIdentifier] == .ghost, true, "ghosts: a tool process is a candidate")
        expect(app.isRunning && found[app.processIdentifier] == nil, true,
               "an installed app a session opened is not a ghost")
        expect(userApp.isRunning && found[userApp.processIdentifier] == nil, true,
               "an app in ~/Applications a session relaunched is not a ghost")
        expect(Reaper.ownerGone(orphan.processIdentifier), true, "its session gone, it is a ghost")
        expect(Reaper.ownerGone(child.processIdentifier), false, "its session alive, it is left alone")
    }
}
