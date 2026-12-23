import Carbon.HIToolbox
import SwiftUI

/// The panel: every kind of thing Watcher shows and how many wait on the left, the chosen one's lines whole on the
/// right, the keys under them.
struct InboxView: View {
    @ObservedObject var inbox: Inbox
    @Environment(\.renderBackdrop) private var renderBackdrop
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Namespace private var selection

    /// One size whatever the kind, so the arrows change what it holds and not its shape.
    static let size = CGSize(width: 1080, height: 600)
    static let margin: CGFloat = 40
    static let sidebar: CGFloat = 230
    /// The ring is drawn past its row's edge: the scroll view would cut it.
    static let ringRoom: CGFloat = 3

    private static let question = "Set it aside as done? ↵ to confirm, any other key keeps it."

    private var motion: Animation { reduceMotion ? .easeOut(duration: 0.1) : .spring(response: 0.3, dampingFraction: 0.85) }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                topics
                Rectangle().fill(Site.line).frame(width: 1)
                ZStack(alignment: .top) {
                    Group { if inbox.settings { ChecksView(inbox: inbox) } else { lines } }
                        .id(inbox.topic)
                        .transition(.opacity)
                }
                .frame(maxWidth: .infinity, minHeight: 0, maxHeight: .infinity, alignment: .top)
                .clipped()
            }
            footer
        }
        .font(.system(size: 14))
        .foregroundStyle(Site.ink)
        .frame(maxWidth: Self.size.width, maxHeight: Self.size.height)
        .overlay { ChecksView(inbox: inbox, popup: true) }
        .card()
        .padding(Self.margin)
        .animation(motion, value: inbox.topic)
        .animation(motion, value: inbox.current?.id)
        .animation(motion, value: inbox.items.map(\.id))
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background { Veil(inbox: inbox) }
    }

    private var topics: some View {
        VStack(spacing: 8) {
            ForEach(inbox.order, id: \.self) { kind in
                if kind == .watching, !inbox.pinged.isEmpty {
                    Rectangle().fill(Site.ink.opacity(0.25)).frame(height: 1).padding(.vertical, 6)
                }
                topic(kind)
            }
            Spacer(minLength: 0)
        }
        .padding(16)
        .frame(width: Self.sidebar)
        .background(.white.opacity(0.2))
    }

    private func topic(_ topic: Topic) -> some View {
        let count = inbox.count(topic), chosen = inbox.topic == topic
        return HStack(spacing: 8) {
            Text(topic.title).fontWeight(.semibold).lineLimit(1)
            Spacer(minLength: 0)
            Pill("\(count)").monospacedDigit()
        }
        .padding(.leading, 14)
        .padding(.trailing, 10)
        .frame(height: 40)
        .background { if chosen { Color.white.matchedGeometryEffect(id: "topic", in: selection) } }
        .overlay(alignment: .leading) { topic.color.frame(width: 4) }
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .block(in: RoundedRectangle(cornerRadius: 10))
        .opacity(count == 0 && !chosen ? 0.5 : 1)
        .overlay { if chosen { ring.matchedGeometryEffect(id: "topic ring", in: selection) } }
        .contentShape(RoundedRectangle(cornerRadius: 10))
        .onTapGesture { inbox.choose(topic) }
        .pointerStyle(.link)
        .accessibilityAddTraits(chosen ? [.isButton, .isSelected] : .isButton)
    }

    private var ring: some View {
        RoundedRectangle(cornerRadius: 12).strokeBorder(Topic.needs.color, lineWidth: 2).padding(-2)
    }

    private var lines: some View {
        VStack(alignment: .leading, spacing: 12) {
            PaneTitle(title: inbox.topic.title, count: inbox.lines.count)
            if inbox.lines.isEmpty {
                Text("Nothing waiting").foregroundStyle(.secondary)
            } else if renderBackdrop == nil {
                ScrollViewReader { scroll in
                    ScrollView { rows }
                        .padding(-Self.ringRoom)
                        .onChange(of: inbox.current?.id) { _, id in withAnimation(motion) { scroll.scrollTo(id) } }
                }
            } else {
                // ImageRenderer draws no NSScrollView: a render shows the list's top, as the scroll does at first.
                rows.padding(-Self.ringRoom)
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .topLeading)
    }

    private var rows: some View {
        VStack(spacing: 4) { ForEach(inbox.lines, id: \.id) { row($0).padding(Self.ringRoom).id($0.id) } }
    }

    /// A line whole, never cut. The first click chooses it, a click on the chosen one opens it, as ↵ does.
    private func row(_ item: InboxItem) -> some View {
        let chosen = inbox.current?.id == item.id, asking = inbox.asking?.id == item.id
        return VStack(alignment: .leading, spacing: 5) {
            HStack(alignment: .firstTextBaseline, spacing: 12) {
                Text(item.subject).font(.system(size: 15, weight: .semibold))
                Spacer(minLength: 0)
                Text(Self.stamp(item)).font(.system(size: 12)).monospacedDigit().opacity(0.7).fixedSize()
            }
            Text(asking ? Self.question : item.line)
                .lineSpacing(2)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 14)
        .padding(.vertical, 12)
        .block(in: RoundedRectangle(cornerRadius: 10),
               fill: asking ? Color.white.mix(with: Topic.answers.color, by: 0.25) : chosen ? .white : nil)
        .overlay { if chosen { ring } }
        .contentShape(RoundedRectangle(cornerRadius: 10))
        .onTapGesture { if chosen { _ = inbox.key(UInt16(kVK_Return)) } else { inbox.choose(line: item.id) } }
        .pointerStyle(.link)
        .accessibilityAddTraits(chosen ? [.isButton, .isSelected] : .isButton)
    }

    private static func stamp(_ item: InboxItem) -> String {
        Store.when(item.at) + ((item.older?.count).map { " · \($0 + 1)×" } ?? "")
    }

    private var footer: some View {
        HStack(spacing: 14) {
            Pill("Last check \(inbox.lastCheck)")
            Spacer(minLength: 0)
            hint("↑↓", "kind", [kVK_UpArrow, kVK_DownArrow])
            if let item = inbox.current {
                if inbox.lines.count > 1 { hint("←→", "line", [kVK_LeftArrow, kVK_RightArrow]) }
                let asking = inbox.asking != nil
                button("↵", asking ? "yes" : item.kind == "sweeper" ? "review" : item.opens ? "open" : "ok", kVK_Return)
                if !asking { button("⌫", "done", kVK_Delete) }
            }
            button("esc", inbox.asking == nil ? "close" : "keep", kVK_Escape)
        }
        .padding(.horizontal, 16)
        .frame(height: 52)
        .background(.white.opacity(0.25))
        .overlay(alignment: .top) { Rectangle().fill(Site.line).frame(height: 1) }
    }

    /// A key and what it does; it darkens for a moment when pressed on the keyboard.
    private func hint(_ key: String, _ what: String, _ codes: [Int]) -> some View {
        HStack(spacing: 6) {
            Text(key)
                .font(.system(size: 12, weight: .semibold))
                .padding(.horizontal, 8)
                .frame(height: 24)
                .background(Color(white: codes.contains { $0 == inbox.pressed } ? 0.85 : 1), in: RoundedRectangle(cornerRadius: 6))
                .overlay(RoundedRectangle(cornerRadius: 6).strokeBorder(Site.line, lineWidth: 1))
            Text(what)
        }
        .fixedSize()
    }

    private func button(_ key: String, _ what: String, _ code: Int) -> some View {
        hint(key, what, [code])
            .contentShape(Rectangle())
            .onTapGesture { _ = inbox.key(UInt16(code)) }
            .pointerStyle(.link)
            .accessibilityAddTraits(.isButton)
    }
}

/// The name of what the right side shows, and how many it holds.
struct PaneTitle: View {
    let title: String
    let count: Int

    var body: some View {
        HStack(spacing: 8) {
            Text(title).font(.system(size: 24, weight: .semibold))
            Pill("\(count)").monospacedDigit()
        }
    }
}

struct Pill: View {
    let text: String
    var fill: Color?
    var ink: Color?

    init(_ text: String, fill: Color? = nil, ink: Color? = nil) { (self.text, self.fill, self.ink) = (text, fill, ink) }

    var body: some View {
        Text(text)
            .lineLimit(1)
            .fixedSize(horizontal: true, vertical: false)
            .foregroundStyle(ink ?? Site.ink)
            .padding(.horizontal, 10)
            .frame(height: 24)
            .background(fill ?? Site.ink.opacity(0.08), in: Capsule())
    }
}

extension View {
    /// The site's `block`: a border, a whiter glass.
    func block<S: InsettableShape>(in shape: S, fill: Color? = nil) -> some View {
        background(fill ?? .white.opacity(0.6), in: shape).overlay(shape.strokeBorder(Site.line, lineWidth: 1))
    }
}
