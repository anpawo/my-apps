import AppKit
import ApplicationServices

/// `desks resident`: what the login agent `app.desk` runs, with nothing on screen.
@MainActor
enum Resident {
    private static let alerts = AlertExpiry()

    static func run() -> Int32 {
        let app = NSApplication.shared
        app.setActivationPolicy(.accessory)
        guard HotKeys.register() else { return 1 }
        alerts.start()
        NSLog("%@", "desk: ⌥⌘← and ⌥⌘→ are held, accessibility \(AXIsProcessTrusted() ? "granted" : "missing")")
        app.run()
        return 0
    }
}
