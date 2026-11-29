import PCCore
import SwiftUI

let green = Color(red: 0.20, green: 0.66, blue: 0.33)
let orange = Color(red: 0.93, green: 0.55, blue: 0.10)
let red = Color(red: 0.86, green: 0.24, blue: 0.22)
let blue = Color(red: 0.22, green: 0.48, blue: 0.90)
let grey = Color.secondary
/// A share of a resource past which its bar turns orange, then red.
let warnShare = 0.8, alarmShare = 0.92

func clock(_ epoch: Double?, now: Double) -> String {
    guard let epoch else { return "?" }
    let d = Date(timeIntervalSince1970: epoch)
    let f = DateFormatter()
    f.dateFormat = Calendar.current.isDate(d, inSameDayAs: Date(timeIntervalSince1970: now)) ? "HH:mm" : "dd/MM HH:mm"
    return f.string(from: d)
}

func since(_ epoch: Double?, now: Double) -> String {
    guard let epoch else { return "" }
    return "since \(clock(epoch, now: now)) (\(duration(now - epoch)))"
}

struct Pill: View {
    var text: String
    var color: Color
    var body: some View {
        Text(text).font(.system(size: 10, weight: .semibold)).foregroundStyle(color)
            .padding(.horizontal, 6).padding(.vertical, 1.5)
            .background(color.opacity(0.14), in: Capsule())
    }
}

struct Bar: View {
    var share: Double
    var color: Color? = nil
    var body: some View {
        GeometryReader { g in
            ZStack(alignment: .leading) {
                Capsule().fill(Color.primary.opacity(0.08))
                Capsule().fill(color ?? (share >= alarmShare ? red : share >= warnShare ? orange : blue))
                    .frame(width: max(0, min(1, share)) * g.size.width)
            }
        }
        .frame(height: 5)
        .animation(.easeOut(duration: 0.3), value: share)
    }
}

struct Card<Content: View>: View {
    var title: String
    var trailing: String? = nil
    @ViewBuilder var content: Content
    var body: some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack {
                Text(title.uppercased()).font(.system(size: 10.5, weight: .bold)).foregroundStyle(.secondary)
                Spacer()
                if let trailing { Text(trailing).font(.system(size: 10.5)).foregroundStyle(.secondary) }
            }
            content
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.primary.opacity(0.035), in: RoundedRectangle(cornerRadius: 9))
    }
}

struct Gauge: View {
    var label: String
    var value: String
    var share: Double
    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).font(.system(size: 10.5)).foregroundStyle(.secondary)
            Text(value).font(.system(size: 12, weight: .semibold)).monospacedDigit().lineLimit(1)
            Bar(share: share)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// One line of a list: a pill, a name, a right-hand detail, then up to two lines under it.
struct Row: View {
    var pill: (String, Color)?
    var name: String
    var detail: String = ""
    var lines: [String] = []
    var mono: String? = nil
    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(spacing: 6) {
                if let pill { Pill(text: pill.0, color: pill.1) }
                Text(name).font(.system(size: 12, weight: .semibold)).lineLimit(1)
                Spacer(minLength: 8)
                Text(detail).font(.system(size: 11)).foregroundStyle(.secondary).monospacedDigit().lineLimit(1)
            }
            ForEach(lines, id: \.self) { Text($0).font(.system(size: 11)).foregroundStyle(.secondary).lineLimit(1) }
            if let mono, !mono.isEmpty {
                Text(mono).font(.system(size: 10.5, design: .monospaced)).foregroundStyle(.secondary)
                    .lineLimit(1).truncationMode(.middle)
            }
        }
    }
}
