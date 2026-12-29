import AppKit

/// The keys Scribe takes, before any app sees them. It needs Accessibility.
final class Keys {
    enum Order { case toggle, cancel }

    private static let s: Int64 = 1, escape: Int64 = 53
    /// The left ⌘ alone, as in Handy: the right one still saves. From IOLLEvent.h.
    private static let leftCommand: UInt64 = 0x8, rightCommand: UInt64 = 0x10

    /// Escape is Scribe's only while it listens.
    var takesEscape: () -> Bool = { false }
    private let act: (Order) -> Void
    private var port: CFMachPort?

    init(act: @escaping (Order) -> Void) { self.act = act }

    static func order(code: Int64, flags: CGEventFlags, takesEscape: Bool) -> Order? {
        let others = flags.intersection([.maskShift, .maskAlternate, .maskControl])
        guard others.isEmpty else { return nil }
        if code == s, flags.rawValue & leftCommand != 0, flags.rawValue & rightCommand == 0 { return .toggle }
        if code == escape, takesEscape, !flags.contains(.maskCommand) { return .cancel }
        return nil
    }

    /// False until macOS grants Accessibility.
    func start() -> Bool {
        guard let port = CGEvent.tapCreate(tap: .cgSessionEventTap, place: .headInsertEventTap, options: .defaultTap,
                                           eventsOfInterest: 1 << CGEventType.keyDown.rawValue, callback: { _, type, event, me in
            Unmanaged<Keys>.fromOpaque(me!).takeUnretainedValue().handle(type, event)
        }, userInfo: Unmanaged.passUnretained(self).toOpaque()) else { return false }
        self.port = port
        CFRunLoopAddSource(CFRunLoopGetMain(), CFMachPortCreateRunLoopSource(nil, port, 0), .commonModes)
        CGEvent.tapEnable(tap: port, enable: true)
        return true
    }

    private func handle(_ type: CGEventType, _ event: CGEvent) -> Unmanaged<CGEvent>? {
        if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
            if let port { CGEvent.tapEnable(tap: port, enable: true) }
            return Unmanaged.passUnretained(event)
        }
        guard let order = Self.order(code: event.getIntegerValueField(.keyboardEventKeycode), flags: event.flags, takesEscape: takesEscape()) else {
            return Unmanaged.passUnretained(event)
        }
        // The key held down repeats: taken from the app too, but it asks only once.
        if event.getIntegerValueField(.keyboardEventAutorepeat) == 0 { DispatchQueue.main.async { self.act(order) } }
        return nil
    }
}
