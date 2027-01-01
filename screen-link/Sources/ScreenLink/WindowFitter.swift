import AppKit
import ScreenLinkCore

@_silgen_name("_AXUIElementGetWindow")
private func _AXUIElementGetWindow(_ element: AXUIElement, _ id: UnsafeMutablePointer<CGWindowID>) -> AXError

/// Brings windows maximized on the other screen back to a readable size, and centres a window left alone there.
final class WindowFitter {
    private struct Window {
        let id: CGWindowID
        let pid: pid_t
        var bounds: CGRect
    }

    private static let checkSeconds = 0.25
    private static let sizeKey = "windowSize"

    private let screen: CGDirectDisplayID
    private var timer: Timer?
    private var refused: [CGWindowID: CGRect] = [:]  // windows that kept their size: not asked again until they move
    private var lone: CGWindowID?  // centred once when it became alone: where he drags it next is his choice
    private var appliedSize = WindowFitter.size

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
        guard Self.isAllowed, NSEvent.pressedMouseButtons == 0,
              let area = visibleArea(of: screen), let mac = visibleArea(of: CGMainDisplayID()) else { return }
        var windows = visibleWindows().filter { WindowSize.isApp($0.bounds, on: area) }
        let alone = windows.count == 1 ? windows[0].id : nil
        let becameAlone = alone != nil && alone != lone
        if alone != lone || Self.size != appliedSize { refused = [:] }
        lone = alone
        appliedSize = Self.size
        for (index, window) in windows.enumerated() {
            if let old = refused[window.id], old != window.bounds { refused[window.id] = nil }
            let others = windows.indices.filter { $0 != index }.map { windows[$0].bounds }
            guard refused[window.id] == nil else { continue }
            let resized = Self.size.frame(for: window.bounds, filling: area, mac: mac.size, others: others)
            guard let goal = resized ?? (becameAlone ? WindowSize.centred(window.bounds.size, in: area) : nil),
                  goal != window.bounds else { continue }
            // Only moved: recorded where it lands, or a window of the Mac's size would then be taken for a maximized one.
            refused[window.id] = resized == nil ? goal : window.bounds
            guard let element = element(of: window.id, in: window.pid), !isFullScreen(element) else { continue }
            move(element, to: goal)
            windows[index].bounds = goal  // the next window of this pass takes another quarter
        }
    }

    private func visibleWindows() -> [Window] {
        let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
        return (list as? [[String: Any]] ?? []).compactMap { window in
            guard window[kCGWindowLayer as String] as? Int == 0, window[kCGWindowAlpha as String] as? Double != 0,
                  let id = window[kCGWindowNumber as String] as? CGWindowID,
                  let pid = window[kCGWindowOwnerPID as String] as? pid_t,
                  let dictionary = window[kCGWindowBounds as String] as? NSDictionary,
                  let bounds = CGRect(dictionaryRepresentation: dictionary) else { return nil }
            return Window(id: id, pid: pid, bounds: bounds)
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
