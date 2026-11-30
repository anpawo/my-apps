import AppKit
import ApplicationServices

/// Closes the "App Background Activity" alerts after a few seconds, asked 2026-12-01: macOS
/// forces its background-items agent (com.apple.BTMNotificationAgent) to the Alerts style, so
/// they stay on screen until clicked, and switching it to Banners is undone at the next post.
/// Uses the alert's own "Close" action through Accessibility, which animates it out.
@MainActor
final class AlertExpiry {
    private static let lifetime: TimeInterval = 5
    private static let pollInterval: TimeInterval = 1
    /// A hung NotificationCenter must not stall Fleet's main thread for AX's 6 s default.
    private static let axTimeout: Float = 0.5
    private static let maxDepth = 6
    private static let titles: Set<String> = [
        "App Background Activity", "Background Items Added", "Login Items Added",
    ]

    private var seen: [(alert: AXUIElement, since: Date)] = []
    private var timer: Timer?

    func start() {
        timer = Timer.scheduledTimer(withTimeInterval: Self.pollInterval, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.tick() }
        }
    }

    private func tick() {
        guard let pid = NSRunningApplication.runningApplications(
            withBundleIdentifier: "com.apple.notificationcenterui").first?.processIdentifier
        else { seen = []; return }
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, Self.axTimeout)
        let alerts = Self.children(app, kAXWindowsAttribute).flatMap { Self.alerts(in: $0, depth: 0) }
            .filter { Self.titles.contains(Self.title($0) ?? "") }
        let now = Date()
        seen = alerts.map { alert in
            (alert, seen.first { CFEqual($0.alert, alert) }?.since ?? now)
        }
        for entry in seen where now.timeIntervalSince(entry.since) >= Self.lifetime {
            Self.close(entry.alert)
        }
    }

    private static func alerts(in element: AXUIElement, depth: Int) -> [AXUIElement] {
        if attribute(element, kAXSubroleAttribute) as? String == "AXNotificationCenterAlert" { return [element] }
        guard depth < maxDepth else { return [] }
        return children(element, kAXChildrenAttribute).flatMap { alerts(in: $0, depth: depth + 1) }
    }

    private static func title(_ alert: AXUIElement) -> String? {
        children(alert, kAXChildrenAttribute)
            .first { attribute($0, kAXRoleAttribute) as? String == kAXStaticTextRole }
            .flatMap { attribute($0, kAXValueAttribute) as? String }
    }

    private static func close(_ alert: AXUIElement) {
        var names: CFArray?
        guard AXUIElementCopyActionNames(alert, &names) == .success,
              let close = (names as? [String])?.first(where: { $0.contains("Name:Close") })
        else { return }
        let ok = AXUIElementPerformAction(alert, close as CFString) == .success
        NSLog("Fleet: background-activity alert \(ok ? "closed" : "close failed") after \(Int(lifetime)) s")
    }

    private static func attribute(_ element: AXUIElement, _ name: String) -> AnyObject? {
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success else { return nil }
        return value
    }

    private static func children(_ element: AXUIElement, _ name: String) -> [AXUIElement] {
        attribute(element, name) as? [AXUIElement] ?? []
    }
}
