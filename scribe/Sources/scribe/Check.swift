import AppKit
import SwiftUI

/// Checks and pictures that put nothing on the screen.
@MainActor
enum Check {
    static func selftest() -> Bool {
        var failures: [String] = []
        func expect(_ ok: Bool, _ behaviour: String) { if !ok { failures.append(behaviour) } }

        var said = Transcript()
        said.pass(settled: "", live: "Fais un poush sur")
        let first = said.words
        said.pass(settled: "", live: "Fais un push sur le repo")
        expect(said.words.map(\.text) == ["Fais", "un", "push", "sur", "le", "repo"], "a pass replaces the text still being heard")
        expect([0, 1, 3].allSatisfy { said.words[$0] == first[$0] }, "a corrected word leaves the others in place")
        expect(!first.map(\.id).contains(said.words[2].id), "a corrected word arrives anew")
        let id = said.words[5].id
        said.pass(settled: "Fais un push sur le repo.", live: " Puis")
        said.pass(settled: " Puis stop.", live: "")
        expect(said.text == "Fais un push sur le repo. Puis stop.", "settled text adds up")
        expect(said.words[5].id == id && said.words[5].text == "repo.", "an ending mark does not make a new word")

        let left = CGEventFlags(rawValue: CGEventFlags.maskCommand.rawValue | 0x8), right = CGEventFlags(rawValue: CGEventFlags.maskCommand.rawValue | 0x10)
        expect(Keys.order(code: 1, flags: left, dictating: false) == .toggle, "left ⌘S dictates")
        expect(Keys.order(code: 1, flags: right, dictating: false) == nil, "right ⌘S is left to the app")
        expect(Keys.order(code: 1, flags: left.union(.maskShift), dictating: false) == nil, "⇧⌘S is left to the app")
        expect(Keys.order(code: 53, flags: [], dictating: false) == nil && Keys.order(code: 53, flags: [], dictating: true) == .cancel, "Escape cancels only while listening")
        expect(Keys.order(code: 36, flags: [], dictating: true) == .finish && Keys.order(code: 36, flags: [], dictating: false) == nil, "Return writes the text only while dictating")
        expect(Keys.order(code: 36, flags: .maskShift, dictating: true) == nil, "⇧Return is left to the app")

        let board = NSPasteboard.withUniqueName()
        board.setString("his", forType: .string)
        let giveBack = Paste.lend(board, to: "dictated")
        expect(board.string(forType: .string) == "dictated", "the clipboard is lent to the text")
        giveBack()
        expect(board.string(forType: .string) == "his", "the clipboard gets back what it held")
        let late = Paste.lend(board, to: "dictated")
        board.clearContents()
        board.setString("copied since", forType: .string)
        late()
        expect(board.string(forType: .string) == "copied since", "what he copies meanwhile is kept")
        board.releaseGlobally()

        expect(Paste.marked("a", for: Paste.vcx) == "\u{2063}a" && Paste.marked("a", for: "com.apple.Notes") == "a", "only VCX gets the mark")
        expect(Engine.Event(line: Data(#"{"settled":"a","live":" b"}"#.utf8)) == .pass(settled: "a", live: " b"), "a pass is read")
        expect(WordFlow.lines(widths: [50, 50, 50], in: 110, space: 4).map(\.line) == [0, 0, 1], "words wrap")
        failures.forEach { print("FAILED: \($0)") }
        print(failures.isEmpty ? "ok" : "\(failures.count) failed")
        return failures.isEmpty
    }

    /// The whole path but the microphone and the paste: prints each pass, then the text.
    static func hear(_ recording: String) -> Never {
        var said = Transcript()
        let engine = try! Engine(recording: recording) { event in
            switch event {
            case let .pass(settled, live):
                said.pass(settled: settled, live: live)
                print("… \(said.text)")
            case .done:
                print(said.text)
                exit(0)
            case let .failed(problem):
                print("failed: \(problem)")
                exit(1)
            default: break
            }
        }
        withExtendedLifetime(engine) { RunLoop.main.run() }
        exit(1)
    }

    /// The README's pictures, drawn by the app's own view.
    static func docs(into folder: URL) {
        let now = Date(timeIntervalSinceReferenceDate: 0.5), before = now - 5
        let long = "J'ai une question à te poser. Est-ce que la dictée peut corriger le texte en direct, pendant que je parle, et garder les mots anglais comme commit, push ou training au milieu d'une phrase en français ? Parce que d'habitude ça les traduit, et je dois tout relire. Là je continue à parler pour remplir la bulle, et seules les dernières lignes restent."
        let states: [(String, (BubbleModel) -> Void)] = [
            ("listening", { _ in }),
            ("words", { $0.transcript.pass(settled: "", live: "Fais un poush sur", at: before); $0.transcript.pass(settled: "", live: "Fais un push sur le repo, then open the pull request", at: now - 0.25) }),
            ("long", { $0.transcript.pass(settled: long, live: "", at: before) }),
            ("ending", { $0.transcript.pass(settled: "Fais un push sur le repo.", live: "", at: before); $0.ending = true }),
            ("loading", { $0.note = "Getting the speech model ready, 40%" }),
            ("problem", { $0.note = "The speech engine ended on its own."; $0.failed = true }),
        ]
        let bar = HStack(spacing: 0) {
            ForEach([Color.black, .white], id: \.self) { ink in
                Image(nsImage: BarIcon.image()).renderingMode(.template).foregroundStyle(ink).frame(width: 44, height: 24).background(ink == .black ? Color(white: 0.93) : Color(white: 0.15))
            }
        }
        save(bar, scale: 8, folder.appendingPathComponent("bar-icon.png"))
        for (name, set) in states {
            let model = BubbleModel()
            model.shown = true
            set(model)
            let view = BubbleView(model: model, frozen: now).frame(width: BubbleView.width + 2 * BubbleView.margin, height: 190).background(Color(white: 0.93))
            save(view, scale: 2, folder.appendingPathComponent("\(name).png"))
        }
    }

    private static func save(_ view: some View, scale: CGFloat, _ file: URL) {
        let renderer = ImageRenderer(content: view)
        renderer.scale = scale
        try! NSBitmapImageRep(cgImage: renderer.cgImage!).representation(using: .png, properties: [:])!.write(to: file)
    }
}
