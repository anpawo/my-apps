import AVFoundation
import Foundation

final class Transcript: @unchecked Sendable {
    private static let pollInterval = Duration.milliseconds(150)

    struct Heard: Decodable {
        let id = UUID()
        var start: Double
        var end: Double
        var text: String

        private enum CodingKeys: String, CodingKey { case start, end, text }
    }

    @MainActor var onChange: () -> Void = {}
    @MainActor var onSettled: ([Heard]) -> Void = { _ in }
    @MainActor private(set) var error: Error?
    @MainActor private var settled: [Heard] = []
    @MainActor private var live: [Heard] = []
    @MainActor private var worker: Task<Void, Never>?
    private let lock = NSLock()
    private var audio = WhisperAudio()
    private var converter: AVAudioConverter?
    private var finished = false

    @MainActor var utterances: [Heard] { settled + live }

    @MainActor
    func start() async throws {
        try await WhisperServer.shared.acquire()
        worker = Task.detached { [self] in
            await decode()
            await WhisperServer.shared.release()
        }
    }

    // Only the listener queue touches the converter, and stops before finish.
    func feed(_ piece: AVAudioPCMBuffer, start: CMTime?) {
        if converter?.inputFormat != piece.format {
            let format = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: Double(Listener.rate), channels: 1, interleaved: true)!
            converter = AVAudioConverter(from: piece.format, to: format)
        }
        guard let converter else { return }
        let frames = Double(piece.frameLength) * converter.outputFormat.sampleRate / piece.format.sampleRate
        let capacity = AVAudioFrameCount(frames.rounded(.up)) + converter.primeInfo.trailingFrames
        guard let out = AVAudioPCMBuffer(pcmFormat: converter.outputFormat, frameCapacity: capacity) else { return }
        var provided = false
        let status = converter.convert(to: out, error: nil) { _, status in
            defer { provided = true }
            status.pointee = provided ? .noDataNow : .haveData
            return provided ? nil : piece
        }
        guard status != .error, out.frameLength > 0, let samples = out.int16ChannelData?[0] else { return }
        lock.withLock {
            audio.append(UnsafeBufferPointer(start: samples, count: Int(out.frameLength)), at: start?.seconds)
        }
    }

    @MainActor
    func finish() async {
        lock.withLock { finished = true }
        await worker?.value
        worker = nil
    }

    private func decode() async {
        while true {
            let (chunk, done) = lock.withLock { (audio.next(finishing: finished), finished) }
            guard let chunk else {
                if done { return }
                try? await Task.sleep(for: Self.pollInterval)
                continue
            }
            do {
                let heard = try await WhisperServer.shared.transcribe(chunk)
                await update(heard, final: chunk.final)
            } catch {
                await fail(error)
                return
            }
        }
    }

    @MainActor
    private func update(_ heard: [Heard], final: Bool) {
        if final { settled += heard }
        live = final ? [] : heard
        onChange()
        if final, !heard.isEmpty { onSettled(heard) }
    }

    @MainActor
    private func fail(_ error: Error) {
        self.error = error
        onChange()
    }
}

struct WhisperAudio {
    struct Chunk {
        var pcm: Data
        var start: Double
        var final: Bool

        var wave: Data {
            let bytes = UInt32(pcm.count)
            let rate = UInt32(Listener.rate)
            var wav = Data("RIFF".utf8)
            func append<T: FixedWidthInteger>(_ value: T) {
                withUnsafeBytes(of: value.littleEndian) { wav.append(contentsOf: $0) }
            }
            append(36 + bytes)
            wav.append(contentsOf: "WAVEfmt ".utf8)
            append(UInt32(16))
            append(UInt16(1))
            append(UInt16(1))
            append(rate)
            append(rate * 2)
            append(UInt16(2))
            append(UInt16(16))
            wav.append(contentsOf: "data".utf8)
            append(bytes)
            wav.append(pcm)
            return wav
        }
    }

    private static let pauseBytes = Listener.rate * 2 * 6 / 10
    private static let previewBytes = Listener.rate * 2 * 12 / 10
    private static let maximumBytes = Listener.rate * 2 * 9
    private static let voiceRMS = 64.0

    private var ready: [Chunk] = []
    private var pending = Data()
    private var start = 0.0
    private var end = 0.0
    private var lastVoice = 0
    private var previewed = 0

    mutating func append(_ samples: UnsafeBufferPointer<Int16>, at time: Double?) {
        guard !samples.isEmpty else { return }
        let at = time ?? end
        end = at + Double(samples.count) / Double(Listener.rate)
        let power = samples.reduce(0.0) { $0 + Double($1) * Double($1) }
        let voiced = power >= Double(samples.count) * Self.voiceRMS * Self.voiceRMS
        guard voiced || !pending.isEmpty else { return }
        if pending.isEmpty { start = at }
        pending.append(UnsafeRawBufferPointer(samples).bindMemory(to: UInt8.self))
        if voiced { lastVoice = pending.count }
        if pending.count - lastVoice >= Self.pauseBytes || pending.count >= Self.maximumBytes { seal() }
    }

    mutating func next(finishing: Bool) -> Chunk? {
        if finishing { seal() }
        if !ready.isEmpty { return ready.removeFirst() }
        guard pending.count - previewed >= Self.previewBytes else { return nil }
        previewed = pending.count
        return Chunk(pcm: pending, start: start, final: false)
    }

    private mutating func seal() {
        guard !pending.isEmpty else { return }
        ready.append(Chunk(pcm: pending, start: start, final: true))
        (pending, lastVoice, previewed) = (Data(), 0, 0)
    }
}

final class WhisperServer: @unchecked Sendable {
    static let shared = WhisperServer()
    static let model = "ggml-large-v3-q5_0.bin"
    private static let voiceModel = "ggml-silero-v5.1.2.bin"
    private static let startupTimeout = Duration.seconds(15)
    private static let startupPollInterval: TimeInterval = 0.05
    private static let inferenceTimeout = 30
    private static let liveContextFrames = 512

    private let queue = DispatchQueue(label: "com.mr.glance.whisper")
    private var server: Process?
    private var lifetime: Pipe?
    private var directory: URL?
    private var users = 0

    func acquire() async throws {
        try await perform {
            if self.server?.isRunning != true { try self.start() }
            self.users += 1
        }
    }

    func release() async {
        await withCheckedContinuation { continuation in
            queue.async {
                self.users -= 1
                if self.users == 0 { self.stop() }
                continuation.resume()
            }
        }
    }

    func shutdown() { queue.sync { stop() } }

    func transcribe(_ chunk: WhisperAudio.Chunk) async throws -> [Transcript.Heard] {
        try await perform {
            guard self.server?.isRunning == true, let directory = self.directory else { throw Failure.unavailable }
            let json = try Self.request(chunk, socket: directory.appendingPathComponent("model.sock").path)
            return try Self.segments(json, offset: chunk.start)
        }
    }

    private func perform<T>(_ action: @escaping () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            queue.async { continuation.resume(with: Result(catching: action)) }
        }
    }

    private func start() throws {
        stop()
        let files = FileManager.default
        guard let executable = ["/opt/homebrew/bin/whisper-server", "/usr/local/bin/whisper-server"]
            .first(where: files.isExecutableFile(atPath:)) else { throw Failure.missingServer }
        let models = files.homeDirectoryForCurrentUser.appendingPathComponent(".local/share/whisper", isDirectory: true)
        let model = models.appendingPathComponent(Self.model).path
        let voiceModel = models.appendingPathComponent(Self.voiceModel).path
        guard files.isReadableFile(atPath: model) else { throw Failure.missingModel }
        guard files.isReadableFile(atPath: voiceModel) else { throw Failure.missingVoiceModel }
        // Keep the address short enough for macOS sockaddr_un and accessible only to this user.
        let dir = URL(fileURLWithPath: "/tmp/glance-whisper-\(UUID().uuidString)", isDirectory: true)
        try files.createDirectory(at: dir, withIntermediateDirectories: false, attributes: [.posixPermissions: 0o700])
        directory = dir
        let socket = dir.appendingPathComponent("model.sock").path
        do {
            let process = try launch(executable, model: model, voiceModel: voiceModel, socket: socket)
            let deadline = ContinuousClock.now + Self.startupTimeout
            while process.isRunning && ContinuousClock.now < deadline {
                if files.fileExists(atPath: socket) { return }
                Thread.sleep(forTimeInterval: Self.startupPollInterval)
            }
            throw Failure.unavailable
        } catch {
            stop()
            throw error
        }
    }

    private func launch(_ executable: String, model: String, voiceModel: String, socket: String) throws -> Process {
        let process = Process(), lifetime = Pipe()
        process.executableURL = URL(fileURLWithPath: "/bin/sh")
        // EOF also stops the server if Glance exits without running its termination handler.
        process.arguments = ["-c", """
            socket=$1
            shift
            exec 3<&0
            "$@" </dev/null 3<&- &
            worker=$!
            trap 'kill "$worker" 2>/dev/null' TERM INT HUP
            ( IFS= read -r unused <&3; kill "$worker" 2>/dev/null ) &
            monitor=$!
            exec 3<&-
            wait "$worker"
            status=$?
            kill "$monitor" 2>/dev/null
            wait "$monitor" 2>/dev/null
            /bin/rm -f "$socket"
            /bin/rmdir "${socket%/*}" 2>/dev/null
            exit "$status"
            """, "glance-whisper", socket, executable, "--host", socket, "-m", model, "-l", "fr", "-t", "4",
            "--no-fallback", "--suppress-nst", "--no-language-probabilities", "--vad", "--vad-model", voiceModel]
        process.standardInput = lifetime
        process.standardOutput = FileHandle.nullDevice
        process.standardError = FileHandle.nullDevice
        try process.run()
        (server, self.lifetime) = (process, lifetime)
        return process
    }

    private func stop() {
        try? lifetime?.fileHandleForWriting.close()
        server?.waitUntilExit()
        if let directory { try? FileManager.default.removeItem(at: directory) }
        (server, lifetime, directory) = (nil, nil, nil)
    }

    private static func request(_ chunk: WhisperAudio.Chunk, socket: String) throws -> Data {
        // 512 encoder frames cover the live window; settled text runs with the model's full context.
        let audioContext = chunk.final ? 0 : liveContextFrames
        let curl = Process()
        let input = Pipe(), output = Pipe()
        curl.executableURL = URL(fileURLWithPath: "/usr/bin/curl")
        curl.arguments = ["--disable", "--noproxy", "*", "--unix-socket", socket, "--fail", "--silent", "--max-time", String(inferenceTimeout),
                          "--form", "file=@-;filename=audio.wav;type=audio/wav", "--form", "response_format=verbose_json",
                          "--form", "audio_ctx=\(audioContext)", "http://localhost/inference"]
        curl.standardInput = input
        curl.standardOutput = output
        curl.standardError = FileHandle.nullDevice
        try curl.run()
        let writer = input.fileHandleForWriting
        _ = fcntl(writer.fileDescriptor, F_SETNOSIGPIPE, 1)
        do {
            try writer.write(contentsOf: chunk.wave)
        } catch {
            try? writer.close()
            curl.waitUntilExit()
            throw Failure.inference
        }
        try? writer.close()
        let json = output.fileHandleForReading.readDataToEndOfFile()
        curl.waitUntilExit()
        guard curl.terminationStatus == 0 else { throw Failure.inference }
        return json
    }

    static func segments(_ json: Data, offset: Double) throws -> [Transcript.Heard] {
        struct Response: Decodable { let segments: [Transcript.Heard] }
        let response = try JSONDecoder().decode(Response.self, from: json)
        return response.segments.compactMap { segment in
            let text = segment.text.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !text.isEmpty else { return nil }
            return Transcript.Heard(start: offset + segment.start, end: offset + segment.end, text: text)
        }
    }

    enum Failure: LocalizedError {
        case missingServer, missingModel, missingVoiceModel, unavailable, inference

        var errorDescription: String? {
            switch self {
            case .missingServer: return "Whisper is missing. Install it with brew install whisper-cpp."
            case .missingModel: return "Whisper needs \(WhisperServer.model) in ~/.local/share/whisper/."
            case .missingVoiceModel: return "Whisper needs \(WhisperServer.voiceModel) in ~/.local/share/whisper/ to detect speech."
            case .unavailable: return "The local Whisper server could not start or stopped unexpectedly."
            case .inference: return "The local Whisper transcription failed."
            }
        }
    }
}
