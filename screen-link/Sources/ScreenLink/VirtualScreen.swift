import CoreGraphics
import Foundation
import ScreenLinkCore
import VirtualDisplay

struct LinkError: LocalizedError {
    let errorDescription: String?
    init(_ message: String) { errorDescription = message }
}

/// A display macOS believes is plugged in. It goes away with this object, and its windows come back to the Mac.
final class VirtualScreen {
    // Everything looks 15% bigger than on the MacBook Air (3040x1710 would match its 5.06 points to the millimetre): small
    // text stays readable on the Acer's larger pixels.
    static let width = 2640
    static let height = 1485
    // What the Acer really has: the picture is reduced to it before it is sent.
    static let pixelsWide = 1920
    static let pixelsHigh = 1080
    static let framesPerSecond = 60

    private let display: CGVirtualDisplay
    var id: CGDirectDisplayID { display.displayID }

    init() throws {
        let descriptor = CGVirtualDisplayDescriptor()
        descriptor.queue = .main
        descriptor.name = "Acer via MSI"
        descriptor.maxPixelsWide = UInt32(Self.width)
        descriptor.maxPixelsHigh = UInt32(Self.height)
        descriptor.sizeInMillimeters = CGSize(width: 598, height: 336)
        // Fixed identifiers, so macOS remembers where he placed this display.
        descriptor.vendorID = 0x4D52
        descriptor.productID = 0x0271
        descriptor.serialNum = 1
        let settings = CGVirtualDisplaySettings()
        settings.hiDPI = 0
        settings.modes = [CGVirtualDisplayMode(
            width: UInt32(Self.width), height: UInt32(Self.height), refreshRate: Double(Self.framesPerSecond))]
        guard let display = CGVirtualDisplay(descriptor: descriptor), display.apply(settings) else {
            throw LinkError("macOS refused the display")
        }
        self.display = display
    }

    var side: Side? { Side(of: CGDisplayBounds(id), around: CGDisplayBounds(CGMainDisplayID())) }

    var isMirrored: Bool { CGDisplayIsInMirrorSet(id) != 0 }

    /// macOS first shows a display this dense at 1920x1080. Its place is given again, since its size decides it.
    func useFullSize() throws {
        guard CGDisplayBounds(id).width != CGFloat(Self.width) else { return }
        let modes = CGDisplayCopyAllDisplayModes(id, nil) as? [CGDisplayMode] ?? []
        guard let mode = modes.first(where: { $0.width == Self.width && $0.height == Self.height }) else {
            throw LinkError("macOS does not offer the screen's size")
        }
        let side = side
        try configure { CGConfigureDisplayWithDisplayMode($0, id, mode, nil) }
        if let side { try place(on: side) }
    }

    /// macOS keeps the place for the next time.
    func place(on side: Side) throws {
        if isMirrored {
            let displays = Self.online()
            try configure { change in displays.forEach { CGConfigureDisplayMirrorOfDisplay(change, $0, kCGNullDirectDisplay) } }
        }
        let mac = Self.online().first { CGDisplayIsBuiltin($0) != 0 } ?? CGMainDisplayID()
        let bounds = CGRect(origin: .zero, size: CGDisplayBounds(mac).size)
        let origin = side.origin(of: CGSize(width: Self.width, height: Self.height), around: bounds)
        try configure { change in
            CGConfigureDisplayOrigin(change, mac, 0, 0)
            CGConfigureDisplayOrigin(change, id, Int32(origin.x), Int32(origin.y))
        }
    }

    private func configure(_ change: (CGDisplayConfigRef?) -> Void) throws {
        var configuration: CGDisplayConfigRef?
        guard CGBeginDisplayConfiguration(&configuration) == .success else { throw LinkError("macOS refused to move the screen") }
        change(configuration)
        guard CGCompleteDisplayConfiguration(configuration, .permanently) == .success else {
            throw LinkError("macOS refused to move the screen")
        }
    }

    private static func online() -> [CGDirectDisplayID] {
        var displays = [CGDirectDisplayID](repeating: 0, count: 16)
        var count: UInt32 = 0
        CGGetOnlineDisplayList(UInt32(displays.count), &displays, &count)
        return Array(displays.prefix(Int(count)))
    }
}
