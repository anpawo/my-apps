import AppKit

final class App: NSObject, NSApplicationDelegate, NSMenuDelegate {
    private static let grantPoll = 2.0
    private static let accessibility = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")!

    private let dictation = Dictation()
    private lazy var keys = Keys { [dictation] order in
        switch order {
        case .toggle: dictation.toggle()
        case .cancel: dictation.cancel()
        }
    }
    private let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)

    func applicationDidFinishLaunching(_: Notification) {
        let icon = NSImage(systemSymbolName: "mic", accessibilityDescription: "Scribe")
        icon?.isTemplate = true
        item.button?.image = icon
        let menu = NSMenu()
        menu.delegate = self
        item.menu = menu
        keys.takesEscape = { [dictation] in dictation.state != .idle }
        let prompt = kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String
        _ = AXIsProcessTrustedWithOptions([prompt: true] as CFDictionary)
        Timer.scheduledTimer(withTimeInterval: Self.grantPoll, repeats: true) { [weak self] timer in
            guard AXIsProcessTrusted(), let self else { return }
            timer.invalidate()
            NSLog(keys.start() ? "scribe: ready" : "scribe: the key tap was refused")
        }.fire()
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        if AXIsProcessTrusted() {
            add("Left ⌘S dictates, Esc cancels", nil, to: menu)
        } else {
            add("Allow Accessibility…", #selector(allow), to: menu)
        }
        add("Copy Last Dictation", dictation.last.isEmpty ? nil : #selector(copyLast), to: menu)
        menu.addItem(.separator())
        menu.addItem(NSMenuItem(title: "Quit Scribe", action: #selector(NSApplication.terminate), keyEquivalent: ""))
    }

    private func add(_ title: String, _ action: Selector?, to menu: NSMenu) {
        let entry = NSMenuItem(title: title, action: action, keyEquivalent: "")
        entry.target = self
        menu.addItem(entry)
    }

    @objc private func allow() { NSWorkspace.shared.open(Self.accessibility) }

    @objc private func copyLast() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(dictation.last, forType: .string)
    }
}
