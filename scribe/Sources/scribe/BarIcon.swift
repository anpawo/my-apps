import AppKit

/// The menu bar's icon: a voice's three waves, the middle one the capital J of Jarvis.
/// `scribeJ` in make-icons.swift draws the same on the app's icon.
enum BarIcon {
    /// As wide as the strokes: macOS puts its own space between the menu bar's items.
    static let size = NSSize(width: 11, height: 16)
    private static let stroke: CGFloat = 2.2
    /// Where each side wave stands and how tall it is.
    private static let sides: [(x: CGFloat, height: CGFloat)] = [(1.1, 4.5), (9.9, 6.5)]
    private static let middle: (x: CGFloat, top: CGFloat, bottom: CGFloat) = (5.8, 14.6, 1.6)
    private static let hook: (width: CGFloat, height: CGFloat) = (3.1, 2.6)
    /// How far the J's top bar reaches on each side.
    private static let bar: CGFloat = 2.7

    static func image() -> NSImage {
        let image = NSImage(size: size, flipped: false) { _ in
            let path = NSBezierPath()
            for wave in sides {
                path.move(to: NSPoint(x: wave.x, y: (size.height - wave.height) / 2))
                path.line(to: NSPoint(x: wave.x, y: (size.height + wave.height) / 2))
            }
            path.move(to: NSPoint(x: middle.x - bar, y: middle.top))
            path.line(to: NSPoint(x: middle.x + bar, y: middle.top))
            path.move(to: NSPoint(x: middle.x, y: middle.top))
            path.line(to: NSPoint(x: middle.x, y: middle.bottom + hook.height))
            path.curve(to: NSPoint(x: middle.x - hook.width, y: middle.bottom + 0.3),
                       controlPoint1: NSPoint(x: middle.x, y: middle.bottom + 0.6), controlPoint2: NSPoint(x: middle.x - 1.2, y: middle.bottom - 0.3))
            path.lineWidth = stroke
            path.lineCapStyle = .round
            path.lineJoinStyle = .round
            NSColor.black.setStroke()
            path.stroke()
            return true
        }
        image.isTemplate = true
        image.accessibilityDescription = "Scribe"
        return image
    }
}
