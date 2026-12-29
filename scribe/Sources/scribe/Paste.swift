import AppKit

/// Writes at the caret of the app in front, through the clipboard, which gets back what it held.
enum Paste {
    private static let v: CGKeyCode = 9
    /// The app reads the clipboard some time after the keys: giving it back sooner would paste what he had copied before.
    private static let givenBackAfter = 0.5
    /// Asks clipboard managers not to keep it (nspasteboard.org).
    private static let transient = NSPasteboard.PasteboardType("org.nspasteboard.TransientType")

    /// ⌘S ends a dictation with ⌘ still down: the paste waits for it to come up, so it is the same as after Return.
    private static let commandPoll = 0.02
    private static let longestHold = 1.0

    static func onceCommandIsUp(_ text: String, waited: Double = 0) {
        guard waited < longestHold, CGEventSource.flagsState(.hidSystemState).contains(.maskCommand) else { return atCaret(text) }
        DispatchQueue.main.asyncAfter(deadline: .now() + commandPoll) { onceCommandIsUp(text, waited: waited + commandPoll) }
    }

    /// VCX folds a long paste into a "Paste #1" token, except one that starts with this character, which shows nowhere
    /// (`DICTATED_MARK` in its composer.js).
    static let vcx = "com.mr.vcx.rust"
    private static let vcxMark = "\u{2063}"

    static func marked(_ text: String, for app: String?) -> String { app == vcx ? vcxMark + text : text }

    private static func atCaret(_ text: String) {
        let giveBack = lend(.general, to: marked(text, for: NSWorkspace.shared.frontmostApplication?.bundleIdentifier))
        let source = CGEventSource(stateID: .privateState)
        for down in [true, false] {
            let key = CGEvent(keyboardEventSource: source, virtualKey: v, keyDown: down)
            key?.flags = .maskCommand
            key?.post(tap: .cgAnnotatedSessionEventTap)
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + givenBackAfter, execute: giveBack)
    }

    /// Puts `text` in the pasteboard; what it returns puts back the content before, unless something else was copied since.
    static func lend(_ board: NSPasteboard, to text: String) -> () -> Void {
        let before = (board.pasteboardItems ?? []).map { item in
            let copy = NSPasteboardItem()
            for type in item.types {
                if let data = item.data(forType: type) { copy.setData(data, forType: type) }
            }
            return copy
        }
        board.clearContents()
        board.setString(text, forType: .string)
        board.setData(Data(), forType: transient)
        let count = board.changeCount
        return {
            guard board.changeCount == count else { return }
            board.clearContents()
            if !before.isEmpty { board.writeObjects(before) }
        }
    }
}
