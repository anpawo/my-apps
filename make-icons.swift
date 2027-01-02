// Draws each app's icon in Fleet's style, white on a dark tile, into <app>/Resources/AppIcon.icns, which its
// build copies into the bundle. Run from the repo root: swift make-icons.swift [app…]
import AppKit

func glyph(_ name: String, box: CGFloat, weight: NSFont.Weight = .medium,
           at c: NSPoint = NSPoint(x: 512, y: 512), angle: CGFloat = 0, op: NSCompositingOperation = .sourceOver) {
    let config = NSImage.SymbolConfiguration(pointSize: 400, weight: weight).applying(.init(paletteColors: [.white]))
    let image = NSImage(systemSymbolName: name, accessibilityDescription: nil)!.withSymbolConfiguration(config)!
    // Symbols differ in shape: each is fitted to a square box rather than drawn at one point size.
    let k = min(box / image.size.width, box / image.size.height)
    let w = image.size.width * k, h = image.size.height * k
    NSGraphicsContext.saveGraphicsState()
    let t = NSAffineTransform(); t.translateX(by: c.x, yBy: c.y); t.rotate(byDegrees: angle); t.concat()
    image.draw(in: NSRect(x: -w / 2, y: -h / 2, width: w, height: h), from: .zero, operation: op, fraction: 1)
    NSGraphicsContext.restoreGraphicsState()
}

// mac-guard's: a shield standing in front of the Apple logo, a gap of tile between them.
func guardedApple() {
    let shield = NSPoint(x: 610, y: 400)
    let apple = NSImage(size: NSSize(width: 1024, height: 1024), flipped: false) { _ in
        glyph("apple.logo", box: 560, at: NSPoint(x: 440, y: 580))
        glyph("shield.fill", box: 500, at: shield, op: .destinationOut)
        return true
    }
    apple.draw(in: NSRect(x: 0, y: 0, width: 1024, height: 1024), from: .zero, operation: .sourceOver, fraction: 0.6)
    glyph("shield.fill", box: 420, at: shield)
}

// Watcher's: the line left for you, a note pinned to the tile.
func pinnedNote() {
    NSGraphicsContext.saveGraphicsState()
    let t = NSAffineTransform(); t.translateX(by: 512, yBy: 512); t.rotate(byDegrees: -6); t.translateX(by: -512, yBy: -512)
    t.concat()
    NSColor(white: 1, alpha: 0.16).setFill()
    NSBezierPath(roundedRect: NSRect(x: 270, y: 230, width: 484, height: 460), xRadius: 44, yRadius: 44).fill()
    NSColor(white: 1, alpha: 0.55).setFill()
    for (i, w) in [330, 380, 250].enumerated() {
        NSBezierPath(roundedRect: NSRect(x: 340, y: 500 - CGFloat(i) * 90, width: CGFloat(w), height: 34),
                     xRadius: 17, yRadius: 17).fill()
    }
    NSGraphicsContext.restoreGraphicsState()
    glyph("pin.fill", box: 300, at: NSPoint(x: 560, y: 700), angle: -35)
}

// one-text's: one bubble with an asterisk cut out of it, every chat in one.
func oneBubble() {
    NSImage(size: NSSize(width: 1024, height: 1024), flipped: false) { _ in
        glyph("bubble.fill", box: 520)
        NSGraphicsContext.current!.compositingOperation = .destinationOut
        // Centred on the bubble's body, above its tail.
        let centre = NSPoint(x: 512, y: 562), arm: CGFloat = 92, arms = 6
        let star = NSBezierPath()
        for i in 0..<arms {
            let a = CGFloat(i) * .pi * 2 / CGFloat(arms) + .pi / 2
            star.move(to: centre); star.line(to: NSPoint(x: centre.x + arm * cos(a), y: centre.y + arm * sin(a)))
        }
        star.lineWidth = 40; star.lineCapStyle = .round; star.lineJoinStyle = .round
        NSColor.black.setStroke(); star.stroke()
        return true
    }.draw(in: NSRect(x: 0, y: 0, width: 1024, height: 1024), from: .zero, operation: .sourceOver, fraction: 1)
}

// Scribe's: its menu bar icon (scribe/Sources/scribe/BarIcon.swift, same shape), a voice's waves around a capital J.
func scribeJ() {
    let path = NSBezierPath()
    path.move(to: NSPoint(x: 1.1, y: 5.75)); path.line(to: NSPoint(x: 1.1, y: 10.25))
    path.move(to: NSPoint(x: 9.9, y: 4.75)); path.line(to: NSPoint(x: 9.9, y: 11.25))
    path.move(to: NSPoint(x: 3.1, y: 14.6)); path.line(to: NSPoint(x: 8.5, y: 14.6))
    path.move(to: NSPoint(x: 5.8, y: 14.6)); path.line(to: NSPoint(x: 5.8, y: 4.2))
    path.curve(to: NSPoint(x: 2.7, y: 1.9), controlPoint1: NSPoint(x: 5.8, y: 2.2), controlPoint2: NSPoint(x: 4.6, y: 1.3))
    path.lineWidth = 2.2
    path.lineCapStyle = .round; path.lineJoinStyle = .round
    let t = NSAffineTransform(); t.translateX(by: 512, yBy: 512); t.scale(by: 33); t.translateX(by: -5.5, yBy: -8.1)
    path.transform(using: t as AffineTransform)
    path.lineWidth *= 33
    NSColor.white.setStroke(); path.stroke()
}

let apps: [(dir: String, draw: () -> Void)] = [
    ("alt-tab", { glyph("macwindow.on.rectangle", box: 480) }),
    ("opener", { glyph("magnifyingglass", box: 470, weight: .semibold) }),
    ("autocorrect", { glyph("character.cursor.ibeam", box: 480) }),
    ("screenshot", { glyph("camera.viewfinder", box: 500) }),
    ("watcher", pinnedNote),
    ("paperclip", { glyph("paperclip", box: 500) }),
    ("one-text", oneBubble),
    ("mac-guard", guardedApple),
    ("viewer", { glyph("play.rectangle.on.rectangle", box: 500) }),
    ("desks", { glyph("square.split.2x1", box: 500) }),
    ("scribe", scribeJ),
    ("screen-link", { glyph("display.2", box: 540) }),
    ("tally", { glyph("eurosign", box: 440, weight: .semibold) }),
    ("pc-monitor", { glyph("desktopcomputer", box: 520) }),
]

func png(_ px: Int, _ draw: () -> Void) -> Data {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: px, pixelsHigh: px, bitsPerSample: 8,
                               samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                               colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let t = NSAffineTransform(); t.scale(by: CGFloat(px) / 1024); t.concat()
    // Apple's macOS icon grid: an 824 pt tile with a 185 pt corner, centred on a 1024 canvas.
    let shape = NSBezierPath(roundedRect: NSRect(x: 100, y: 100, width: 824, height: 824), xRadius: 185, yRadius: 185)
    NSGradient(starting: NSColor(srgbRed: 0.24, green: 0.25, blue: 0.28, alpha: 1),
               ending: NSColor(srgbRed: 0.09, green: 0.09, blue: 0.11, alpha: 1))!.draw(in: shape, angle: -90)
    draw()
    NSGraphicsContext.restoreGraphicsState()
    return rep.representation(using: .png, properties: [:])!
}

// Names given (swift make-icons.swift mac-guard): only those, so the others' .icns stay as committed.
let only = Set(CommandLine.arguments.dropFirst())
for app in apps where only.isEmpty || only.contains(app.dir) {
    let set = URL(fileURLWithPath: NSTemporaryDirectory()).appendingPathComponent("\(app.dir).iconset")
    try? FileManager.default.removeItem(at: set)
    try! FileManager.default.createDirectory(at: set, withIntermediateDirectories: true)
    for pt in [16, 32, 128, 256, 512] {
        try! png(pt, app.draw).write(to: set.appendingPathComponent("icon_\(pt)x\(pt).png"))
        try! png(pt * 2, app.draw).write(to: set.appendingPathComponent("icon_\(pt)x\(pt)@2x.png"))
    }
    let p = Process()
    p.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
    p.arguments = ["-c", "icns", set.path, "-o", "\(app.dir)/Resources/AppIcon.icns"]
    try! p.run()
    p.waitUntilExit()
    guard p.terminationStatus == 0 else { exit(p.terminationStatus) }
    // the picture the root README's table shows
    try! FileManager.default.createDirectory(atPath: "\(app.dir)/docs", withIntermediateDirectories: true)
    try! png(256, app.draw).write(to: URL(fileURLWithPath: "\(app.dir)/docs/icon.png"))
}
