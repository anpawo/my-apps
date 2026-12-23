import Foundation
import os

/// The jobs launchd starts on a schedule: one that stays failed leaves a line, one put off for want of network is started
/// again once it is back, and nothing else is started or stopped.
/// Fleet did this until 23/12/2026 and sent a Claude to repair each; its limits on how long a run may go gave false alarms.
enum Jobs {
    /// A job that runs every minute and fails once has usually passed again by then.
    static let patience: TimeInterval = 600
    /// EX_TEMPFAIL, what `online` exits with when it puts a run off for want of network: not a failure.
    static let putOff = 75
    /// A run can be put off by more than this Mac's network (the PC is off), and nothing here says when that ends.
    static let retryEvery: TimeInterval = 3600

    /// What is known of a failing job, kept across launches so that a line set aside does not come back.
    struct Failure: Codable, Equatable {
        let since: Double
        var told = false
    }

    struct Change: Equatable {
        var failures: [String: Failure]
        var tell: [String] = []
        var clear: [String] = []
    }

    /// `exits` holds the last exit of each scheduled job launchd lists. One it does not list (being reinstalled) has
    /// neither passed nor failed, unless its plist is gone too.
    static func judge(_ exits: [String: Int], known: [String: Failure], installed: Set<String>, now: Double) -> Change {
        var change = Change(failures: known.filter { installed.contains($0.key) })
        change.clear = known.filter { !installed.contains($0.key) && $0.value.told }.map(\.key)
        for (label, exit) in exits where exit != putOff {
            if exit == 0 {
                if change.failures.removeValue(forKey: label)?.told == true { change.clear.append(label) }
                continue
            }
            var failure = change.failures[label] ?? Failure(since: now)
            if !failure.told, now - failure.since >= patience {
                failure.told = true
                change.tell.append(label)
            }
            change.failures[label] = failure
        }
        change.tell.sort()
        change.clear.sort()
        return change
    }

    /// The put-off jobs to start now, and since when each has waited with no run going. All of them when the network
    /// comes back, else one that waited an hour with the network up: a daily job would otherwise lose its day.
    static func restarts(_ exits: [String: Int], running: Set<String>, waiting: [String: Double], network: Reach.Look, now: Double)
        -> (start: [String], waiting: [String: Double]) {
        var start: [String] = [], still: [String: Double] = [:]
        for (label, exit) in exits where exit == putOff && !running.contains(label) {
            let since = waiting[label] ?? now
            let due = network.up && (network.back || now - since >= retryEvery)
            if due { start.append(label) }
            still[label] = due ? now : since
        }
        return (start.sorted(), still)
    }

    static func scheduled(_ plist: [String: Any]) -> Bool {
        ["StartInterval", "StartCalendarInterval", "WatchPaths"].contains { plist[$0] != nil }
    }

    /// `launchctl list`: pid, last exit and label, tab separated, under a header.
    static func exits(_ list: String) -> [String: Int] {
        var out: [String: Int] = [:]
        for line in list.split(separator: "\n").dropFirst() {
            let columns = line.split(separator: "\t", omittingEmptySubsequences: false)
            if columns.count >= 3, let exit = Int(columns[1]) { out[String(columns[2])] = exit }
        }
        return out
    }

    /// The labels of `launchctl list` with a run going: a pid in the first column.
    static func running(_ list: String) -> Set<String> {
        Set(list.split(separator: "\n").dropFirst().compactMap { line in
            let columns = line.split(separator: "\t", omittingEmptySubsequences: false)
            return columns.count >= 3 && Int(columns[0]) != nil ? String(columns[2]) : nil
        })
    }

    private static func kick(_ label: String) {
        let task = Process()
        task.executableURL = URL(fileURLWithPath: "/bin/launchctl")
        // No -k: a run that started meanwhile is left alone.
        task.arguments = ["kickstart", "gui/\(getuid())/\(label)"]
        do { try task.run() } catch { return NSLog("%@", "watcher: could not start \(label) again: \(error)") }
        NSLog("%@", "watcher: \(label) was put off, started again")
    }

    static let network = Reach()
    /// In memory only: a restart of Watcher counts the hour anew.
    private static let waiting = OSAllocatedUnfairLock(initialState: [String: Double]())

    private static let agents = URL(fileURLWithPath: NSHomeDirectory()).appending(path: "Library/LaunchAgents")

    /// Off the main thread: it waits on `launchctl`.
    static func check(state: URL = Store.state, now: Date = Date()) {
        let list = Process(), pipe = Pipe()
        list.executableURL = URL(fileURLWithPath: "/bin/launchctl")
        list.arguments = ["list"]
        list.standardOutput = pipe
        guard (try? list.run()) != nil else { return }
        let text = String(decoding: pipe.fileHandleForReading.readDataToEndOfFile(), as: UTF8.self)
        let live = exits(text)
        list.waitUntilExit()
        guard list.terminationStatus == 0,
              let files = try? FileManager.default.contentsOfDirectory(at: agents, includingPropertiesForKeys: nil) else { return }
        let labels = files.filter { $0.pathExtension == "plist" }.compactMap { file -> String? in
            guard let data = try? Data(contentsOf: file),
                  let plist = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any],
                  scheduled(plist) else { return nil }
            return plist["Label"] as? String
        }
        let mine = live.filter { labels.contains($0.key) }
        let look = network.take()
        let start = waiting.withLock { waiting in
            let out = restarts(mine, running: running(text), waiting: waiting, network: look, now: now.timeIntervalSince1970)
            waiting = out.waiting
            return out.start
        }
        start.forEach(kick)
        let book = state.appending(path: "jobs.json")
        let known = (try? Data(contentsOf: book)).flatMap { try? JSONDecoder().decode([String: Failure].self, from: $0) } ?? [:]
        let change = judge(mine, known: known, installed: Set(labels), now: now.timeIntervalSince1970)
        guard change.failures != known || !change.clear.isEmpty else { return }
        do {
            for label in change.tell { try tell(label, exit: live[label] ?? 0, since: change.failures[label]?.since ?? 0, state: state, now: now) }
            for label in change.clear { Store.take(line(label), in: state.appending(path: "inbox")) }
            try JSONEncoder().encode(change.failures).write(to: book, options: .atomic)
        } catch { NSLog("%@", "watcher: could not file the failed jobs — \(error)") }
    }

    static func line(_ label: String) -> String { "job.\(label)" }

    /// The line, and the task ↵ hands a new VCX session.
    static func tell(_ label: String, exit: Int, since: Double, state: URL, now: Date) throws {
        let how = exit < 0 ? "was killed by signal \(-exit)" : "exited \(exit)"
        let tasks = state.appending(path: "jobs"), inbox = state.appending(path: "inbox")
        for folder in [tasks, inbox] { try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true) }
        let task = tasks.appending(path: "\(label).md")
        try Data("""
            The scheduled job `\(label)` on this Mac has been failing since \(Store.when(since * 1000, day: true)): its last run \(how).
            ~/Library/LaunchAgents/\(label).plist names its program and its log, and `launchctl print gui/\(getuid())/\(label)` says whether a run is going now.
            Read the log and find the cause, then tell me what you would change before you change anything.
            """.utf8).write(to: task, options: .atomic)
        let item = InboxItem(id: line(label), at: now.timeIntervalSince1970 * 1000, kind: "needs", subject: label,
                             line: "The scheduled job \(label) keeps failing: its last run \(how).",
                             dir: NSHomeDirectory() + "/self", options: [], prompt: task.path)
        try JSONEncoder().encode(item).write(to: inbox.appending(path: "\(item.id).json"), options: .atomic)
    }
}
