import AppKit

/// The state the checker (`~/.claude/skills/checker`) keeps on disk. The app reads it here; nothing talks to a
/// running app.
enum Store {
    static let state = URL(fileURLWithPath: NSHomeDirectory()).appending(path: ".local/state/watcher")
    static var inbox: URL { state.appending(path: "inbox") }

    /// Today's line by its hour alone, written the French way (10h40); an older one with its day (13/10 10h40).
    static func when(_ ms: Double, now: Date = Date(), day: Bool = false) -> String {
        let date = Date(timeIntervalSince1970: ms / 1000)
        return (!day && Calendar.current.isDate(date, inSameDayAs: now) ? hour : dayAndHour).string(from: date)
    }

    /// Made once: a formatter made per call was a third of the checks list's redraw.
    private static let hour = formatter("HH'h'mm")
    private static let dayAndHour = formatter("dd/MM HH'h'mm")

    private static func formatter(_ format: String) -> DateFormatter {
        let f = DateFormatter()
        f.dateFormat = format
        return f
    }

    static func lines(in folder: URL) -> [InboxItem] {
        let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
        return files.filter { $0.pathExtension == "json" }
            .compactMap { try? JSONDecoder().decode(InboxItem.self, from: Data(contentsOf: $0)) }
            .sorted { $0.at < $1.at }
    }

    /// Where VCX Rust and VCX keep their saved records (`native/<folder>/<record>.json`). Moved aside in the selftest.
    nonisolated(unsafe) static var nativeRecords = [".local/state/vcx-rust/worker/native", ".local/state/vcx/native"]
        .map { URL(fileURLWithPath: NSHomeDirectory()).appending(path: $0) }

    /// The Claude conversation a line resumes: a `native:<record>` by the thread its record holds, each follow-up of
    /// one conversation naming a record of its own.
    static func conversation(of session: String) -> String {
        var thread = session
        if session.hasPrefix("native:") {
            let record = "\(session.dropFirst(7)).json"
            let folders = nativeRecords.flatMap { (try? FileManager.default.contentsOfDirectory(at: $0, includingPropertiesForKeys: nil)) ?? [] }
            thread = folders.lazy.compactMap { (try? Data(contentsOf: $0.appending(path: record)))
                .flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }?["threadId"] as? String }.first ?? session
        }
        return thread.hasPrefix("claude:") ? String(thread.dropFirst(7)) : thread
    }

    /// Lines of one kind as one, the newest: an hourly alarm (mac-recon) left the same line five times.
    static func fused(_ lines: [InboxItem]) -> [InboxItem] {
        var newest: [String: InboxItem] = [:]
        for var line in lines {
            line.older = newest[kind(line)].map { ($0.older ?? []) + [$0.id] }
            newest[kind(line)] = line
        }
        return lines.compactMap { newest[kind($0)]?.id == $0.id ? newest[kind($0)] : nil }
    }

    /// What makes lines one kind (22/11: "the same kind… should appear as 1"): a tool's lines by the name their ids
    /// start with (recon-mac-<hex>, its start and end of day alike; plan-<date>), a follow-up's by its subject without
    /// the clock time (Task 2 slot 06:02, 06:38…). mac-guard's lines stay apart: each stopped a different process.
    static func kind(_ line: InboxItem) -> String {
        if line.kind != "guard", line.entries?.isEmpty ?? true,
           let tail = line.id.range(of: #"-(\d{4}-\d{2}-\d{2}.*|[0-9a-f]{6,})$"#, options: .regularExpression),
           tail.lowerBound > line.id.startIndex {
            return "tool " + line.id[..<tail.lowerBound]
        }
        // 01/12: four lines of one recon conversation under four subjects stayed four items, each a VCX window on it.
        if line.kind != "guard", line.entries?.isEmpty == false, let session = line.session { return "conversation " + conversation(of: session) }
        return line.subject.replacingOccurrences(of: #"\s*\b\d{1,2}[:h]\d{2}\b"#, with: "", options: .regularExpression)
    }

    /// Sets a line aside as done (`done/`, still on disk). False when no such line waits.
    @discardableResult
    static func take(_ id: String, in folder: URL = inbox) -> Bool {
        let from = folder.appending(path: "\(id).json")
        guard FileManager.default.fileExists(atPath: from.path) else { return false }
        let done = folder.appending(path: "done")
        try? FileManager.default.createDirectory(at: done, withIntermediateDirectories: true)
        try? FileManager.default.removeItem(at: done.appending(path: "\(id).json"))
        return (try? FileManager.default.moveItem(at: from, to: done.appending(path: "\(id).json"))) != nil
    }

    /// A line set aside, back among the lines. False when `done/` has no such line.
    static func restore(_ id: String, in folder: URL = inbox) -> Bool {
        (try? FileManager.default.moveItem(at: folder.appending(path: "done/\(id).json"), to: folder.appending(path: "\(id).json"))) != nil
    }

    /// Claude Code's own folder: its transcripts, and a file per running session. Moved aside in the selftest.
    nonisolated(unsafe) static var claude = URL(fileURLWithPath: NSHomeDirectory()).appending(path: ".claude")

    /// The folder a session ran in, read from its transcript: `claude --resume` finds it only from there.
    static func folder(of session: String) -> String? {
        restore(session)
        let projects = (try? FileManager.default.contentsOfDirectory(at: claude.appending(path: "projects"), includingPropertiesForKeys: nil)) ?? []
        for project in projects {
            guard let file = try? FileHandle(forReadingFrom: project.appending(path: "\(session).jsonl")) else { continue }
            defer { try? file.close() }
            let head = String(decoding: (try? file.read(upToCount: 1 << 18)) ?? Data(), as: UTF8.self)
            guard let r = head.range(of: #""cwd":"(?:[^"\\]|\\.)*""#, options: .regularExpression) else { return nil }
            return (try? JSONSerialization.jsonObject(with: Data(head[r].dropFirst(6).utf8), options: .fragmentsAllowed)) as? String
        }
        return nil
    }

    /// A closed session's transcript is deleted once chats.sqlite holds it exact: written back before a resume reads
    /// it. Skipped when the selftest has moved Claude Code's folder aside, so a test never writes a real transcript.
    static func restore(_ session: String) {
        guard claude.path == URL(fileURLWithPath: NSHomeDirectory()).appending(path: ".claude").path else { return }
        let p = Process()
        p.executableURL = URL(fileURLWithPath: "/usr/bin/python3")
        p.arguments = ["-I", NSHomeDirectory() + "/self/my-setup/macos/dream/chats.py", "restore", session]
        p.standardOutput = FileHandle.nullDevice
        p.standardError = FileHandle.nullDevice
        guard (try? p.run()) != nil else { return }
        p.waitUntilExit()
    }

    /// The session's pid while it still runs, from the file Claude Code keeps for each running session.
    static func pid(of session: String) -> pid_t? {
        let files = (try? FileManager.default.contentsOfDirectory(at: claude.appending(path: "sessions"), includingPropertiesForKeys: nil)) ?? []
        for file in files where file.pathExtension == "json" {
            guard let json = (try? Data(contentsOf: file)).flatMap({ try? JSONSerialization.jsonObject(with: $0) as? [String: Any] }),
                  json["sessionId"] as? String == session, let pid = (json["pid"] as? NSNumber)?.int32Value, kill(pid, 0) == 0 else { continue }
            return pid
        }
        return nil
    }

    /// Where a session is open right now: a VCX window (its runtime id), else Claude Code in a terminal (its pid).
    enum Open: Equatable { case vcx(String), pid(pid_t) }

    static func open(_ session: String) -> Open? {
        let raw = session.hasPrefix("claude:") ? String(session.dropFirst(7)) : session
        return vcxWindow([raw, "claude:" + raw]).map(Open.vcx) ?? pid(of: raw).map(Open.pid)
    }

    /// The records VCX frontends keep for Fleet, one per process. Moved aside in the selftest.
    nonisolated(unsafe) static var vcx = URL(fileURLWithPath: NSHomeDirectory()).appending(path: ".local/state/vcx/fleet")
    nonisolated(unsafe) static var vcxFrontends: () -> [pid_t] = {
        NSRunningApplication.runningApplications(withBundleIdentifier: "com.mr.vcx")
            .filter { $0.activationPolicy != .prohibited }.map(\.processIdentifier)
    }

    /// VCX Rust's records, in the same shape in its own state folder (vcx-app `fleet.rs`). Moved aside in the selftest.
    nonisolated(unsafe) static var vcxRust = URL(fileURLWithPath: NSHomeDirectory()).appending(path: ".local/state/vcx-rust/fleet")
    nonisolated(unsafe) static var vcxRustFrontends: () -> [pid_t] = {
        NSRunningApplication.runningApplications(withBundleIdentifier: "com.mr.vcx.rust")
            .filter { $0.activationPolicy != .prohibited }.map(\.processIdentifier)
    }

    private static func vcxWindow(_ threads: Set<String>) -> String? {
        let frontends = vcxFrontends().map { (vcx, $0) } + vcxRustFrontends().map { (vcxRust, $0) }
        for (folder, pid) in frontends {
            guard let data = try? Data(contentsOf: folder.appending(path: "\(pid).json")),
                  let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else { continue }
            for record in root["sessions"] as? [[String: Any]] ?? [] where (record["pid"] as? NSNumber)?.int32Value == pid {
                if let thread = record["threadId"] as? String, threads.contains(thread), let id = record["sessionId"] as? String { return id }
            }
        }
        return nil
    }
}

/// One line the watcher of awaited answers left for Marius: a headless follow-up that finished something (`done`)
/// or stopped on something of his (`needs`), and the session it ended in.
struct InboxItem: Codable, Equatable {
    let id: String
    let at: Double
    let kind: String
    let subject: String
    let line: String
    let dir: String
    /// What `claude` takes to come back to it: `--resume <id>`, or the run's own options when it broke.
    let options: [String]
    /// Only for a run that broke: its task, handed to the session again.
    let prompt: String?
    /// The checks whose answers the run followed up; none on a line another tool wrote.
    var entries: [String]? = nil
    /// The older lines of the same subject fused under this one, set aside with it.
    var older: [String]? = nil

    var session: String? {
        options.firstIndex(of: "--resume").flatMap { options.indices.contains($0 + 1) ? options[$0 + 1] : nil }
    }

    /// A session to resume, a task to start again, or mac-guard's line handed to a new session.
    var opens: Bool { session != nil || prompt != nil || kind == "guard" }
}

/// One thing the hourly checker watches or watched: still waiting (`checks/<id>.json`), arrived (`fired/`), or dropped
/// (`fired/` with a `dropped` stamp: nothing watches it any more).
struct CheckEntry: Equatable {
    enum State: String { case waiting, dropped, arrived }
    enum Channel: String { case whatsapp, gmail, command, outlook, page, github, timer }

    let id: String
    let name: String
    /// The one it is awaited from (Caroline, Mercor); a chat's title when the checker was not told.
    let who: String?
    let watching: String
    let channel: Channel
    let state: State
    /// ms: when it began waiting, arrived or was dropped.
    let at: Double
    /// The session that asked.
    var session: String? = nil
    /// Read on each new mail or Beeper message it pairs to, within the minute; else only at :10 of every hour.
    var live = false
    /// What it is about, as the checker was told (`s14 recon`, `datadog`): the checks show one tile per first word.
    var group: String? = nil

    /// The name split around the one it is awaited from, matched in any case; not in the name, in front of it.
    var parts: (before: String, who: String, after: String)? {
        guard let who, !who.isEmpty else { return nil }
        guard let r = name.range(of: who, options: .caseInsensitive) else { return ("", who, " " + name) }
        return (String(name[..<r.lowerBound]), String(name[r]), String(name[r.upperBound...]))
    }

    /// What a command reads, by a word of its `how`, and the logo that says it: a brand's in the app's `logos`, else an
    /// SF Symbol.
    static let logos = [("mo@", "outlook"), ("teams", "teams"), ("sncf", "sncf"), ("epitech", "epitech"),
                        ("mo-recon", "server.rack"), ("ssh", "server.rack"), ("pc ", "pc"), ("clock", "clock")]

    var logo: String {
        switch channel {
        case .whatsapp: return "whatsapp"
        case .gmail: return "gmail"
        case .command: return Self.logos.first { watching.lowercased().contains($0.0) }?.1 ?? "terminal"
        case .outlook: return "outlook"
        case .page: return "globe"
        case .github: return "github"
        case .timer: return "clock"
        }
    }

    var detail: String {
        switch state {
        case .waiting: return "waiting since \(Store.when(at))"
        case .arrived: return "arrived \(Store.when(at))"
        case .dropped: return "dropped \(Store.when(at)) — nothing watches it"
        }
    }

    /// Waiting first, then dropped, then arrived, each newest first: a dropped watch must not hide behind old arrivals.
    static func load(state: URL = Store.state) -> (entries: [CheckEntry], last: String) {
        func read(_ folder: URL) -> [[String: Any]] {
            let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
            return files.filter { $0.pathExtension == "json" }
                .compactMap { (try? Data(contentsOf: $0)).flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] } }
        }
        func entry(_ json: [String: Any]) -> CheckEntry? {
            guard let id = json["id"] as? String else { return nil }
            let what = json["what"] as? String ?? ""
            let name = json["name"] as? String ?? String(what.prefix(40))
            let outlook = (json["outlook"] as? [String: Any])?["box"] as? String
            let page = ((json["page"] as? [String: Any])?["url"] as? String).flatMap { URL(string: $0)?.host() }
            let mail = json["thread"] != nil || json["query"] != nil
            let pr = (json["github"] as? [String: Any]).map { "\(($0["repo"] as? String ?? "").split(separator: "/").last ?? "")#\(($0["number"] as? NSNumber)?.intValue ?? 0)" }
            let channel: Channel = json["chat"] != nil ? .whatsapp : json["cmd"] != nil ? .command
                : outlook != nil ? .outlook : page != nil ? .page : pr != nil ? .github : mail ? .gmail : .timer
            let watching: String
            switch channel {
            case .whatsapp: watching = "WhatsApp “\(json["chat"] as? String ?? "")”" + ((json["also"] as? String).map { ", “\($0)”" } ?? "")
            case .command: watching = json["how"] as? String ?? "command"
            case .outlook: watching = "Outlook \(outlook ?? "")"
            case .page: watching = page ?? "a page"
            case .github: watching = "GitHub \(pr ?? "")"
            case .gmail: watching = "Gmail"
            case .timer: watching = "timeout"
            }
            func stamp(_ value: Any?) -> Double? { (value as? NSNumber)?.doubleValue }
            let fired = (json["fired"] as? [String: Any]).flatMap { stamp($0["at"]) }
            let (state, at): (State, Double?) = stamp(json["dropped"]).map { (.dropped, $0) }
                ?? fired.map { (.arrived, $0) } ?? (.waiting, stamp(json["since"]))
            return CheckEntry(id: id, name: name, who: json["who"] as? String ?? json["chat"] as? String, watching: watching,
                              channel: channel, state: state, at: at ?? 0, session: json["session"] as? String,
                              live: channel == .whatsapp || channel == .gmail || json["beeper"] != nil,
                              group: json["group"] as? String)
        }
        let all = (read(state.appending(path: "checks")) + read(state.appending(path: "fired"))).compactMap(entry)
        let order: [State] = [.waiting, .dropped, .arrived]
        let entries = all.sorted {
            let (x, y) = (order.firstIndex(of: $0.state)!, order.firstIndex(of: $1.state)!)
            return x != y ? x < y : $0.at > $1.at
        }
        return (entries, lastRun(in: state.appending(path: "check.log")))
    }

    /// The newest summary line of the log, "2026-10-19 23:10:02  8 awaited, 0 arrived, 0 errors, 35 s", as "23h10 · 8 awaited, …".
    static func lastRun(in log: URL) -> String {
        let lines = ((try? String(contentsOf: log, encoding: .utf8)) ?? "").split(separator: "\n")
        guard let line = lines.last(where: { $0.contains(" awaited, ") }), line.count > 21 else { return "no check recorded" }
        let parsed = DateFormatter()
        parsed.dateFormat = "yyyy-MM-dd HH:mm:ss"
        let at = parsed.date(from: String(line.prefix(19))).map { Store.when($0.timeIntervalSince1970 * 1000) } ?? String(line.prefix(19))
        let counts = line.dropFirst(21).split(separator: ",").dropLast().joined(separator: ",")
        return "\(at) · \(counts)"
    }
}

/// Watches of one kind, in one tile of the checks: those whose group starts with the same word, the others together.
struct CheckGroup: Identifiable {
    let id: String
    let title: String
    /// The logo most of its watches read by, then the topic's own when the app has one: else the tile shows the title.
    let logos: [String]
    let entries: [CheckEntry]

    static let other = "other"
    /// First words that name the same thing, and titles a capital letter alone does not give.
    static let aliases = ["jobs": "job"]
    static let titles = ["job": "Jobs", "s14": "S14", "agent": "Agents", other: "Other"]

    static func topic(_ group: String?) -> String {
        guard let word = group?.lowercased().split(whereSeparator: { $0 == " " || $0 == "-" }).first else { return other }
        return aliases[String(word)] ?? String(word)
    }

    /// In the order of their newest watch, Other last.
    static func of(_ entries: [CheckEntry]) -> [CheckGroup] {
        var topics: [String] = []
        var members: [String: [CheckEntry]] = [:]
        for entry in entries {
            let topic = topic(entry.group)
            if members[topic] == nil { topics.append(topic) }
            members[topic, default: []].append(entry)
        }
        topics = topics.filter { $0 != other } + topics.filter { $0 == other }
        return topics.map { topic in
            let entries = members[topic]!
            let counts = Dictionary(entries.map { ($0.logo, 1) }, uniquingKeysWith: +)
            let channel = entries.map(\.logo).first { counts[$0] == counts.values.max() }!
            let own = topic != channel && Bundle.main.url(forResource: topic, withExtension: "png", subdirectory: "logos") != nil
            return CheckGroup(id: topic, title: titles[topic] ?? topic.capitalized, logos: own ? [channel, topic] : [channel], entries: entries)
        }
    }
}
