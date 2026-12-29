import AppKit

/// One dictation at a time, from the shortcut to the text written at the caret.
final class Dictation {
    enum State { case idle, listening, ending }

    /// Opening a model already there takes less than this: only a download is worth a word.
    private static let noteAfter = 1.5
    private static let problemSeconds = 5.0
    private static let fadeSeconds = 0.25

    let model = BubbleModel()
    private(set) var state = State.idle
    private(set) var last = ""
    private lazy var panel = BubblePanel(model)
    private var engine: Engine?
    private var started = Date.now
    /// Closes the bubble; a dictation started meanwhile calls it off.
    private var closing: DispatchWorkItem?

    func toggle() {
        switch state {
        case .idle: start()
        case .listening: finish()
        case .ending: break
        }
    }

    func cancel() {
        engine?.cancel()
        close(after: 0)
    }

    private func start() {
        closing?.cancel()
        started = .now
        model.transcript = Transcript()
        model.note = nil
        (model.ending, model.failed) = (false, false)
        panel.show()
        model.shown = true
        do {
            engine = try Engine { [weak self] in self?.hear($0) }
            state = .listening
        } catch { fail("\(error.localizedDescription)") }
    }

    /// The last words are heard, then the text is written.
    func finish() {
        guard state == .listening else { return }
        state = .ending
        model.ending = true
        engine?.stop()
    }

    private func hear(_ event: Engine.Event) {
        switch event {
        case let .loading(progress):
            guard Date.now.timeIntervalSince(started) > Self.noteAfter else { return }
            model.note = "Getting the speech model ready, \(Int(progress * 100))%"
        case .listening: model.note = nil
        case let .pass(settled, live):
            model.note = nil
            model.transcript.pass(settled: settled, live: live)
        case .done:
            let text = model.transcript.text
            if !text.isEmpty {
                last = text
                Paste.onceCommandIsUp(text)
            }
            close(after: 0)
        case let .failed(problem): fail(problem)
        }
    }

    private func fail(_ problem: String) {
        // The words heard before it broke stay in the menu.
        if !model.transcript.text.isEmpty { last = model.transcript.text }
        model.failed = true
        model.note = problem
        close(after: Self.problemSeconds)
    }

    private func close(after seconds: Double) {
        engine = nil
        state = .idle
        let hide = DispatchWorkItem { [weak self] in
            guard let self else { return }
            model.shown = false
            let leave = DispatchWorkItem { [weak self] in self?.panel.orderOut(nil) }
            closing = leave
            DispatchQueue.main.asyncAfter(deadline: .now() + Self.fadeSeconds, execute: leave)
        }
        closing = hide
        DispatchQueue.main.asyncAfter(deadline: .now() + seconds, execute: hide)
    }
}
