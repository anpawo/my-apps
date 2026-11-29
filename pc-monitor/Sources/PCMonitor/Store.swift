import Foundation
import PCCore

let pcHost = ProcessInfo.processInfo.environment["PC_MONITOR_HOST"] ?? "mr-pc"
let refreshSeconds: TimeInterval = 10
let probeTimeoutSeconds: TimeInterval = 40
/// This app's ssh connections share one master through this socket, and its name keeps them out of the Mac list.
let controlMarker = "pcmonitor"
let pcSkill = NSString(string: "~/.claude/skills/pc/pc.py").expandingTildeInPath

struct Output { var status: Int32; var out: Data; var err: Data }

/// Runs a program to its end, killed after `timeout`.
func run(_ path: String, _ args: [String], input: Data? = nil, timeout: TimeInterval) -> Output {
    let p = Process()
    p.executableURL = URL(fileURLWithPath: path)
    p.arguments = args
    let out = Pipe(), err = Pipe(), inp = Pipe()
    p.standardOutput = out; p.standardError = err; p.standardInput = input == nil ? FileHandle.nullDevice : inp
    do { try p.run() } catch { return Output(status: -1, out: Data(), err: Data("\(error)".utf8)) }
    if let input {
        inp.fileHandleForWriting.write(input)
        try? inp.fileHandleForWriting.close()
    }
    let killer = DispatchWorkItem { if p.isRunning { p.terminate() } }
    DispatchQueue.global().asyncAfter(deadline: .now() + timeout, execute: killer)
    // Read before waiting: a pipe fills at 64 KB and the child would block on it.
    var outData = Data(), errData = Data()
    let group = DispatchGroup()
    group.enter(); DispatchQueue.global().async { outData = out.fileHandleForReading.readDataToEndOfFile(); group.leave() }
    group.enter(); DispatchQueue.global().async { errData = err.fileHandleForReading.readDataToEndOfFile(); group.leave() }
    group.wait()
    p.waitUntilExit()
    killer.cancel()
    return Output(status: p.terminationStatus, out: outData, err: errData)
}

enum Reading {
    case ok(Snapshot)
    case unreachable(reason: String, pc: [String])
}

func probeScript() -> Data? {
    if let url = Bundle.main.url(forResource: "probe", withExtension: "py") { return try? Data(contentsOf: url) }
    // `swift run`: the script beside the package.
    let dev = URL(fileURLWithPath: #filePath).deletingLastPathComponent().appendingPathComponent("../../Resources/probe.py")
    return try? Data(contentsOf: dev)
}

func readPC() -> Reading {
    guard let script = probeScript() else { return .unreachable(reason: "probe.py is missing from the app", pc: []) }
    let ssh = ["-o", "BatchMode=yes", "-o", "ConnectTimeout=8", "-o", "ControlMaster=auto",
               "-o", "ControlPath=/tmp/\(controlMarker)-%C", "-o", "ControlPersist=120", pcHost, "python3", "-"]
    let r = run("/usr/bin/ssh", ssh, input: script, timeout: probeTimeoutSeconds)
    if r.status == 0, let snap = try? Snapshot.decode(r.out) { return .ok(snap) }
    let why = String(decoding: r.err, as: UTF8.self).trimmingCharacters(in: .whitespacesAndNewlines)
    var pc: [String] = []
    if FileManager.default.fileExists(atPath: pcSkill) {
        let p = run("/usr/bin/python3", ["-I", pcSkill], timeout: 20)
        pc = String(decoding: p.out, as: UTF8.self).split(separator: "\n").map(String.init)
    }
    return .unreachable(reason: why.isEmpty ? "ssh \(pcHost) exited \(r.status)" : why, pc: pc)
}

func readMac() -> [MacProcess] {
    let r = run("/bin/ps", ["-axo", "pid=,etime=,comm=,args="], timeout: 10)
    return macProcesses(ps: String(decoding: r.out, as: UTF8.self), own: controlMarker)
}

@MainActor
final class Store: ObservableObject {
    @Published var snapshot: Snapshot?
    @Published var previous: Snapshot?
    @Published var unreachable: (reason: String, pc: [String])?
    @Published var mac: [MacProcess] = []
    @Published var updated: Date?
    @Published var loading = false
    /// Recent readings of each download, oldest first, kept over rateWindowSeconds and a bit more.
    var downloadReadings: [String: [(at: Double, d: Download)]] = [:]
    @Published var rates: [String: (perSecond: Double, left: Double?)] = [:]

    func refresh() async {
        guard !loading else { return }
        loading = true
        let (reading, mac) = await Task.detached { (readPC(), readMac()) }.value
        switch reading {
        case .ok(let s):
            previous = snapshot
            snapshot = s
            unreachable = nil
            measureDownloads(s)
        case .unreachable(let reason, let pc):
            unreachable = (reason, pc)
        }
        self.mac = mac
        updated = Date()
        loading = false
    }

    func measureDownloads(_ s: Snapshot) {
        var next: [String: [(at: Double, d: Download)]] = [:]
        rates = [:]
        for d in s.downloads {
            var seen = (downloadReadings[d.name] ?? []).filter { s.now - $0.at <= rateWindowSeconds * 3 }
            seen.append((s.now, d))
            next[d.name] = seen
            if let oldest = seen.first, s.now - oldest.at >= rateWindowSeconds,
               let r = rate(previous: oldest.d, previousAt: oldest.at, current: d, at: s.now) {
                rates[d.name] = r
            }
        }
        downloadReadings = next
    }
}
