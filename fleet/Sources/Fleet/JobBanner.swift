import AppKit

/// `Fleet --banner <title> <body> [<job> | --open <file or URL>]`: a banner posted for another program, by the resident Fleet. One posted
/// with `osascript` belongs to Script Editor, and a click opened that app's file picker (22-12-2026).
enum JobBanner {
    static let name = Notification.Name("com.mr.fleet.banner")

    /// False when no resident Fleet is there to show it: the caller keeps the banner for later.
    static func post(title: String, body: String, job: String?, opening: String?) -> Bool {
        let fleets = NSRunningApplication.runningApplications(withBundleIdentifier: "com.mr.fleet")
        guard fleets.contains(where: { $0.processIdentifier != getpid() }) else { return false }
        var info = ["title": title, "body": body]
        info["job"] = job
        info["open"] = opening
        DistributedNotificationCenter.default().postNotificationName(name, object: nil, userInfo: info, deliverImmediately: true)
        return true
    }
}

/// The conversation that started a job on another machine. Nothing records it there, so it is the one whose
/// transcript names the job first: later ones only read about it.
struct JobThread: Equatable, Sendable {
    /// As VCX names a conversation: `claude:<id>`, or a Codex id alone.
    let id: String
    let cwd: String

    static let folders = [".claude/projects", ".codex/sessions"].map { NSHomeDirectory() + "/" + $0 }

    static func find(_ job: String, in folders: [String] = folders) async -> JobThread? {
        await Task.detached { search(job, in: folders) }.value
    }

    private static func search(_ job: String, in folders: [String]) -> JobThread? {
        let rg = Process(), out = Pipe()
        // BSD grep took 7 s on the same files, rg 0.1 s (22-12-2026).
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
