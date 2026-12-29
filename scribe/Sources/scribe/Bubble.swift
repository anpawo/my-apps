import SwiftUI

/// What the bubble shows.
final class BubbleModel: ObservableObject {
    @Published var transcript = Transcript()
    /// Said in place of the words: the model being fetched, or what went wrong.
    @Published var note: String?
    @Published var ending = false
    @Published var failed = false
    @Published var shown = false
}

/// The bubble at the bottom of the screen, in the look of VCX's composer: a red microphone while it listens, then the words
/// as they are said, each new or corrected one swept in from left to right.
struct BubbleView: View {
    static let width: CGFloat = 540
    static let lineHeight: CGFloat = 22
    static let maxLines = 4
    /// Room for the shadow around the box.
    static let margin: CGFloat = 40

    @ObservedObject var model: BubbleModel
    /// Drawn as it is at this moment, for the checks and the README; live when nil.
    var frozen: Date?

    private var isOpen: Bool { !model.transcript.words.isEmpty || model.note != nil }

    var body: some View {
        HStack(alignment: .bottom, spacing: 12) {
            MicrophoneMark(listening: !model.ending && !model.failed, failed: model.failed, frozen: frozen)
            if isOpen {
                Group {
                    if let note = model.note {
                        Text(note).foregroundStyle(.black.opacity(0.6)).lineSpacing(4).frame(minHeight: Self.lineHeight)
                    } else {
                        SweptWords(words: model.transcript.words, frozen: frozen)
                    }
                }
                .font(.system(size: 14))
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.vertical, 3)
            }
        }
        .padding(.vertical, 8)
        .padding(.leading, 8)
        .padding(.trailing, isOpen ? 16 : 8)
        .frame(width: isOpen ? Self.width : nil)
        .background(RoundedRectangle(cornerRadius: 22, style: .continuous).fill(.white)
            .shadow(color: .black.opacity(0.18), radius: 16, y: 6))
        .overlay(RoundedRectangle(cornerRadius: 22, style: .continuous).strokeBorder(.black.opacity(0.1)))
        .opacity(model.shown ? 1 : 0)
        .offset(y: model.shown ? 0 : 8)
        .animation(.easeOut(duration: 0.2), value: model.shown)
        .animation(.easeOut(duration: 0.2), value: isOpen)
        .animation(.easeOut(duration: 0.2), value: model.ending)
        .padding(Self.margin)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
        .environment(\.colorScheme, .light)
    }
}

/// VCX's dictation button: red, a ring swelling out of it while the microphone listens.
private struct MicrophoneMark: View {
    private static let wave = 1.5, gap = 0.5, spread: CGFloat = 8

    let listening: Bool
    let failed: Bool
    let frozen: Date?
    @Environment(\.accessibilityReduceMotion) private var reduced

    var body: some View {
        let red = Color(red: 205 / 255, green: 66 / 255, blue: 70 / 255)
        Image(systemName: failed ? "mic.slash.fill" : "mic.fill")
            .font(.system(size: 13, weight: .medium))
            .foregroundStyle(.white)
            .frame(width: 28, height: 28)
            .background(Circle().fill(red))
            .background {
                if listening && !reduced {
                    TimelineView(.animation(minimumInterval: 1 / 30)) { context in
                        let at = (frozen ?? context.date).timeIntervalSinceReferenceDate.truncatingRemainder(dividingBy: Self.wave + Self.gap)
                        let grown = 1 - pow(1 - min(1, at / Self.wave), 3)
                        Circle().fill(red.opacity(0.45 * (1 - grown))).padding(-Self.spread * grown)
                    }
                }
            }
            .opacity(listening || failed ? 1 : 0.5)
    }
}

private struct SweptWords: View {
    private static let sweep = 0.42

    let words: [Transcript.Word]
    let frozen: Date?
    @Environment(\.accessibilityReduceMotion) private var reduced
    /// The birth of the last word whose sweep is over: nothing is redrawn until another comes.
    @State private var settled: Date?

    var body: some View {
        let last = words.map(\.born).max()
        let still = frozen == nil && settled == last
        TimelineView(.animation(paused: frozen != nil || still)) { context in
            let now = frozen ?? context.date
            WordFlow(lineHeight: BubbleView.lineHeight, maxLines: BubbleView.maxLines) {
                ForEach(words) { word in
                    let progress = still ? 1 : min(1, max(0, now.timeIntervalSince(word.born) / Self.sweep))
                    Text(word.text)
                        .foregroundStyle(.black)
                        .fixedSize()
                        .opacity(progress)
                        .mask { if progress < 1 && !reduced { Self.edge(progress) } else { Rectangle().padding(-4) } }
                }
            }
            .clipped()
        }
        .task(id: last) {
            try? await Task.sleep(for: .seconds(max(0, last?.timeIntervalSinceNow ?? 0) + Self.sweep))
            if !Task.isCancelled { settled = last }
        }
    }

    /// A soft edge crossing the word, as wide as the word.
    private static func edge(_ progress: Double) -> some View {
        LinearGradient(colors: [.black, .clear], startPoint: UnitPoint(x: 2 * progress - 1, y: 0.5), endPoint: UnitPoint(x: 2 * progress, y: 0.5)).padding(-4)
    }
}

/// Words side by side, wrapped; past `maxLines` only the last lines are in view.
struct WordFlow: Layout {
    let lineHeight: CGFloat
    let maxLines: Int
    var space: CGFloat = 4

    /// The place of each word, on a line counted from the first.
    static func lines(widths: [CGFloat], in width: CGFloat, space: CGFloat) -> [(x: CGFloat, line: Int)] {
        var x: CGFloat = 0, line = 0
        return widths.map { word in
            if x > 0, x + word > width { (x, line) = (0, line + 1) }
            defer { x += word + space }
            return (x, line)
        }
    }

    private func places(_ subviews: Subviews, in width: CGFloat) -> [(x: CGFloat, line: Int)] {
        Self.lines(widths: subviews.map { $0.sizeThatFits(.unspecified).width }, in: width, space: space)
    }

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache _: inout ()) -> CGSize {
        let width = proposal.width ?? .infinity
        let count = (places(subviews, in: width).last?.line ?? 0) + 1
        return CGSize(width: width.isFinite ? width : BubbleView.width, height: CGFloat(min(count, maxLines)) * lineHeight)
    }

    func placeSubviews(in bounds: CGRect, proposal _: ProposedViewSize, subviews: Subviews, cache _: inout ()) {
        let places = places(subviews, in: bounds.width)
        let hidden = max(0, (places.last?.line ?? 0) + 1 - maxLines)
        for (word, place) in zip(subviews, places) {
            word.place(at: CGPoint(x: bounds.minX + place.x, y: bounds.minY + (CGFloat(place.line - hidden) + 0.5) * lineHeight), anchor: .leading, proposal: .unspecified)
        }
    }
}

/// The window around it: over every app and desktop, never taking the focus nor a click.
final class BubblePanel: NSPanel {
    private static let bottomGap: CGFloat = 24

    init(_ model: BubbleModel) {
        let height = CGFloat(BubbleView.maxLines) * BubbleView.lineHeight + 22 + 2 * BubbleView.margin
        super.init(contentRect: NSRect(x: 0, y: 0, width: BubbleView.width + 2 * BubbleView.margin, height: height),
                   styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        level = .statusBar
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        ignoresMouseEvents = true
        hidesOnDeactivate = false
        contentView = NSHostingView(rootView: BubbleView(model: model))
    }

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    /// On the screen of the window he types in.
    func show() {
        guard let screen = NSScreen.main?.visibleFrame else { return }
        setFrameOrigin(NSPoint(x: screen.midX - frame.width / 2, y: screen.minY + Self.bottomGap - BubbleView.margin))
        orderFrontRegardless()
    }
}
