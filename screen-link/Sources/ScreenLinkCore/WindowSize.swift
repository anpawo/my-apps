import CoreGraphics

/// The size a maximized window takes on the other screen, which is too large to read all at once.
public enum WindowSize: String, CaseIterable {
    case sameAsMac, slightlyLarger, quarter, wholeScreen

    private static let fillingShare = 0.95  // apps that keep their proportions stop a little short of the edges
    private static let centringSlack: CGFloat = 2
    private static let appShare = 0.1  // of the screen's area: anything smaller is a dialog or a palette

    var scale: CGFloat? {
        switch self {
        case .sameAsMac: 1
        case .slightlyLarger: 1.1
        case .quarter, .wholeScreen: nil
        }
    }

    /// Where a window that fills `screen` goes instead; nil for a window to leave alone.
    /// A quarter also takes in centred windows, and goes where `others` cover the least, or in the middle without any.
    public func frame(for window: CGRect, filling screen: CGRect, mac: CGSize, others: [CGRect] = []) -> CGRect? {
        let fills = screen.intersects(window)
            && window.width >= screen.width * Self.fillingShare && window.height >= screen.height * Self.fillingShare
        switch self {
        case .wholeScreen: return nil
        case .sameAsMac, .slightlyLarger: return fills ? centred(in: screen, mac: mac) : nil
        case .quarter:
            let middle = Self.centred(Self.quarterSize(of: screen), in: screen)
            let centredFrames = Self.allCases.compactMap { $0.centred(in: screen, mac: mac) } + [middle]
            guard fills || centredFrames.contains(where: { Self.matches($0, window) }) else { return nil }
            guard others.isEmpty else { return Self.freestQuarter(of: screen, others: others) }
            return Self.matches(middle, window) ? nil : middle
        }
    }

    /// Whether a window is an app's on `screen`, not a dialog nor a window mostly on another screen.
    public static func isApp(_ window: CGRect, on screen: CGRect) -> Bool {
        screen.contains(CGPoint(x: window.midX, y: window.midY))
            && window.width * window.height >= screen.width * screen.height * appShare
    }

    public static func centred(_ size: CGSize, in screen: CGRect) -> CGRect {
        CGRect(
            x: (screen.midX - size.width / 2).rounded(), y: (screen.midY - size.height / 2).rounded(),
            width: size.width, height: size.height)
    }

    private func centred(in screen: CGRect, mac: CGSize) -> CGRect? {
        guard let scale else { return nil }
        let size = CGSize(
            width: min(mac.width * scale, screen.width).rounded(), height: min(mac.height * scale, screen.height).rounded())
        return Self.centred(size, in: screen)
    }

    private static func matches(_ one: CGRect, _ other: CGRect) -> Bool {
        abs(one.minX - other.minX) <= centringSlack && abs(one.minY - other.minY) <= centringSlack
            && abs(one.width - other.width) <= centringSlack && abs(one.height - other.height) <= centringSlack
    }

    private static func quarterSize(of screen: CGRect) -> CGSize {
        CGSize(width: (screen.width / 2).rounded(.down), height: (screen.height / 2).rounded(.down))
    }

    private static func freestQuarter(of screen: CGRect, others: [CGRect]) -> CGRect? {
        let size = quarterSize(of: screen), width = size.width, height = size.height
        let quarters = [screen.minY, screen.minY + height].flatMap { y in
            [screen.minX, screen.minX + width].map { CGRect(x: $0, y: y, width: width, height: height) }
        }
        func covered(_ quarter: CGRect) -> CGFloat {
            others.map { $0.intersection(quarter) }.reduce(0) { $0 + $1.width * $1.height }
        }
        return quarters.min { covered($0) < covered($1) }
    }
}
