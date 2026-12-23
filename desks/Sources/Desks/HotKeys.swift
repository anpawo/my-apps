import AppKit
import Carbon.HIToolbox
import DesksCore

/// ⌥⌘← and ⌥⌘→ send the window in front to the desktop on that side, and he stays where he is.
///
/// Carbon's `RegisterEventHotKey`, not an event monitor: it needs no permission, and it alone takes the chord so the
/// app in front never sees it.
@MainActor
enum HotKeys {
    private static let chords: [(key: Int, target: Target)] = [(kVK_LeftArrow, .previous), (kVK_RightArrow, .next)]
    private static let signature: OSType = 0x4445_534B   // 'DESK'
    /// Held for the life of the process.
    private static var registered: [EventHotKeyRef] = []

    static func register() -> Bool {
        var pressed = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
        let installed = InstallEventHandler(GetEventDispatcherTarget(), { _, event, _ in
            var hotKey = EventHotKeyID()
            GetEventParameter(event, EventParamName(kEventParamDirectObject), EventParamType(typeEventHotKeyID), nil,
                              MemoryLayout<EventHotKeyID>.size, nil, &hotKey)
            let index = Int(hotKey.id)
            DispatchQueue.main.async { MainActor.assumeIsolated { HotKeys.fire(index) } }
            return noErr
        }, 1, &pressed, nil, nil)
        guard installed == noErr else { return false }
        for (index, chord) in chords.enumerated() {
            var ref: EventHotKeyRef?
            let status = RegisterEventHotKey(UInt32(chord.key), UInt32(cmdKey | optionKey),
                                             EventHotKeyID(signature: signature, id: UInt32(index)),
                                             GetEventDispatcherTarget(), 0, &ref)
            guard status == noErr, let ref else {
                NSLog("%@", "desk: another app holds the chord of \(chord.target) (\(status))")
                return false
            }
            registered.append(ref)
        }
        return true
    }

    private static func fire(_ index: Int) {
        let target = chords[index].target
        let sent = Spaces.sendFrontWindow(to: target, follow: false)
        NSLog("%@", "desk: \(target) \(sent ? "sent" : "had nowhere to send it")")
    }
}
