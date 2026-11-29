import PCCore
import SwiftUI

typealias Rates = [String: (perSecond: Double, left: Double?)]

func downloadText(_ name: String, s: Snapshot, rates: Rates) -> String {
    let bare = name.replacingOccurrences(of: ".part", with: "")
    guard let d = s.downloads.first(where: { $0.name == bare }) else { return "downloading \(bare)" }
    let stopped = d.active == false
    var text = "\(stopped ? "stopped" : "downloading") \(bare)"
    if let total = d.total, total > 0 {
        text += ": \(String(format: "%.1f", Double(d.done) / Double(total) * 100)) % of \(gb(total))"
    }
    if stopped { return text + ", no aria2c writes it any more" }
    if let r = rates[bare] {
        text += String(format: " · %.1f MB/s", r.perSecond / 1_000_000)
        if let left = r.left { text += " · \(duration(left)) left" }
    }
    return text
}

func phaseText(_ p: Phase?, s: Snapshot, rates: Rates) -> String? {
    guard let p else { return nil }
    let step = p.since.map { " (this step \(since($0, now: s.now)))" } ?? ""
    switch p.kind {
    case "download": return downloadText(p.what, s: s, rates: rates)
    case "model": return "llama-server on \(p.what)\(step)"
    default: return "runs \(commandName(p.what))\(step)"
    }
}

func memoryText(_ c: Consumer?) -> String {
    guard let c else { return "" }
    return c.need > c.now + 1_073_741_824 ? "\(gb(c.now)) now, \(gb(c.need)) at peak" : gb(c.now)
}

struct Jobs: View {
    var s: Snapshot
    var list: [Consumer]
    var rates: Rates
    var body: some View {
        let byID = Dictionary(list.map { ($0.id, $0) }, uniquingKeysWith: { a, _ in a })
        let busy = working(list)
        let count = s.jobs.count + s.loose.count + s.ssh.count
        Card(title: "Jobs", trailing: count == 0 ? "nothing queued or running" : "\(busy.count) working") {
            if busy.count > 1 {
                Text("\(busy.count) jobs work at the same time (one queue is the rule): \(busy.map(\.id).joined(separator: ", "))")
                    .font(.system(size: 11.5, weight: .medium)).foregroundStyle(orange)
            }
            ForEach(s.jobs, id: \.unit) { job in jobRow(job, byID[job.unit]) }
            ForEach(s.loose, id: \.pid) { l in
                Row(pill: ("Outside the queue", orange), name: looseName(l),
                    detail: "\(since(l.since, now: s.now)) · \(memoryText(byID[looseName(l)]))",
                    lines: [l.phase.kind == "download" ? downloadText(l.phase.what, s: s, rates: rates) : "pid \(l.pid), started over ssh with nohup"],
                    mono: l.log?.lines.last)
            }
            ForEach(s.ssh, id: \.pid) { c in
                Row(pill: ("Over ssh", blue), name: commandName(c.args),
                    detail: "\(since(c.since, now: s.now)) · \(gb(c.rss))", mono: c.args)
            }
        }
    }

    func jobRow(_ job: Job, _ c: Consumer?) -> some View {
        let queued = c?.state == .queued
        var lines: [String] = []
        if queued { lines.append("waits for \(job.waits.joined(separator: ", "))") }
        if let p = phaseText(job.phase, s: s, rates: rates) { lines.append(p) }
        if !job.stops.isEmpty { lines.append("stops \(job.stops.joined(separator: ", ")) while it runs, starts them again after") }
        return Row(pill: queued ? ("Queued", grey) : ("Running", green), name: job.unit,
                   detail: "\(since(job.since, now: s.now)) · \(memoryText(c))", lines: lines,
                   mono: job.log?.lines.last ?? job.script)
    }
}

struct Fit: View {
    var s: Snapshot
    var list: [Consumer]
    var body: some View {
        let cap = capacity(s)
        let left = room(s, list)
        let all = pairs(list, capacity: cap).sorted { rank($0) < rank($1) }
        Card(title: "Can they run at the same time?",
             trailing: "RAM + VRAM = \(gb(cap)), \(gb(systemReserveBytes)) kept for the system") {
            Text(left > 0 ? "Room for one more model of up to \(gb(left)) beside everything awake now at its peak"
                          : "No room for another model: what is awake or running needs \(gb(-left)) more than the PC has at its peak")
                .font(.system(size: 11.5, weight: .medium)).foregroundStyle(left > 0 ? green : orange)
            ForEach(Array(all.enumerated()), id: \.offset) { _, v in
                HStack(spacing: 6) {
                    Image(systemName: icon(v)).foregroundStyle(color(v)).frame(width: 14)
                    Text("\(v.a) + \(v.b)").font(.system(size: 11.5, weight: .semibold)).lineLimit(1)
                    Spacer(minLength: 8)
                    Text(v.reason).font(.system(size: 11)).foregroundStyle(.secondary).lineLimit(1)
                }
            }
        }
    }

    func rank(_ v: PairVerdict) -> Int {
        switch v.kind { case .tooBig: 0; case .portClash: 1; case .fits: 2; case .exclusive: 3; case .sequential: 4 }
    }
    func icon(_ v: PairVerdict) -> String {
        switch v.kind {
        case .fits: "checkmark.circle.fill"; case .tooBig: "xmark.octagon.fill"; case .portClash: "exclamationmark.triangle.fill"
        case .sequential: "arrow.right.circle"; case .exclusive: "pause.circle"
        }
    }
    func color(_ v: PairVerdict) -> Color {
        switch v.kind { case .fits: green; case .tooBig: red; case .portClash: orange; case .sequential, .exclusive: grey }
    }
}
