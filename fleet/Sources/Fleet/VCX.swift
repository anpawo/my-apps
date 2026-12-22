import AppKit
import Darwin
import NaturalLanguage

@MainActor
enum VCX {
    /// One record per app process in VCX's state folder (vcx-app `fleet.rs`).
    static var root: String { NSHomeDirectory() + "/.local/state/vcx-rust" }
    private static let projectEvidence = NativeProjectEvidence()
    private static var snapshots: Set<String> = []

    static func sessions() -> [Session] {
        snapshots = []
        defer { projectEvidence.retain(paths: snapshots) }
        let pids = NSRunningApplication.runningApplications(withBundleIdentifier: "com.mr.vcx.rust")
            .filter { $0.activationPolicy != .prohibited }.map(\.processIdentifier)
        var unique: [String: Session] = [:]
        for session in sessions(folder: root + "/fleet", pids: pids) {
            if let previous = unique[session.id], previous.proc.startedAt > session.proc.startedAt ||
                (previous.proc.startedAt == session.proc.startedAt && previous.proc.pid > session.proc.pid) { continue }
            unique[session.id] = session
        }
        return Array(unique.values)
    }

    static func sessions(folder: String, pids: [pid_t]) -> [Session] {
        pids.flatMap { pid -> [Session] in
            guard let bsd = ProcessScanner.bsdInfo(pid) else { return [] }
            let file = folder + "/\(pid).json"
            return object(file).map { sessions($0, pid: pid, startedAt: bsd.pbi_start_tvsec, path: file) } ?? []
        }
    }

    static func sessions(_ record: [String: Any], pid: pid_t, startedAt: UInt64, path: String) -> [Session] {
        if let records = record["sessions"] as? [[String: Any]] {
            var seen = Set<String>()
            return records.compactMap { value in
                guard let session = session(value, pid: pid, startedAt: startedAt, path: path),
                      session.runtimeSessionID != nil, seen.insert(session.id).inserted else { return nil }
                return session
            }
        }
        return session(record, pid: pid, startedAt: startedAt, path: path).map { [$0] } ?? []
    }

    static func session(_ record: [String: Any], pid: pid_t, startedAt: UInt64, path: String) -> Session? {
        guard record["pid"] as? pid_t == pid,
              record["startedAt"] as? UInt64 == startedAt,
              let cwd = record["cwd"] as? String, cwd.hasPrefix("/") else { return nil }
        let runtimeID = record["sessionId"] as? String
        if let runtimeID, UUID(uuidString: runtimeID) == nil { return nil }
        let preview = (record["preview"] as? [[String: Any]] ?? []).compactMap { line -> PreviewLine? in
            guard let text = line["text"] as? String, !text.isEmpty else { return nil }
            let kind: PreviewLine.Kind
            switch line["kind"] as? String {
            case "user": kind = .user
            case "assistant": kind = .assistant
            case "tool": kind = .tool
            default: return nil
            }
            return PreviewLine(kind: kind, text: text)
        }
        let prompt = record["prompt"] as? String ?? preview.last { $0.kind == .user }?.text
        let state: SessionState
        switch record["state"] as? String {
        case "working": state = .running
        case "waiting": state = .awaitingAnswer
        case "failed": state = .apiError
        case "fresh": state = .fresh
        // Linked: the window's own turn is over while sessions linked to it work, as a main thread free beside its agents.
        case "pending", "linked": state = .delegated
        case "ready": state = prompt == nil ? .fresh : .ready
        default: return nil
        }
        let started = Date(timeIntervalSince1970: TimeInterval(startedAt))
        let activity = (record["updatedAt"] as? Double).map(Date.init(timeIntervalSince1970:)) ?? started
        // VCX names the window itself, as its sidebar and `--sessions` show it: Fleet keeps that name.
        let context = (record["name"] as? String) ?? (record["context"] as? String).map { String($0.split(whereSeparator: \.isWhitespace).prefix(3).joined(separator: " ").prefix(48)) }
        var info = TranscriptInfo(path: path, title: shortTitle(prompt ?? record["title"] as? String ?? "New session"),
                                  lastPrompt: prompt,
                                  lastPromptAt: (record["lastPromptAt"] as? Double).map(Date.init(timeIntervalSince1970:)),
                                  hasPendingTool: false, pendingToolNames: [], pendingToolLabels: [], pendingTaskIDs: [],
                                  cwd: cwd, turnOpen: state == .running, lastActivity: activity, preview: preview)
        info.directory = record["directory"] as? String
        info.projectIdentity = (record["threadId"] as? String).flatMap { $0.isEmpty ? nil : "vcx-thread:" + $0 }
        if let snapshot = record["snapshotPath"] as? String {
            snapshots.insert(URL(fileURLWithPath: snapshot).resolvingSymlinksInPath().path)
            info.projectEvidence = projectEvidence.read(snapshot, root: root + "/worker", refreshing: state != .running) ?? ProjectEvidence()
        }
        if state == .running || info.projectEvidence.prompt.isEmpty {
            if let prompt { info.projectEvidence.userPrompt(prompt) }
        }
        // VCX names its background tasks itself (vcx-app `fleet.rs`): the agents, and when each shell went out.
        for task in record["backgroundTasks"] as? [[String: Any]] ?? [] {
            let since = (task["startedAt"] as? Double).map(Date.init(timeIntervalSince1970:)) ?? activity
            guard task["kind"] as? String == "local_agent" else {
                info.backgroundShellsStartedAt.append(since)
                continue
            }
            // Listed means running: VCX drops a task from its record the moment it ends.
            info.subagents.append(SubagentRun(id: task["id"] as? String ?? "", kind: task["agent"] as? String ?? "agent",
                                              task: task["description"] as? String ?? "", step: task["step"] as? String,
                                              lastActivity: Date(), startedAt: since))
        }
        return Session(proc: ClaudeProcess(pid: pid, ppid: 1, cwd: cwd, tty: "", startedAt: started,
                                          cpuNanos: 0, vcx: true),
                       runtimeSessionID: runtimeID, runtimeWindowID: (record["windowId"] as? NSNumber)?.uint32Value,
                       transcript: info, state: state, cpuPercent: 0, context: context.flatMap { $0.isEmpty ? nil : $0 } ?? (runtimeID == nil ? nil : info.title))
    }

    /// A new VCX window in `cwd`, `prompt` as its first message — Watcher's ↵ (Inbox.swift).
    /// The launching process's Claude variables stay behind: a child session keeps no transcript.
    static func launch(cwd: String, prompt: String) {
        launch(cwd: cwd, ["--", prompt])
    }

    /// A closed conversation, open again in a window of its own.
    static func launch(cwd: String, resume thread: String) {
        launch(cwd: cwd, ["--resume", thread])
    }

    private static func launch(cwd: String, _ arguments: [String]) {
        let task = Process()
        task.executableURL = URL(fileURLWithPath: NSHomeDirectory() + "/.local/bin/vcx")
        task.currentDirectoryURL = URL(fileURLWithPath: cwd, isDirectory: true)
        task.arguments = ["--cwd", cwd, "--focus"] + arguments
        task.environment = ProcessInfo.processInfo.environment.filter {
            !$0.key.hasPrefix("CLAUDE") && !$0.key.hasPrefix("CODEX")
        }
        task.standardOutput = FileHandle.nullDevice
        do { try task.run() } catch { NSLog("Fleet: vcx not started in \(cwd) — \(error)") }
    }

    /// The folder under ~/self whose name the text says, else ~/self: a todo about Fleet opens
    /// in Fleet.
    static func folder(for text: String) -> String {
        let root = NSHomeDirectory() + "/self"
        let words = Set(text.lowercased().split { !$0.isLetter && !$0.isNumber && $0 != "-" }.map(String.init))
        let dirs = (try? FileManager.default.contentsOfDirectory(atPath: root)) ?? []
        if let hit = dirs.first(where: { $0.count >= 3 && words.contains($0.lowercased()) }) { return root + "/" + hit }
        let apps = root + "/my-apps"
        let sub = (try? FileManager.default.contentsOfDirectory(atPath: apps)) ?? []
        if let hit = sub.first(where: { $0.count >= 3 && words.contains($0.lowercased()) }) { return apps + "/" + hit }
        return root
    }

    static func shortTitle(_ text: String) -> String {
        let text = String(text.prefix(2000))
        let tagger = NLTagger(tagSchemes: [.lexicalClass])
        tagger.string = text
        var words: [String] = []
        let ignored: Set<String> = ["context", "conversation", "user", "assistant", "thing"]
        tagger.enumerateTags(in: text.startIndex..<text.endIndex, unit: .word, scheme: .lexicalClass,
                             options: [.omitWhitespace, .omitPunctuation]) { tag, range in
            let word = text[range].lowercased()
            if tag == .noun,
               !ignored.contains(word), !words.contains(word), (words + [word]).joined(separator: " ").count <= 24 {
                words.append(word)
            }
            return words.count < 3
        }
        return words.isEmpty ? "VCX session" : words.joined(separator: " ")
    }

    private static func object(_ path: String) -> [String: Any]? {
        guard let data = FileManager.default.contents(atPath: path) else { return nil }
        return (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
    }

    // A question in a VCX window waited for Fleet's next tick (5 s ± 50 %), though VCX writes it
    // within 0.5 s (asked 2026-11-11): its folder is watched, and a new `waiting` refreshes now.
    // It exists only once VCX has run, so it is armed when it appears.
    private static var watchers: [String: DispatchSourceFileSystemObject] = [:]
    private static var checking: Set<String> = []
    private static var waitingIn: [String: Int] = [:]
    private static var stamps: [String: Date] = [:]
    static var missingFolderRetry: TimeInterval = 10

    static func onNewWaiting(_ action: @escaping @MainActor () -> Void) {
        watchWaiting(root + "/fleet", action)
    }

    static func watchWaiting(_ folder: String, _ action: @escaping @MainActor () -> Void) {
        let fd = open(folder, O_EVTONLY)
        guard fd >= 0 else {
            DispatchQueue.main.asyncAfter(deadline: .now() + missingFolderRetry) {
                MainActor.assumeIsolated { watchWaiting(folder, action) }
            }
            return
        }
        let source = DispatchSource.makeFileSystemObjectSource(fileDescriptor: fd, eventMask: [.write, .delete, .rename], queue: .main)
        source.setEventHandler { [weak source] in
            MainActor.assumeIsolated {
                guard let source else { return }
                if source.data.contains(.delete) || source.data.contains(.rename) {
                    source.cancel()
                    watchers[folder] = nil
                    return watchWaiting(folder, action)
                }
                // Streaming windows rewrite their record four times a second.
                guard !checking.contains(folder) else { return }
                checking.insert(folder)
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) {
                    MainActor.assumeIsolated {
                        checking.remove(folder)
                        if newlyWaiting(in: folder) { action() }
                    }
                }
            }
        }
        source.setCancelHandler { close(fd) }
        source.resume()
        watchers[folder] = source
    }

    /// Whether a record in `dir` holds more `waiting` sessions than at the last call; only files
    /// written since are read.
    static func newlyWaiting(in dir: String) -> Bool {
        let marker = Data(#""state":"waiting""#.utf8)
        var counts: [String: Int] = [:]
        var rose = false
        for name in (try? FileManager.default.contentsOfDirectory(atPath: dir)) ?? [] where name.hasSuffix(".json") {
            let path = dir + "/" + name
            let stamp = (try? FileManager.default.attributesOfItem(atPath: path))?[.modificationDate] as? Date
            var count = waitingIn[path] ?? 0
            if stamp != stamps[path], let data = FileManager.default.contents(atPath: path) {
                stamps[path] = stamp
                count = 0
                var from = data.startIndex
                while let hit = data.range(of: marker, in: from..<data.endIndex) {
                    count += 1
                    from = hit.upperBound
                }
            }
            if count > waitingIn[path] ?? 0 { rose = true }
            counts[path] = count
        }
        // Each watched folder keeps its own counts: records of two folders are read apart.
        let inDir = { (key: String) in key.hasPrefix(dir + "/") }
        waitingIn = waitingIn.filter { !inDir($0.key) }.merging(counts) { $1 }
        stamps = stamps.filter { !inDir($0.key) || counts[$0.key] != nil }
        return rose
    }
}
