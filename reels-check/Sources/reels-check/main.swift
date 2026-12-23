import Foundation

/// The backlog, drained: every Reel the phone could not check, then every checked Reel nobody has read. Local, and
/// not in the cloud: Instagram serves the video to a residential address and to nothing else.
enum Backlog {
    /// Under the job's hour, so a run still going never meets the next one.
    static let cap: TimeInterval = 55 * 60
    private static let addTodo = NSHomeDirectory() + "/self/my-setup/macos/todo/add.mjs"

    /// The line the log keeps, and whether a check or a read failed.
    static func drain() async -> (line: String, failed: Bool) {
        let deadline = Date().addingTimeInterval(cap)
        var failed = false
        // A read that failed waits for the next run, or the backlog would spin on the same broken answer.
        var unread = Set<String>()
        var reels: [Reel] = []
        do {
            while true {
                reels = try await Firestore.collection("factcheck").map(Reel.init)
                let left = reels.filter { $0.needsCheck || $0.needsDigest && !unread.contains($0.id) }
                guard Date() < deadline, let next = left.filter(\.needsCheck).max(by: older) ?? left.max(by: older) else { break }
                if next.needsCheck {
                    // A failure with tries left is the next run's work, not a run gone wrong.
                    if !(await ReelCheck.run(next)), next.fleetTries + 1 >= Reel.maxTries { failed = true }
                } else if !(await digest(next)) {
                    unread.insert(next.id)
                    failed = true
                }
            }
        } catch {
            NSLog("reels-check: reels fetch failed — \(error.localizedDescription)")
            return ("the Reels could not be read", true)
        }
        let today = reels.filter { $0.digestedAt.map(Calendar.current.isDateInToday) ?? false }.count
        return ("\(reels.filter { !$0.seen }.count) unread, \(today) read today" + (failed ? ", a check or a read failed" : ""), failed)
    }

    private static func older(_ a: Reel, _ b: Reel) -> Bool { a.createdAt < b.createdAt }

    /// The background read of a checked Reel: notes and project files through `ReelDigest`, and the rare todo.
    private static func digest(_ reel: Reel) async -> Bool {
        do {
            let digest = try await Claude.digest(reel, themes: ReelDigest.themes(), projects: ReelDigest.projects())
            ReelDigest.apply(digest, reel)
            var done = (digest.note == nil ? [] : ["note in \(digest.theme)"]) + digest.projects.map(\.0)
            if digest.todo != nil { done.append("todo") }
            var fields: [String: Any] = [
                "digestedAt": Firestore.timestamp(Date()),
                "outcome": ["stringValue": done.isEmpty ? "nothing kept" : done.joined(separator: " · ")],
            ]
            if let note = digest.note, reel.reminder.isEmpty { fields["reminder"] = ["stringValue": note] }
            if digest.todo != nil, !reel.seen {
                fields["seen"] = ["booleanValue": true]
                fields["seenAt"] = Firestore.timestamp(Date())
            }
            try await Firestore.patch("factcheck/\(reel.id)", fields: fields)
            if let todo = digest.todo, Firestore.output(of: "/opt/homebrew/bin/node", [addTodo, todo]) == nil {
                NSLog("reels-check: reel \(reel.id) — the todo could not be added: \(todo)")
                return false
            }
            NSLog("reels-check: reel \(reel.id) read — \(done.joined(separator: ", "))")
            return true
        } catch {
            NSLog("reels-check: could not read reel \(reel.id) — \(error.localizedDescription)")
            return false
        }
    }
}

let stamp = DateFormatter()
stamp.dateFormat = "yyyy-MM-dd HH:mm:ss"
let outcome = await Backlog.drain()
print("\(stamp.string(from: Date())) reels: \(outcome.line)")
exit(outcome.failed ? 1 : 0)
