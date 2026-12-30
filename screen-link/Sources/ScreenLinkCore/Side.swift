import CoreGraphics

/// The side of the Mac's screen the other one sits on, so the edge the pointer crosses.
public enum Side: String, CaseIterable {
    case above, left, right, below

    /// Global display coordinates: the Mac's screen starts at (0, 0) and y grows downwards.
    public func origin(of screen: CGSize, around mac: CGRect) -> CGPoint {
        let centredX = (mac.midX - screen.width / 2).rounded()
        switch self {
        case .above: return CGPoint(x: centredX, y: mac.minY - screen.height)
        case .below: return CGPoint(x: centredX, y: mac.maxY)
        case .left: return CGPoint(x: mac.minX - screen.width, y: mac.minY)
        case .right: return CGPoint(x: mac.maxX, y: mac.minY)
        }
    }

    /// The side `screen` is on now, wherever he dragged it in System Settings.
    public init?(of screen: CGRect, around mac: CGRect) {
        if screen.maxY <= mac.minY { self = .above }
        else if screen.minY >= mac.maxY { self = .below }
        else if screen.maxX <= mac.minX { self = .left }
        else if screen.minX >= mac.maxX { self = .right }
        else { return nil }
    }
}
