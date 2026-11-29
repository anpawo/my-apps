import Foundation

/// A process on this Mac that works with the PC: an ssh tunnel to it, or a job (fischer-entry's forever.py) that
/// sends its work there.
public struct MacProcess: Equatable {
    public var pid: Int
    public var elapsed: String
    public var what: String
}

let pcHosts = ["mr-pc", "marius-pc", "jarvis-pc"]
let macJobs = ["forever.py"]
/// An ssh to the PC younger than this is an agent's one-off command, not something running on the PC's behalf.
let sshMinSeconds = 60

/// ps's etime, [[dd-]hh:]mm:ss, in seconds.
public func elapsedSeconds(_ etime: String) -> Int {
    let dayParts = etime.split(separator: "-")
    let days = dayParts.count == 2 ? Int(dayParts[0]) ?? 0 : 0
    let clock = dayParts.last!.split(separator: ":").compactMap { Int($0) }
    return days * 86400 + clock.reduce(0) { $0 * 60 + $1 }
}

/// Reads `ps -axo pid=,etime=,comm=,args=`; `own` marks this app's own ssh, left out.
public func macProcesses(ps: String, own: String) -> [MacProcess] {
    var out: [MacProcess] = []
    for line in ps.split(separator: "\n") {
        let cols = line.split(separator: " ", maxSplits: 3, omittingEmptySubsequences: true).map(String.init)
        guard cols.count == 4, let pid = Int(cols[0]) else { continue }
        let comm = (cols[2] as NSString).lastPathComponent, args = cols[3]
        if args.contains(own) { continue }
        let words = args.split(separator: " ").map(String.init)
        if comm == "ssh", let host = words.first(where: { pcHosts.contains($0) }) {
            let forwards = zip(words, words.dropFirst()).filter { ["-L", "-R"].contains($0.0) }.map { "\($0.0) \($0.1)" }
            if forwards.isEmpty && elapsedSeconds(cols[1]) < sshMinSeconds { continue }
            let what = forwards.isEmpty ? "ssh \(host)" : "ssh tunnel \(forwards.joined(separator: ", "))"
            out.append(MacProcess(pid: pid, elapsed: cols[1], what: what))
        } else if comm.hasPrefix("python") || comm.hasPrefix("Python"),
                  let script = words.first(where: { w in macJobs.contains { w.hasSuffix($0) } }) {
            out.append(MacProcess(pid: pid, elapsed: cols[1], what: script))
        }
    }
    return out
}
