import AppKit
import ScreenLinkCore

@_silgen_name("_AXUIElementGetWindow")
private func _AXUIElementGetWindow(_ element: AXUIElement, _ id: UnsafeMutablePointer<CGWindowID>) -> AXError

/// Brings windows maximized on the other screen back to a readable size.
final class WindowFitter {
    private static let checkSeconds = 0.25
    private static let sizeKey = "windowSize"

    private let screen: CGDirectDisplayID
    private var timer: Timer?
    private var refused: [CGWindowID: CGRect] = [:]  // windows that kept their size: not asked again until they move

    static var size: WindowSize {
        get { UserDefaults.standard.string(forKey: sizeKey).flatMap(WindowSize.init) ?? .sameAsMac }
        set { UserDefaults.standard.set(newValue.rawValue, forKey: sizeKey) }
    }

    static var isAllowed: Bool { AXIsProcessTrusted() }

    static func askPermission() {
        AXIsProcessTrustedWithOptions([kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary)
    }

    init(screen: CGDirectDisplayID) {
        self.screen = screen
        timer = Timer.scheduledTimer(withTimeInterval: Self.checkSeconds, repeats: true) { [weak self] _ in self?.check() }
    }

    deinit { timer?.invalidate() }

    private func check() {
        // Mid-drag, the size is still his to choose.
        guard Self.size != .wholeScreen, Self.isAllowed, NSEvent.pressedMouseButtons == 0,
              let area = visibleArea(of: screen), let mac = visibleArea(of: CGMainDisplayID()) else { return }
        let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
        for window in windows as? [[String: Any]] ?? [] where window[kCGWindowLayer as String] as? Int == 0 {
            guard let id = window[kCGWindowNumber as String] as? CGWindowID,
                  let pid = window[kCGWindowOwnerPID as String] as? pid_t,
                  let dictionary = window[kCGWindowBounds as String] as? NSDictionary,
                  let bounds = CGRect(dictionaryRepresentation: dictionary), refused[id] != bounds,
                  let goal = Self.size.frame(for: bounds, filling: area, mac: mac.size) else { continue }
            refused[id] = bounds
            if let element = element(of: id, in: pid), !isFullScreen(element) { move(element, to: goal) }
        }
    }

    /// The screen without its menu bar and Dock, in the global coordinates windows are given in.
    private func visibleArea(of display: CGDirectDisplayID) -> CGRect? {
        let key = NSDeviceDescriptionKey("NSScreenNumber")
        guard let screen = NSScreen.screens.first(where: { $0.deviceDescription[key] as? CGDirectDisplayID == display })
        else { return nil }
        let frame = screen.visibleFrame
        return CGRect(
            x: frame.minX, y: CGDisplayBounds(CGMainDisplayID()).height - frame.maxY, width: frame.width, height: frame.height)
    }

    private func element(of id: CGWindowID, in pid: pid_t) -> AXUIElement? {
        var value: CFTypeRef?
        AXUIElementCopyAttributeValue(AXUIElementCreateApplication(pid), kAXWindowsAttribute as CFString, &value)
        return (value as? [AXUIElement])?.first {
            var found = CGWindowID(0)
            return _AXUIElementGetWindow($0, &found) == .success && found == id
        }
    }

    /// Real full screen is a choice, for a video say: only maximized windows are resized.
    private func isFullScreen(_ window: AXUIElement) -> Bool {
        var value: CFTypeRef?
        AXUIElementCopyAttributeValue(window, "AXFullScreen" as CFString, &value)
        return value as? Bool ?? false
    }

    private func move(_ window: AXUIElement, to frame: CGRect) {
        var size = frame.size, origin = frame.origin
        if let value = AXValueCreate(.cgSize, &size) { AXUIElementSetAttributeValue(window, kAXSizeAttribute as CFString, value) }
        if let value = AXValueCreate(.cgPoint, &origin) { AXUIElementSetAttributeValue(window, kAXPositionAttribute as CFString, value) }
    }
}
