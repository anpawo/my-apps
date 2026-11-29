import PCCore
import SwiftUI

struct Header: View {
    @ObservedObject var store: Store
    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Circle().fill(store.unreachable == nil ? (store.snapshot == nil ? grey : green) : red)
                .frame(width: 9, height: 9)
            Text(store.snapshot?.host ?? pcHost).font(.system(size: 16, weight: .bold))
            if let s = store.snapshot, store.unreachable == nil {
                Text("up \(duration(s.now - s.boot)) · load \(String(format: "%.2f", s.load.first ?? 0)) on \(s.cpus) CPUs")
                    .font(.system(size: 12)).foregroundStyle(.secondary)
            } else if store.unreachable != nil {
                Text("not answering").font(.system(size: 12)).foregroundStyle(red)
            }
            Spacer()
            if let u = store.updated {
                Text("read \(u.formatted(date: .omitted, time: .standard))").font(.system(size: 11))
                    .foregroundStyle(.secondary).monospacedDigit()
            }
            Button { Task { await store.refresh() } } label: { Image(systemName: "arrow.clockwise") }
                .buttonStyle(.borderless).disabled(store.loading).keyboardShortcut("r")
        }
    }
}

struct Resources: View {
    var s: Snapshot
    var body: some View {
        let m = s.memory
        let used = m.total - m.available
        HStack(alignment: .top, spacing: 14) {
            Gauge(label: "RAM", value: "\(gb(used)) of \(gb(m.total))", share: Double(used) / Double(max(1, m.total)))
            Gauge(label: "Swap", value: "\(gb(m.swapUsed)) of \(gb(m.swapTotal))",
                  share: Double(m.swapUsed) / Double(max(1, m.swapTotal)))
            if let g = s.gpu {
                Gauge(label: "VRAM", value: "\(gb(g.used)) of \(gb(g.total))", share: Double(g.used) / Double(max(1, g.total)))
                Gauge(label: "GPU", value: "\(g.util) %", share: Double(g.util) / 100)
            }
            ForEach(s.disks, id: \.mount) { d in
                Gauge(label: "Disk \(d.mount)", value: "\(gb(d.free)) free",
                      share: Double(d.total - d.free) / Double(max(1, d.total)))
            }
        }
    }
}

struct Monitor: View {
    @ObservedObject var store: Store
    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Header(store: store)
            if let u = store.unreachable { Unreachable(reason: u.reason, pc: u.pc) }
            if let s = store.snapshot {
                let list = consumers(s)
                Card(title: "Memory and disks") { Resources(s: s) }
                Jobs(s: s, list: list, rates: store.rates)
                Fit(s: s, list: list)
                Servers(s: s, list: list)
                Downloads(s: s, rates: store.rates)
                History(s: s)
            } else if store.unreachable == nil {
                Text("Reading the PC…").font(.system(size: 12)).foregroundStyle(.secondary)
            }
            MacSide(mac: store.mac)
        }
        .padding(12)
    }
}

struct Unreachable: View {
    var reason: String
    var pc: [String]
    var body: some View {
        Card(title: "The PC does not answer") {
            Text(reason).font(.system(size: 11, design: .monospaced)).foregroundStyle(red).lineLimit(3)
            ForEach(pc, id: \.self) { Text($0).font(.system(size: 11)).foregroundStyle(.secondary) }
        }
    }
}
