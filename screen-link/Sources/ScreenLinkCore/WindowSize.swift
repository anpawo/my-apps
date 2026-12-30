import CoreGraphics

/// The size a maximized window takes on the other screen, which is too large to read all at once.
public enum WindowSize: String, CaseIterable {
    case sameAsMac, slightlyLarger, wholeScreen

    private static let fillingShare = 0.95  // apps that keep their proportions stop a little short of the edges

    var scale: CGFloat? {
        switch self {
        case .sameAsMac: 1
        case .slightlyLarger: 1.1
        case .wholeScreen: nil
        }
    }

    /// Where a window that fills `screen` goes instead, centred; nil for a window to leave alone.
    public func frame(for window: CGRect, filling screen: CGRect, mac: CGSize) -> CGRect? {
        guard let scale, screen.intersects(window),
              window.width >= screen.width * Self.fillingShare,
              window.height >= screen.height * Self.fillingShare else { return nil }
        let size = CGSize(
            width: min(mac.width * scale, screen.width).rounded(), height: min(mac.height * scale, screen.height).rounded())
        return CGRect(
            x: (screen.midX - size.width / 2).rounded(), y: (screen.midY - size.height / 2).rounded(),
            width: size.width, height: size.height)
    }
}
