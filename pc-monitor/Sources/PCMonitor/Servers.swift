import PCCore
import SwiftUI

struct Servers: View {
    var s: Snapshot
    var list: [Consumer]
    var body: some View {
        Card(title: "Servers") {
            ForEach(s.services, id: \.unit) { svc in
                if svc.unit == "idle-rotation", let r = s.rotation {
                    rotationRow(svc, r)
                } else if svc.unit == "ollama" {
                    ollamaRow(svc)
                } else {
                    serviceRow(svc, list.first { $0.id == svc.unit })
                }
            }
        }
    }

    func state(_ svc: Service) -> (String, Color) {
        svc.active == "active" ? ("Up", green) : svc.active == "activating" ? ("Starting", orange) : (svc.active.capitalized, red)
    }

    func serviceRow(_ svc: Service, _ c: Consumer?) -> some View {
        var pill = state(svc)
        let stopper = s.jobs.first { $0.stops.contains(svc.unit) && $0.phase != nil }
        if svc.active != "active", let stopper { pill = ("Stopped by \(stopper.unit)", grey) }
        if c?.state == .sleeping { pill = ("Asleep", blue) } else if c?.state == .loaded { pill = ("Loaded", green) }
        var lines: [String] = []
        if !svc.models.isEmpty {
            let size = svc.models.reduce(Int64(0)) { $0 + ($1.size ?? 0) }
            lines.append("\(svc.models.map(\.name).joined(separator: " + ")) · \(gb(size)) to load")
        }
        let users = s.clients.filter { svc.ports.contains($0.port) }.map(\.peer)
        if !users.isEmpty { lines.append("in use by \(users.joined(separator: ", "))") }
        if svc.restarts > 0 { lines.append("restarted \(svc.restarts) times since boot") }
        let port = svc.ports.map { ":\($0)" }.joined(separator: " ")
        return Row(pill: pill, name: [svc.alias ?? svc.unit, port].filter { !$0.isEmpty }.joined(separator: " "),
                   detail: "\(svc.unit) · \(since(svc.since, now: s.now)) · \(gb(svc.rss + svc.gpu))", lines: lines)
    }

    func ollamaRow(_ svc: Service) -> some View {
        let loaded = s.ollama ?? []
        let text = s.ollama == nil ? "API not answering" : loaded.isEmpty ? "no model loaded"
            : loaded.map { "\($0.name) \(gb($0.size)) (\(gb($0.vram)) on GPU)" }.joined(separator: ", ")
        return Row(pill: state(svc), name: "ollama :11434", detail: since(svc.since, now: s.now), lines: [text])
    }

    func rotationRow(_ svc: Service, _ r: Rotation) -> some View {
        let busy = r.last?.contains("busy:") == true || r.last?.contains("yielded") == true
        let pill: (String, Color) = r.hold ? ("Held", orange) : busy ? ("Yields", grey) : state(svc)
        var lines = ["task \(r.task ?? "?") of \(r.tasks), \(duration(Double(r.used))) of its hour used"]
        if let last = r.last { lines.append(last) }
        return Row(pill: pill, name: "Idle rotation", detail: since(svc.since, now: s.now), lines: lines)
    }
}

struct Downloads: View {
    var s: Snapshot
    var rates: Rates
    var body: some View {
        if !s.downloads.isEmpty {
            Card(title: "Downloads") {
                ForEach(s.downloads, id: \.name) { d in
                    VStack(alignment: .leading, spacing: 3) {
                        Text(downloadText(d.name, s: s, rates: rates)).font(.system(size: 11.5)).lineLimit(1)
                            .truncationMode(.middle)
                        Bar(share: Double(d.done) / Double(max(1, d.total ?? d.done)), color: blue)
                    }
                }
            }
        }
    }
}

struct History: View {
    var s: Snapshot
    var body: some View {
        let done = s.history.sorted { $0.end > $1.end }
        if !done.isEmpty {
            Card(title: "Ended in the last 24 h") {
                ForEach(Array(done.enumerated()), id: \.offset) { _, p in
                    Row(pill: p.result == "ok" ? ("Done", green) : (p.result, red), name: p.unit,
                        detail: "\(clock(p.start, now: s.now)) to \(clock(p.end, now: s.now)) · \(duration(p.end - p.start))",
                        lines: p.log.flatMap(\.lines.last).map { ["log: \($0)"] } ?? [], mono: p.description)
                }
            }
        }
    }
}

struct MacSide: View {
    var mac: [MacProcess]
    var body: some View {
        Card(title: "This Mac") {
            if mac.isEmpty {
                Text("Nothing on this Mac works with the PC now (no tunnel, no forever.py)")
                    .font(.system(size: 11.5)).foregroundStyle(.secondary)
            }
            ForEach(mac, id: \.pid) { m in Row(name: m.what, detail: "pid \(m.pid) · for \(m.elapsed)") }
        }
    }
}
