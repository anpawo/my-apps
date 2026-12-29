import AppKit

/// The menu bar's icon: a voice's waves, then the text caret they are written at.
enum BarIcon {
    private static let size = NSSize(width: 20, height: 16)
    private static let stroke: CGFloat = 1.7
    /// Where each wave stands and how tall it is.
    private static let waves: [(x: CGFloat, height: CGFloat)] = [(1.5, 3.5), (4.7, 9), (7.9, 5.5)]
    private static let caret: (x: CGFloat, height: CGFloat, serif: CGFloat) = (14.8, 13, 2.7)

    static func image() -> NSImage {
        let image = NSImage(size: size, flipped: false) { _ in
            let middle = size.height / 2, path = NSBezierPath()
            for wave in waves {
                path.move(to: NSPoint(x: wave.x, y: middle - wave.height / 2))
                path.line(to: NSPoint(x: wave.x, y: middle + wave.height / 2))
            }
            // An I-beam: each end parts into two curved serifs.
            for side in [CGFloat(-1), 1] {
                let end = middle + side * caret.height / 2, fork = end - side * 1.8
                for way in [CGFloat(-1), 1] {
                    path.move(to: NSPoint(x: caret.x, y: middle))
                    path.line(to: NSPoint(x: caret.x, y: fork))
                    path.curve(to: NSPoint(x: caret.x + way * caret.serif, y: end), controlPoint1: NSPoint(x: caret.x, y: end), controlPoint2: NSPoint(x: caret.x + way, y: end))
                }
            }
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
