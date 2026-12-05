import AppKit
import AVFoundation
import Carbon.HIToolbox
import SwiftUI

private nonisolated(unsafe) var onChord: () -> Void = {}

/// Carbon's `RegisterEventHotKey`, as opener does: no Accessibility permission, and the chord never reaches the app
/// in front.
@MainActor
func registerChord(keyCode: Int, modifiers: Int, label: String, _ action: @escaping () -> Void) {
    onChord = action
    var spec = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
    InstallEventHandler(GetEventDispatcherTarget(), { _, _, _ in
        DispatchQueue.main.async { onChord() }
        return noErr
    }, 1, &spec, nil, nil)
    var ref: EventHotKeyRef?
    let status = RegisterEventHotKey(UInt32(keyCode), UInt32(modifiers), EventHotKeyID(signature: OSType(0x474C_4E43), id: 1),
                                     GetEventDispatcherTarget(), 0, &ref)
    if status != noErr { NSLog("glance: could not register \(label) (\(status)), another app likely owns it") }
}

let args = CommandLine.arguments

if args.contains("--selftest") {
    Task { @MainActor in
        let failures = SelfCheck.run()
        let conversationPassed = await SelfCheck.conversation()
        let speechPassed = await SelfCheck.spokenQuestions()
        let passed = failures == 0 && conversationPassed && speechPassed
        print(passed ? "selftest: all passed" : "selftest: failed")
        exit(passed ? 0 : 1)
    }
    dispatchMain()
}

// `--ask <image> [question] [follow-up…]`: the same conversation as the panel, without a window.
if let i = args.firstIndex(of: "--ask"), i + 1 < args.count {
    guard let image = NSImage(contentsOfFile: args[i + 1])?.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
        print("cannot read \(args[i + 1])")
        exit(1)
    }
    Task { @MainActor in
        var questions = Array(args[(i + 2)...]), start = Date()
        var conversation: Conversation!
        @MainActor func ask(_ typed: String, _ image: Data?) {
            print("> \(typed.isEmpty ? "(nothing typed)" : typed)\n")
            conversation.send(typed, app: image == nil ? nil : "Terminal", images: image.map { [$0] } ?? [])
        }
        conversation = Conversation { event in
            switch event {
            case .progress(let activity):
                FileHandle.standardError.write(Data("\(activity)\n".utf8))
            case .text, .heardQuestion: break
            case .noQuestion: exit(0)
            case .done(let answer):
                print(answer + "\n")
                let elapsed = String(format: "%.1f s", Date().timeIntervalSince(start))
                FileHandle.standardError.write(Data("whole \(elapsed)\n".utf8))
                guard !questions.isEmpty else { exit(0) }
                start = Date()
                ask(questions.removeFirst(), nil)
            case .failed(let reason):
                FileHandle.standardError.write(Data("failed: \(reason)\n".utf8))
                exit(1)
            }
        }
        ask(questions.isEmpty ? "" : questions.removeFirst(), Screen.jpeg(image))
    }
    dispatchMain()
}

// `--listen <seconds> [--mic]`: words live on stderr as the panel shows them, then as ↵
// would send them. Never a window, never the permission prompt.
if let i = args.firstIndex(of: "--listen"), i + 1 < args.count, let seconds = Double(args[i + 1]) {
    let source: Listener.Source = args.contains("--mic") ? .microphone : .computer
    if source == .computer, !CGPreflightScreenCaptureAccess() {
        print("no Screen & System Audio Recording permission")
        exit(1)
    }
    if source == .microphone, AVCaptureDevice.authorizationStatus(for: .audio) != .authorized {
        print("no Microphone permission")
        exit(1)
    }
    Task { @MainActor in
        let recording = AudioRecording(source)
        recording.transcript.onChange = { [weak recording] in
            guard let recording else { return }
            let text = Sound.render(AudioRecording.lines([recording]), sources: [source])
            FileHandle.standardError.write(Data(String(format: "%5.1f  %@\n", Date().timeIntervalSince(recording.since), text).utf8))
        }
        do {
            try await recording.start().value
        } catch {
            recording.stop()
            await recording.finished?.value
            print("cannot listen: \(error.localizedDescription)")
            exit(1)
        }
        FileHandle.standardError.write(Data("listening with \(WhisperServer.model), ready in \(String(format: "%.1f", Date().timeIntervalSince(recording.since))) s\n".utf8))
        try? await Task.sleep(for: .seconds(seconds))
        let start = Date()
        recording.stop()
        await recording.finished?.value
        if let error = recording.transcript.error {
            print("cannot transcribe: \(error.localizedDescription)")
            exit(1)
        }
        let text = Sound.render(AudioRecording.lines([recording]), sources: [source])
        print(Sound.words(text, length: seconds, sources: [source]))
        FileHandle.standardError.write(Data(String(format: "last words settled in %.1f s\n", Date().timeIntervalSince(start)).utf8))
        exit(0)
    }
    dispatchMain()
}

// `--film <seconds> [question]`: the screen filmed that long, as the Video button films it, then asked about as ↵ asks,
// the answer printed. Never a window.
if let i = args.firstIndex(of: "--film"), i + 1 < args.count, let seconds = Double(args[i + 1]) {
    guard CGPreflightScreenCaptureAccess() else {
        print("no Screen & System Audio Recording permission")
        exit(1)
    }
    var conversation: Conversation?
    Task { @MainActor in
        let film = Film()
        film.start()
        try? await Task.sleep(for: .seconds(seconds))
        film.stop()
        let frames = film.frames
        FileHandle.standardError.write(Data("\(frames.count) frames at \(frames.map { Sound.clock($0.at) }.joined(separator: " ")), \(frames.map(\.jpeg.count).reduce(0, +) / 1024) KB\n".utf8))
        conversation = Conversation { event in
            switch event {
            case .progress, .text, .heardQuestion: break
            case .noQuestion: exit(0)
            case .done(let answer): print(answer); exit(0)
            case .failed(let why): FileHandle.standardError.write(Data("failed: \(why)\n".utf8)); exit(1)
            }
        }
        conversation?.send(i + 2 < args.count ? args[i + 2] : "", filmed: Film.words(frames, length: seconds),
                           images: frames.map(\.jpeg))
    }
    dispatchMain()
}

// `--render <png>`: the panel offscreen, on the demo's screen and conversation. Never a window.
if let i = args.firstIndex(of: "--render"), i + 1 < args.count {
    MainActor.assumeIsolated {
        _ = NSApplication.shared
        Demo.still(to: URL(fileURLWithPath: args[i + 1]), transcript: args.contains("--transcript"))
        exit(0)
    }
}

// `--render-demo <dir>`: the README's GIF as frames. Never a window.
if let i = args.firstIndex(of: "--render-demo"), i + 1 < args.count {
    MainActor.assumeIsolated {
        _ = NSApplication.shared
        Demo.render(to: URL(fileURLWithPath: args[i + 1]))
        exit(0)
    }
}

@MainActor
final class App: NSObject, NSApplicationDelegate {
    let glance = Glance()

    func applicationWillTerminate(_ note: Notification) {
        WhisperServer.shared.shutdown()
    }

    func applicationDidFinishLaunching(_ note: Notification) {
        // An agent with no window is a candidate for automatic termination; that is how it would "crash" unseen.
        ProcessInfo.processInfo.disableAutomaticTermination("hotkey listener")
        ProcessInfo.processInfo.disableSuddenTermination()
        // A second copy could not take the chord anyway: the newer one leaves.
        let me = NSRunningApplication.current
        if NSRunningApplication.runningApplications(withBundleIdentifier: Bundle.main.bundleIdentifier ?? "")
            .contains(where: { $0 != me && ($0.launchDate ?? .distantPast) <= (me.launchDate ?? .now) }) {
            NSLog("glance: already running")
            exit(0)
        }
        _ = ContextSources.blockchainMemo
        let glance = self.glance
        // opener holds ⌥⌘F and ⌥⌘T, watcher ⌘⌥K.
        registerChord(keyCode: kVK_ANSI_U, modifiers: cmdKey | optionKey, label: "⌘⌥U") { MainActor.assumeIsolated { glance.summon() } }
    }
}

let app = NSApplication.shared
let delegate = MainActor.assumeIsolated { App() }
app.delegate = delegate
app.setActivationPolicy(.accessory)
app.run()
