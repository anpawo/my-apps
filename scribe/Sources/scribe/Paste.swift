import AppKit

/// Writes at the caret of the app in front, through the clipboard, which gets back what it held.
enum Paste {
    private static let v: CGKeyCode = 9
    /// The app reads the clipboard some time after the keys: giving it back sooner would paste what he had copied before.
    private static let givenBackAfter = 0.5
    /// Asks clipboard managers not to keep it (nspasteboard.org).
    private static let transient = NSPasteboard.PasteboardType("org.nspasteboard.TransientType")

    static func atCaret(_ text: String) {
        let giveBack = lend(.general, to: text)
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
