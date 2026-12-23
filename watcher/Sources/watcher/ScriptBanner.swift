import AppKit

/// `Watcher --banner <title> <body> [<job> | --open <file or URL>]`: a banner posted for another program, by the resident
/// Watcher. One posted with `osascript` belongs to Script Editor, and a click opened that app's file picker (22/12/2026).
struct ScriptBanner: Equatable {
    static let name = Notification.Name("app.watcher.banner")

    let title: String
    let body: String
    /// What a click does: `open` a file or a page, or bring up the conversation that started a `job`, empty for none.
    let target: [String: String]

    init?(arguments: [String]) {
        guard let i = arguments.firstIndex(of: "--banner"), i + 2 < arguments.count else { return nil }
        title = arguments[i + 1]
        body = arguments[i + 2]
        let rest = arguments[(i + 3)...]
        if rest.first == "--open", let opening = rest.dropFirst().first { target = ["open": opening] } else { target = ["job": rest.first ?? ""] }
    }

    init?(_ info: [AnyHashable: Any]?) {
        guard let info = info as? [String: String], let title = info["title"], let body = info["body"] else { return nil }
        self.title = title
        self.body = body
        target = info.filter { $0.key == "open" || $0.key == "job" }
    }

    var info: [String: String] { target.merging(["title": title, "body": body]) { $1 } }

    /// False when no resident Watcher is there to show it: the caller keeps the banner for later.
    func post() -> Bool {
        let watchers = NSRunningApplication.runningApplications(withBundleIdentifier: Bundle.main.bundleIdentifier ?? "")
        guard watchers.contains(where: { $0.processIdentifier != getpid() }) else { return false }
        DistributedNotificationCenter.default().postNotificationName(Self.name, object: nil, userInfo: info, deliverImmediately: true)
        return true
    }

    /// A file no app claims (`daily-backup.err`) opens as the text it is, not on macOS's "no application" dialog.
    @MainActor static func open(_ text: String) {
        guard let target = text.hasPrefix("/") ? URL(fileURLWithPath: text) : URL(string: text) else { return }
        let workspace = NSWorkspace.shared
        if target.isFileURL, workspace.urlForApplication(toOpen: target) == nil, let reader = workspace.urlForApplication(toOpen: .plainText) {
            workspace.open([target], withApplicationAt: reader, configuration: NSWorkspace.OpenConfiguration())
        } else {
            workspace.open(target)
        }
    }
}

/// The conversation that started a job on another machine. Nothing records it there, so it is the one whose transcript
/// names the job first: later ones only read about it.
struct JobThread: Equatable, Sendable {
    /// `claude:<id>`, or a Codex id alone.
    let id: String
    let cwd: String

    static let folders = [".claude/projects", ".codex/sessions"].map { NSHomeDirectory() + "/" + $0 }

    /// Off the main thread: it waits on `rg`.
    static func find(_ job: String, in folders: [String] = folders) -> JobThread? {
        let rg = Process(), out = Pipe()
        // BSD grep took 7 s on the same files, rg 0.1 s (22/12/2026).
        rg.executableURL = URL(fileURLWithPath: "/opt/homebrew/bin/rg")
        rg.arguments = ["--no-config", "-uu", "-a", "-F", "-m1", "-H", "-N", "--no-heading", "--color=never",
                        "-g", "*.jsonl", "-e", job, "--"] + folders
        rg.standardOutput = out
        rg.standardError = FileHandle.nullDevice
        guard (try? rg.run()) != nil else { return nil }
        let hits = out.fileHandleForReading.readDataToEndOfFile()
        rg.waitUntilExit()
        return hits.split(separator: UInt8(ascii: "\n")).compactMap(mention).min { $0.at < $1.at }?.thread
    }

    /// One `file:line` of rg's.
    private static func mention(_ hit: Data) -> (at: String, thread: JobThread)? {
        guard let colon = hit.range(of: Data(".jsonl:".utf8)),
              let line = object(hit[colon.upperBound...]), let at = line["timestamp"] as? String else { return nil }
        if let id = line["sessionId"] as? String, let cwd = line["cwd"] as? String {
            return (at, JobThread(id: "claude:" + id, cwd: cwd))
        }
        let path = String(decoding: hit[..<colon.upperBound].dropLast(), as: UTF8.self)
        guard let meta = firstLine(path)?["payload"] as? [String: Any],
              let id = meta["id"] as? String, let cwd = meta["cwd"] as? String else { return nil }
        return (at, JobThread(id: id, cwd: cwd))
    }

    private static func firstLine(_ path: String) -> [String: Any]? {
        guard let file = try? FileHandle(forReadingFrom: URL(fileURLWithPath: path)) else { return nil }
        defer { try? file.close() }
        let head = (try? file.read(upToCount: 1 << 20)) ?? Data()
        return head.split(separator: UInt8(ascii: "\n"), maxSplits: 1).first.flatMap(object)
    }

    private static func object(_ data: Data) -> [String: Any]? {
        (try? JSONSerialization.jsonObject(with: Data(data))) as? [String: Any]
    }
}
