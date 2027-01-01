import AppKit
import ScreenLinkCore

extension Side {
    var title: String { rawValue.capitalized }
}

extension WindowSize {
    var title: String {
        switch self {
        case .sameAsMac: "Same as on the Mac"
        case .slightlyLarger: "10% Larger"
        case .quarter: "Quarter of the Screen"
        case .wholeScreen: "Whole Screen"
        }
    }
}

extension Link.State {
    var title: String {
        switch self {
        case .off: "Off"
        case .connecting: "Connecting…"
        case .on: "Connected"
        case .waiting(let reason): "\(reason), retrying…"
        case .needsPermission: "Allow screen recording, then reopen"
        }
    }
}

/// The menu bar icon: turn the link on or off, and choose the side the screen is on.
final class StatusMenu: NSObject, NSMenuDelegate {
    private static let recordingSettings =
        URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture")!

    private let link: Link
    private let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)

    init(link: Link) {
        self.link = link
        super.init()
        item.button?.image = NSImage(systemSymbolName: "display.2", accessibilityDescription: "Screen Link")
        let menu = NSMenu()
        menu.autoenablesItems = false
        menu.delegate = self
        item.menu = menu
        link.onChange = { [weak self] in self?.showState() }
        showState()
    }

    private func showState() {
        item.button?.appearsDisabled = link.state != .on
        item.button?.toolTip = "Screen Link: \(link.state.title)"
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        menu.addItem(withTitle: link.state.title, action: nil, keyEquivalent: "").isEnabled = false
        if link.state == .needsPermission { add("Open Screen Recording Settings…", #selector(openSettings), to: menu) }
        add(link.state == .off ? "Turn On" : "Turn Off", #selector(toggle), to: menu)
        menu.addItem(.separator())
        menu.addItem(withTitle: "Screen Position", action: nil, keyEquivalent: "").isEnabled = false
        for side in Side.allCases {
            let entry = add(side.title, #selector(place(_:)), to: menu)
            entry.representedObject = side
            entry.state = link.screen?.side == side ? .on : .off
            entry.isEnabled = link.state == .on
        }
        menu.addItem(.separator())
        menu.addItem(withTitle: "Maximized Windows", action: nil, keyEquivalent: "").isEnabled = false
        for size in WindowSize.allCases {
            let entry = add(size.title, #selector(resize(_:)), to: menu)
            entry.representedObject = size
            entry.state = WindowFitter.size == size ? .on : .off
        }
        if !WindowFitter.isAllowed { add("Allow Resizing Windows…", #selector(allowResizing), to: menu) }
        menu.addItem(.separator())
        add("Quit Screen Link", #selector(quit), to: menu)
    }

    @discardableResult
    private func add(_ title: String, _ action: Selector, to menu: NSMenu) -> NSMenuItem {
        let entry = menu.addItem(withTitle: title, action: action, keyEquivalent: "")
        entry.target = self
        return entry
    }

    @objc private func toggle() { link.state == .off ? link.start() : link.stop() }
    @objc private func place(_ sender: NSMenuItem) { (sender.representedObject as? Side).map(link.place(on:)) }
    @objc private func resize(_ sender: NSMenuItem) { (sender.representedObject as? WindowSize).map { WindowFitter.size = $0 } }
    @objc private func allowResizing() { WindowFitter.askPermission() }
    @objc private func openSettings() { NSWorkspace.shared.open(Self.recordingSettings) }
    @objc private func quit() { link.stop(); NSApp.terminate(nil) }
}
