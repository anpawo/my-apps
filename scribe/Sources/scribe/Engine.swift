import Foundation

/// `vcx-dictation`, VCX's speech engine, copied beside this program: it runs only while he dictates, so the microphone
/// and the model's memory go with it. Its protocol is at the top of its `main.swift`.
final class Engine {
    enum Event: Equatable {
        case loading(Double), listening, pass(settled: String, live: String), done, failed(String)

        init?(line: Data) {
            guard let fields = try? JSONSerialization.jsonObject(with: line) as? [String: Any] else { return nil }
            if let problem = fields["error"] as? String { self = .failed(problem); return }
            if let settled = fields["settled"] as? String, let live = fields["live"] as? String {
                self = .pass(settled: settled, live: live)
                return
            }
            switch fields["state"] as? String {
            case "loading": self = .loading(fields["progress"] as? Double ?? 0)
            case "listening": self = .listening
            case "done": self = .done
            default: return nil
            }
        }

        var isLast: Bool {
            switch self {
            case .done, .failed: true
            default: false
            }
        }
    }

    static let program = Bundle.main.executableURL!.resolvingSymlinksInPath().deletingLastPathComponent().appendingPathComponent("vcx-dictation")

    private let process = Process()
    private let orders = Pipe()
    private var tell: ((Event) -> Void)?

    /// `tell` hears each event on the main thread, the last one being `done` or `failed`. `recording` is heard in place
    /// of the microphone.
    init(recording: String? = nil, tell: @escaping (Event) -> Void) throws {
        self.tell = tell
        let output = Pipe()
        process.executableURL = Self.program
        process.arguments = recording.map { [$0] } ?? []
        process.standardInput = orders
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        // An engine that has just ended must not take the app down when told to stop.
        _ = fcntl(orders.fileHandleForWriting.fileDescriptor, F_SETNOSIGPIPE, 1)
        try process.run()
        Thread.detachNewThread { [weak self] in
            var rest = Data()
            while case let piece = output.fileHandleForReading.availableData, !piece.isEmpty {
                rest += piece
                while let end = rest.firstIndex(of: 10) {
                    let event = Event(line: rest[..<end])
                    rest = Data(rest[(end + 1)...])
                    if let event { DispatchQueue.main.async { self?.hear(event) } }
                }
            }
            DispatchQueue.main.async { self?.hear(.failed("The speech engine ended on its own.")) }
        }
    }

    func stop() { try? orders.fileHandleForWriting.write(contentsOf: Data("stop\n".utf8)) }

    /// Ends it at once, and nothing more is told.
    func cancel() {
        tell = nil
        process.terminate()
    }

    private func hear(_ event: Event) {
        let told = tell
        if event.isLast { tell = nil }
        told?(event)
    }
}
