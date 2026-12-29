import AppKit

/// The menu bar's icon: a voice's three waves, the middle one hooked a little into the J of Jarvis.
enum BarIcon {
    private static let size = NSSize(width: 18, height: 16)
    private static let stroke: CGFloat = 1.9
    /// Where each side wave stands and how tall it is.
    private static let sides: [(x: CGFloat, height: CGFloat)] = [(4.6, 4.5), (13.4, 6.5)]
    private static let middle: (x: CGFloat, top: CGFloat, bottom: CGFloat) = (9.3, 14.6, 1.6)
    private static let hook: (width: CGFloat, height: CGFloat) = (3.1, 2.6)

    static func image() -> NSImage {
        let image = NSImage(size: size, flipped: false) { _ in
            let path = NSBezierPath()
            for wave in sides {
                path.move(to: NSPoint(x: wave.x, y: (size.height - wave.height) / 2))
                path.line(to: NSPoint(x: wave.x, y: (size.height + wave.height) / 2))
            }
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
