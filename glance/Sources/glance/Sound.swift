import AVFoundation
import ScreenCaptureKit

final class Listener: NSObject, SCStreamOutput, @unchecked Sendable {
    static let rate = 16_000
    private static let microphoneBufferFrames: AVAudioFrameCount = 1024

    enum Source: String {
        case computer = "Mac"
        case microphone = "Microphone"
    }

    private let hear: (AVAudioPCMBuffer, CMTime) -> Void
    private let queue = DispatchQueue(label: "com.mr.glance.listener")
    /// On the main thread.
    private var stream: SCStream?
    private var engine: AVAudioEngine?
    private var stopped = false

    init(hear: @escaping (AVAudioPCMBuffer, CMTime) -> Void) { self.hear = hear }

    @MainActor
    func start(_ source: Source) async throws {
        try Task.checkCancellation()
        if source == .microphone { return try startMicrophone() }
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        try Task.checkCancellation()
        guard let display = content.displays.first else { throw Screen.Failure.noDisplay }
        let config = SCStreamConfiguration()
        config.capturesAudio = true
        config.excludesCurrentProcessAudio = true
        config.sampleRate = Self.rate
        config.channelCount = 1
        // A stream always has a picture: the smallest, once a second.
        (config.width, config.height) = (2, 2)
        config.minimumFrameInterval = CMTime(value: 1, timescale: 1)
        let stream = SCStream(filter: SCContentFilter(display: display, excludingWindows: []), configuration: config, delegate: nil)
        try stream.addStreamOutput(self, type: .audio, sampleHandlerQueue: queue)
        // Taken and dropped: without a screen output SCStream logs every frame it has nowhere to send.
        try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
        try await stream.startCapture()
        self.stream = stream
        // `stop` came while it was starting.
        if stopped { try? await stream.stopCapture() }
    }

    @MainActor
    private func startMicrophone() throws {
        let engine = AVAudioEngine()
        let input = engine.inputNode, format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else { throw Failure.noMicrophone }
        input.installTap(onBus: 0, bufferSize: Self.microphoneBufferFrames, format: format) { [weak self] buffer, time in
            guard let self else { return }
            let timestamp = time.isHostTimeValid ? CMClockMakeHostTimeFromSystemUnits(time.hostTime) : .invalid
            self.queue.sync { self.hear(buffer, timestamp) }
        }
        self.engine = engine
        try engine.start()
    }

    @MainActor
    func stop() async {
        stopped = true
        engine?.stop()
        engine?.inputNode.removeTap(onBus: 0)
        engine = nil
        try? await stream?.stopCapture()
        stream = nil
        queue.sync {}
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer buffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .audio, buffer.isValid, buffer.numSamples > 0,
              let description = buffer.formatDescription else { return }
        let format = AVAudioFormat(cmAudioFormatDescription: description)
        let count = AVAudioFrameCount(buffer.numSamples)
        guard let piece = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: count) else { return }
        piece.frameLength = count
        guard CMSampleBufferCopyPCMDataIntoAudioBufferList(buffer, at: 0, frameCount: Int32(count), into: piece.mutableAudioBufferList) == noErr else { return }
        hear(piece, buffer.presentationTimeStamp)
    }

    enum Failure: LocalizedError {
        case microphonePermission, noMicrophone

        var errorDescription: String? {
            switch self {
            case .microphonePermission: return "Allow Glance in System Settings → Privacy & Security → Microphone."
            case .noMicrophone: return "No microphone input is available."
            }
        }
    }
}

@MainActor
final class AudioRecording {
    let source: Listener.Source
    let origin: CMTime
    let since = Date()
    let transcript: Transcript
    private let listener: Listener
    private var starting: Task<Void, Error>?
    private(set) var ended: Date?
    private(set) var finished: Task<Void, Never>?

    init(_ source: Listener.Source, origin: CMTime = CMClockGetTime(CMClockGetHostTimeClock())) {
        let transcript = Transcript()
        self.source = source
        self.origin = origin
        self.transcript = transcript
        listener = Listener { piece, timestamp in
            transcript.feed(piece, start: timestamp.isNumeric ? CMTimeMaximum(.zero, timestamp - origin) : nil)
        }
    }

    func start() -> Task<Void, Error> {
        let starting = Task { [listener, transcript, source] in
            try Task.checkCancellation()
            if source == .microphone, !(await AVCaptureDevice.requestAccess(for: .audio)) { throw Listener.Failure.microphonePermission }
            try Task.checkCancellation()
            try await transcript.start()
            try await listener.start(source)
        }
        self.starting = starting
        return starting
    }

    func stop() {
        guard finished == nil else { return }
        ended = Date()
        starting?.cancel()
        finished = Task { [starting, listener, transcript] in
            _ = try? await starting?.value
            await listener.stop()
            await transcript.finish()
        }
    }

    static func lines(_ recordings: [AudioRecording]) -> [Sound.Line] {
        Sound.lines(recordings.map { ($0.source, $0.transcript.utterances) })
    }
}

enum Sound {
    struct Line: Identifiable, Equatable {
        let id: UUID
        let source: Listener.Source
        let text: String

        init(id: UUID = UUID(), source: Listener.Source, text: String) {
            (self.id, self.source, self.text) = (id, source, text)
        }
    }

    static func lines(_ recordings: [(source: Listener.Source, utterances: [Transcript.Heard])]) -> [Line] {
        recordings.flatMap { recording in recording.utterances.map { (source: recording.source, said: $0) } }
            .sorted { $0.said.start < $1.said.start }
            .map { Line(id: $0.said.id, source: $0.source, text: $0.said.text) }
    }

    static func render(_ lines: [Line], sources: Set<Listener.Source>) -> String {
        if sources == [.computer] { return lines.map(\.text).joined(separator: " ") }
        return lines.map { "\($0.source.rawValue): \($0.text)" }.joined(separator: "\n")
    }

    /// The paragraph that goes before the question.
    static func words(_ text: String, length: TimeInterval, sources: Set<Listener.Source> = [.computer]) -> String {
        let source: String
        switch sources {
        case [.microphone]: source = "Microphone audio"
        case [.computer, .microphone]: source = "Mac and microphone audio"
        default: source = "Sound from the computer"
        }
        let head = "\(source), \(clock(length))"
        return text.isEmpty ? head + ": no speech in it." : head + ", transcribed:\n" + text
    }

    static func clock(_ t: TimeInterval) -> String { String(format: "%d:%02d", Int(t) / 60, Int(t) % 60) }
}
