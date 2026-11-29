import Foundation

/// Memory the OS, the desktop-less NixOS services and the page cache's floor keep for themselves.
public let systemReserveBytes: Int64 = 2 * 1_073_741_824

/// Something on the PC that holds or will hold memory: a model server, a queued or running job, a loose process.
public struct Consumer: Identifiable, Equatable {
    public enum Kind: String { case server, job, loose }
    public enum State: String { case working, queued, sleeping, loaded, idle }

    public var id: String
    public var kind: Kind
    public var state: State
    public var now: Int64           // RAM + VRAM measured on its processes
    public var need: Int64          // what it takes at its peak: its largest model plus drafter, or what it holds now
    public var models: [String]
    public var ports: [Int]
    public var waits: [String]
    public var stops: [String]
    public var usesModel: Bool

    public init(id: String, kind: Kind, state: State, now: Int64, need: Int64, models: [String] = [],
                ports: [Int] = [], waits: [String] = [], stops: [String] = [], usesModel: Bool = false) {
        self.id = id; self.kind = kind; self.state = state; self.now = now; self.need = need; self.models = models
        self.ports = ports; self.waits = waits; self.stops = stops; self.usesModel = usesModel
    }
}

public func isDrafter(_ name: String) -> Bool {
    let n = name.lowercased()
    return n.contains("assistant") || n.contains("draft")
}

/// A job's scripts run their models one after another: its peak is the largest model, plus a drafter if it uses one.
public func peakModelBytes(_ models: [ModelFile]) -> Int64 {
    let main = models.filter { !isDrafter($0.name) }.compactMap(\.size).max() ?? 0
    let drafter = models.filter { isDrafter($0.name) }.compactMap(\.size).max() ?? 0
    return main == 0 ? 0 : main + drafter
}

/// A llama-server with --sleep-idle-seconds drops its weights when idle: below this it is asleep, not loaded.
let loadedFloorBytes: Int64 = 2 * 1_073_741_824

public func consumers(_ s: Snapshot) -> [Consumer] {
    var out: [Consumer] = []
    // A server still starting will hold its model in a moment: it counts like a running one.
    for svc in s.services where ["active", "activating", "reloading"].contains(svc.active) && !svc.models.isEmpty {
        let now = svc.rss + svc.gpu
        let models = svc.models.reduce(Int64(0)) { $0 + ($1.size ?? 0) }
        out.append(Consumer(id: svc.unit, kind: .server, state: now >= loadedFloorBytes ? .loaded : .sleeping,
                            now: now, need: max(now, models), models: svc.models.map(\.name), ports: svc.ports,
                            usesModel: true))
    }
    let active = Set(s.services.filter { $0.active == "active" }.map(\.unit) + s.jobs.map(\.unit))
    for job in s.jobs {
        let queued = job.phase == nil && job.waits.contains { active.contains($0) }
        let now = job.rss + job.gpu
        out.append(Consumer(id: job.unit, kind: .job, state: queued ? .queued : .working, now: now,
                            need: max(now, peakModelBytes(job.models)), models: job.models.map(\.name),
                            ports: job.ports, waits: job.waits, stops: job.stops,
                            usesModel: !job.models.isEmpty))
    }
    for l in s.loose {
        // A loose download writes its model to disk; only a loose llama-server holds one in memory.
        let serving = l.phase.kind == "model"
        let now = l.rss + l.gpu
        out.append(Consumer(id: looseName(l), kind: .loose, state: .working, now: now,
                            need: serving ? max(now, peakModelBytes(l.models)) : now,
                            models: serving ? l.models.map(\.name) : [], ports: l.ports, usesModel: serving))
    }
    return out
}

public func looseName(_ l: Loose) -> String {
    switch l.phase.kind {
    case "download": return "download " + l.phase.what.replacingOccurrences(of: ".part", with: "")
    case "model": return "llama-server " + l.phase.what
    default: return commandName(l.phase.what)
    }
}

/// "…/venv/bin/python3 …/venv/bin/atsa run --symbols …" -> "atsa run"
public func commandName(_ args: String) -> String {
    var words = args.split(separator: " ").map(String.init)
    let interpreters: Set<String> = ["python", "python3", "node", "bash", "sh", "uv", "env"]
    while let first = words.first, interpreters.contains((first as NSString).lastPathComponent) || first.hasPrefix("-") {
        words.removeFirst()
    }
    guard let head = words.first else { return args }
    let name = (head as NSString).lastPathComponent
    if let verb = words.dropFirst().first, !verb.hasPrefix("-"), !verb.contains("/") { return "\(name) \(verb)" }
    return name
}

public struct PairVerdict: Equatable {
    public enum Kind: String { case fits, tooBig, sequential, exclusive, portClash }
    public var kind: Kind
    public var a: String
    public var b: String
    public var together: Int64
    public var reason: String

    public var ok: Bool { kind == .fits || kind == .sequential || kind == .exclusive }
}

/// Can a and b hold their peaks at the same time on this PC? Queue order and stopped units come first: those never
/// overlap. Capacity is RAM plus VRAM: llama.cpp splits a model between the two.
public func verdict(_ a: Consumer, _ b: Consumer, capacity: Int64) -> PairVerdict {
    let together = a.need + b.need
    func v(_ k: PairVerdict.Kind, _ why: String) -> PairVerdict {
        PairVerdict(kind: k, a: a.id, b: b.id, together: together, reason: why)
    }
    if a.waits.contains(b.id) { return v(.sequential, "\(a.id) waits for \(b.id) to end") }
    if b.waits.contains(a.id) { return v(.sequential, "\(b.id) waits for \(a.id) to end") }
    if b.kind == .server && a.stops.contains(b.id) { return v(.exclusive, "\(a.id) stops \(b.id) while it runs") }
    if a.kind == .server && b.stops.contains(a.id) { return v(.exclusive, "\(b.id) stops \(a.id) while it runs") }
    if let port = Set(a.ports).intersection(b.ports).min() {
        return v(.portClash, "both listen on :\(port)")
    }
    let room = capacity - systemReserveBytes
    if together <= room {
        return v(.fits, "\(gb(together)) of \(gb(room)) at their peaks")
    }
    return v(.tooBig, "\(gb(together)) at their peaks, \(gb(room)) available: the PC would swap")
}

/// Every pair worth judging: two consumers that hold a model, or anything beside a model holder.
public func pairs(_ list: [Consumer], capacity: Int64) -> [PairVerdict] {
    var out: [PairVerdict] = []
    for (i, a) in list.enumerated() {
        for b in list[(i + 1)...] where a.usesModel || b.usesModel {
            out.append(verdict(a, b, capacity: capacity))
        }
    }
    return out
}

public func capacity(_ s: Snapshot) -> Int64 { s.memory.total + (s.gpu?.total ?? 0) }

/// Memory left for one more model if everything running or awake now reached its peak. Servers a working job stops
/// are left out: they are down while it holds its model.
public func room(_ s: Snapshot, _ list: [Consumer]) -> Int64 {
    let stopped = Set(list.filter { $0.state == .working }.flatMap(\.stops))
    let held = list.filter { $0.state != .queued && !($0.kind == .server && stopped.contains($0.id)) }
        .reduce(Int64(0)) { $0 + $1.need }
    return capacity(s) - systemReserveBytes - held
}

/// Jobs doing work at the same moment (queued ones aside): his rule is one at a time.
public func working(_ list: [Consumer]) -> [Consumer] {
    list.filter { $0.kind != .server && $0.state == .working }
}

public func gb(_ bytes: Int64) -> String {
    let g = Double(bytes) / 1_073_741_824
    if g < 1 { return String(format: "%.0f MB", Double(bytes) / 1_048_576) }
    return g >= 10 ? String(format: "%.0f GB", g) : String(format: "%.1f GB", g)
}

public func duration(_ seconds: Double) -> String {
    let s = Int(max(0, seconds))
    let d = s / 86400, h = s % 86400 / 3600, m = s % 3600 / 60
    if d > 0 { return "\(d) d \(h) h" }
    if h > 0 { return "\(h) h \(String(format: "%02d", m)) min" }
    if m > 0 { return "\(m) min" }
    return "\(s) s"
}

/// aria2 writes its progress file about once a minute: a speed is read over at least this long.
public let rateWindowSeconds: Double = 90

/// Download speed and time left from an older reading of the same file and the current one.
public func rate(previous: Download?, previousAt: Double?, current: Download, at: Double) -> (perSecond: Double, left: Double?)? {
    guard let p = previous, let t0 = previousAt, at > t0, current.done >= p.done else { return nil }
    let r = Double(current.done - p.done) / (at - t0)
    guard r > 0 else { return (0, nil) }
    let left = current.total.map { Double($0 - current.done) / r }
    return (r, left)
}
