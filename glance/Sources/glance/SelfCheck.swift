import AppKit
import Carbon.HIToolbox
import SwiftUI

@MainActor
enum SelfCheck {
    static func run() -> Int {
        var failures = 0
        func expect<T: Equatable>(_ got: T, _ want: T, _ what: String) {
            if got == want { print("  ok    \(what)") } else {
                print("  FAIL  \(what)\n        want \(want)\n        got  \(got)")
                failures += 1
            }
        }
        func line(_ value: String) -> Data { Data(value.utf8) }

        let codexResponse = """
        {"type":"item.completed","item":{"type":"agent_message","text":"Earlier message"}}
        {"type":"item.completed","item":{"type":"agent_message","text":"Final response"}}
        {"type":"turn.completed"}
        """
        expect(try? Codex.answer(in: line(codexResponse)), "Final response", "uses the completed Codex answer")
        expect(try? Codex.answer(in: Data(#"{"type":"turn.failed"}"#.utf8)), nil, "rejects a failed Codex turn")
        expect(ContextSources.paths(in: "scan ce dossier: ~/projects/ledger puis `~/my notes`"),
               ["~/projects/ledger", "~/my notes"], "finds explicit project paths with or without quotes")
        expect(ContextSources.chat(in: "scan la discussion Projet Ledger dans onetext"), "Projet Ledger",
               "finds the named One Text conversation in French")
        expect(ContextSources.chat(in: "Read the Developers thread in One Text"), "Developers",
               "finds the named One Text conversation in English")
        expect(ContextSources.chat(in: "I use One Text"), nil, "a mention of One Text does not read a conversation")
        expect(Conversation.question("", app: "Safari"), "In front: Safari.\n\n(Nothing typed: help with what is on the screen.)",
               "nothing typed asks for help with the screen, naming the app")
        expect(Conversation.question("why?", app: nil), "why?", "a follow-up without a screen is the words alone")
        expect(Conversation.question("", app: "Zoom", heard: "Sound from the computer, 0:12, transcribed:\nAny questions?"),
               "In front: Zoom.\n\nSound from the computer, 0:12, transcribed:\nAny questions?\n\n(Nothing typed: help with what was heard.)",
               "nothing typed after listening asks for help with what was heard, after the app")
        expect(Conversation.question("", app: "Safari", filmed: "The screen, filmed for 0:04: …"),
               "In front: Safari.\n\nThe screen, filmed for 0:04: …\n\n(Nothing typed: help with what the screen showed.)",
               "nothing typed after filming asks for help with what the screen showed")
        let film = Film()
        for t in 0...Film.most { film.add(Film.Frame(at: Double(t), jpeg: Data())) }
        expect(film.frames.map(\.at), [0, 2, 4, 6, 8, 10, 12, 14, 16], "past 16 frames every other one goes")
        expect(Film.words(Array(film.frames.prefix(2)), length: 4.2), "The screen, filmed for 0:04: the 2 images above, oldest first, taken at 0:00, 0:02.",
               "the frames are told with their times")
        expect(Sound.clock(75.9), "1:15", "a length reads as minutes and seconds")

        expect(Sound.words("", length: 3), "Sound from the computer, 0:03: no speech in it.", "nothing said says so")
        typealias H = Transcript.Heard
        let call = [H(start: 1, end: 4, text: "Any questions?"),
                    H(start: 6, end: 7, text: "Thank you.")]
        let mic = [H(start: 2, end: 5, text: "Oui, une question.")]
        let bothSources: Set<Listener.Source> = [.computer, .microphone]
        let callLines = Sound.lines([(.computer, call), (.microphone, mic)])
        expect(callLines.map(\.source), [.computer, .microphone, .computer], "each chat line retains its audio source")
        expect(Sound.render(callLines, sources: bothSources), "Mac: Any questions?\nMicrophone: Oui, une question.\nMac: Thank you.",
               "keeps both sources in order when they speak over each other")
        expect(Sound.render(Sound.lines([(.computer, call)]), sources: [.computer]), "Any questions? Thank you.",
               "keeps Mac audio when the microphone is off")
        expect(Sound.words(Sound.render(Sound.lines([(.microphone, mic)]), sources: [.microphone]), length: 5, sources: [.microphone]),
               "Microphone audio, 0:05, transcribed:\nMicrophone: Oui, une question.", "sends microphone audio on its own")
        expect(Sound.lines([(.computer, [call[0]]), (.microphone, mic), (.computer, [call[1]])]), callLines,
               "restarting Mac audio keeps the earlier segment")
        let response = line(#"{"segments":[{"start":0.2,"end":2,"text":" Bonjour, code review. "}]}"#)
        let chunks = try? WhisperServer.segments(response, offset: 4)
        expect(chunks?.map(\.text), ["Bonjour, code review."], "keeps mixed-language text")
        expect(chunks?.flatMap { [$0.start, $0.end] }, [4.2, 6], "offsets the transcribed segment's time")

        var audio = WhisperAudio()
        let silence = [Int16](repeating: 0, count: Listener.rate)
        silence.withUnsafeBufferPointer { audio.append($0, at: 0) }
        expect(audio.next(finishing: false) == nil, true, "skips silent input")
        let voice = [Int16](repeating: 1000, count: Listener.rate * 2)
        voice.withUnsafeBufferPointer { audio.append($0, at: 1) }
        let preview = audio.next(finishing: false)
        expect(preview?.start, 1, "keeps the first spoken sample's capture time")
        expect(preview?.final, false, "previews ongoing speech")
        expect(preview?.wave.prefix(4), line("RIFF"), "wraps audio in a WAV container")
        expect(audio.next(finishing: false) == nil, true, "waits for new samples before revising a preview")
        silence.withUnsafeBufferPointer { audio.append($0, at: 3) }
        let settled = audio.next(finishing: false)
        expect(settled?.final, true, "settles speech at a pause")
        expect(settled?.pcm.count, (voice.count + silence.count) * 2, "keeps the previewed audio for the final decode")
        voice.withUnsafeBufferPointer { audio.append($0, at: 4) }
        expect(audio.next(finishing: true)?.start, 4, "flushes the last chunk when capture stops")
        expect(audio.next(finishing: true) == nil, true, "flushes each chunk once")

        let air = Glance.frame(screen: CGRect(x: 0, y: 0, width: 1512, height: 982), visible: CGRect(x: 0, y: 0, width: 1512, height: 949))
        expect([air.minX, air.minY, air.width, air.height], [991, 607, 514, 335], "the panel is the screen's shape, at its top right")
        let corner = Glance.frame(screen: CGRect(x: 0, y: 0, width: 1512, height: 982), visible: CGRect(x: 0, y: 0, width: 1512, height: 949),
                                  left: true, bottom: true)
        expect([corner.minX, corner.minY], [7, 7], "⌃← and ⌃↓ put it in the bottom left corner")
        let resized = Glance.frame(screen: CGRect(x: 0, y: 0, width: 1512, height: 982), visible: CGRect(x: 0, y: 0, width: 1512, height: 949),
                                   left: true, bottom: true, size: CGSize(width: 720, height: 480))
        expect(resized, CGRect(x: 7, y: 7, width: 722, height: 482), "moving to a corner keeps the resized panel's dimensions")
        expect(Glance.shortcutAction(visible: false, key: false), .focus, "the shortcut shows a hidden panel")
        expect(Glance.shortcutAction(visible: true, key: false), .focus, "the shortcut focuses an unfocused panel")
        expect(Glance.shortcutAction(visible: true, key: true), .minimize, "the shortcut minimizes a focused panel")
        let retina = Screen.fit(2940, 1912)
        expect([retina.width, retina.height], [1920, 1249], "a Retina screen comes down to 1920 on its long edge")
        let small = Screen.fit(1280, 800)
        expect([small.width, small.height], [1280, 800], "a smaller one stays as it is")
        let jpeg = Screen.jpeg(NSImage(size: NSSize(width: 3000, height: 1000), flipped: false) { r in
            NSColor.white.setFill(); r.fill(); return true
        }.cgImage(forProposedRect: nil, context: nil, hints: nil)!)
        let back = NSBitmapImageRep(data: jpeg)
        expect([back?.pixelsWide ?? 0, back?.pixelsHigh ?? 0], [1920, 640], "the JPEG sent has the size it was fitted to")

        typealias B = Markdown.Block
        expect(Markdown.blocks("Fix:\n\n```python\nx = 1\n```\n\nThen run it."), [B.text("Fix:"), .code("x = 1"), .text("Then run it.")],
               "fenced code apart from the prose")
        expect(Markdown.blocks("Fix:\n```\ny = 2"), [B.text("Fix:"), .code("y = 2")], "a fence still streaming is code so far")
        expect(Markdown.blocks(""), [], "nothing is no block")
        expect(Markdown.code(in: "Send this:\n```\nSalut, je regarde ça.\n```"), "Salut, je regarde ça.", "⌘C takes the code block")
        expect(String(Markdown.inline("- one\n  * two").characters), "• one\n  • two", "list marks become bullets")
        expect(String(Markdown.inline("a **b** `c`").characters), "a b c", "inline marks are styles, not characters")

        let glance = Glance()
        func press(_ code: Int, _ chars: String, _ flags: NSEvent.ModifierFlags = []) -> Bool {
            glance.key(NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0, windowNumber: 0, context: nil,
                                         characters: chars, charactersIgnoringModifiers: chars, isARepeat: false, keyCode: UInt16(code))!)
        }
        for c in "pourquoi ça" { _ = press(kVK_ANSI_A, String(c)) }
        expect(glance.draft, "pourquoi ça", "letters, accents and spaces type")
        _ = press(kVK_ANSI_E, "é", .option)
        expect(glance.draft, "pourquoi çaé", "⌥E types é (his layout)")
        _ = press(kVK_Delete, "\u{7F}")
        expect(glance.draft, "pourquoi ça", "⌫ takes a letter")
        _ = press(kVK_Delete, "\u{7F}", .option)
        expect(glance.draft, "pourquoi ", "⌥⌫ takes a word")
        _ = press(kVK_Delete, "\u{7F}", .command)
        expect(glance.draft, "", "⌘⌫ takes them all")
        expect(press(kVK_ANSI_Q, "q", .command), false, "other ⌘ chords are not typed")
        expect(press(kVK_LeftArrow, "\u{F702}"), false, "arrows are not typed")
        expect(Glance.dropWord("fix it  "), "fix ", "⌥⌫ over trailing spaces")

        glance.turns = [Glance.Turn(question: "", withScreen: true)]
        glance.receive(.text("`trades` "))
        glance.receive(.text("is empty."))
        expect(glance.turns[0].answer, "`trades` is empty.", "the answer streams in")
        expect(glance.answering, true, "and it is still answering")
        glance.receive(.done("`trades` is empty."))
        expect(glance.answering, false, "a result ends it")
        glance.turns.append(Glance.Turn(question: "and?", withScreen: false))
        glance.receive(.failed("claude stopped before answering"))
        expect(glance.turns[1].error, "claude stopped before answering", "a failure shows under its question")
        glance.receive(.failed("claude is not installed"))
        expect(glance.note, "claude is not installed", "one with no question waiting shows as a note")

        // In a window never shown, dark as his Mac is: the glass keeps the backdrop it blurs. A render cannot tell, it
        // draws the glass from a picture; the light text once turned the material light, which names its layer otherwise.
        let window = glance.makePanel()
        window.appearance = NSAppearance(named: .darkAqua)
        expect(window.styleMask.contains(.resizable), true, "the floating panel supports native resizing")
        window.setContentSize(NSSize(width: 700, height: 300))
        window.displayIfNeeded()
        func glass(_ v: NSView) -> Glass? { (v as? Glass) ?? v.subviews.lazy.compactMap(glass).first }
        expect(glass(window.contentView!)?.bounds.size, CGSize(width: 698, height: 298), "the panel's view fills its frame")
        window.setContentSize(NSSize(width: 820, height: 440))
        window.displayIfNeeded()
        let shown = glass(window.contentView!)
        expect(shown?.bounds.size, CGSize(width: 818, height: 438), "the panel's view grows with its frame")
        // Unshown, the material builds its layers only when asked to draw.
        shown?.display()
        let layers = shown?.layer?.sublayers?.flatMap { $0.sublayers ?? [] } ?? []
        // A material with no backdrop layer leaves nothing to check (the release's runner, a VM, found no visible one).
        if layers.contains(where: { $0.name?.lowercased() == "backdrop" }) {
            expect(layers.first { !$0.isHidden }.map { ($0.filters ?? []).compactMap { ($0 as? NSObject)?.value(forKey: "name") as? String } },
                   ["sdrNormalize", "cssBlur", "colorMatrix"], "the panel's glass blurs what is behind it")
        } else {
            print("  skip  the panel's glass: this Mac's material has no backdrop (\(layers.compactMap(\.name)))")
        }
        for (name, passed) in transcriptScrollChecks(glance, in: window) { expect(passed, true, name) }
        expect(replyPassages(glance), true, "places a delayed reply under the exact heard line in both live and saved transcripts")

        return failures
    }

    private static func replyPassages(_ glance: Glance) -> Bool {
        let first = Sound.Line(source: .computer, text: "Can we review this?")
        let repeated = Sound.Line(source: .computer, text: first.text)
        let next = Sound.Line(source: .microphone, text: "I have one more question.")
        glance.turns = []
        glance.live = [first, repeated, next]
        glance.receive(.heardQuestion(repeated.text, lineID: repeated.id))
        glance.receive(.done("Yes, today."))
        guard let turn = glance.turns.first, let id = turn.replyTo else { return false }
        let livePassages = TranscriptView(lines: glance.live, replies: [id: [turn]]).passages
        let saved = Glance.Turn(question: "Summarize", withScreen: false, transcript: glance.live, done: true)
        let savedPassages = TranscriptView(lines: saved.transcript, replies: [id: [turn]]).passages
        return id == repeated.id && livePassages.map(\.lines) == [[first, repeated], [next]]
            && livePassages.map(\.replies) == [[turn], []]
            && savedPassages.map(\.replies) == livePassages.map(\.replies)
    }

    private static func transcriptScrollChecks(_ glance: Glance, in window: NSWindow) -> [(String, Bool)] {
        func scroller(in view: NSView) -> NSScrollView? {
            (view as? NSScrollView) ?? view.subviews.lazy.compactMap { scroller(in: $0) }.first
        }
        func settle() {
            let layoutTime: TimeInterval = 0.1
            window.displayIfNeeded()
            RunLoop.main.run(until: Date().addingTimeInterval(layoutTime))
            window.contentView?.layoutSubtreeIfNeeded()
        }
        func wheel(_ distance: Int32, in view: NSScrollView) {
            guard let cgEvent = CGEvent(scrollWheelEvent2Source: nil, units: .pixel, wheelCount: 1, wheel1: distance, wheel2: 0, wheel3: 0),
                  let event = NSEvent(cgEvent: cgEvent) else { return }
            view.scrollWheel(with: event)
            settle()
        }

        glance.note = nil
        glance.turns = []
        settle()
        let historySize = 24
        let text = "A line in the live transcript."
        glance.live = (0..<historySize).map { _ in Sound.Line(source: .computer, text: text) }
        settle()
        guard let scroll = window.contentView.flatMap({ scroller(in: $0) }), let document = scroll.documentView else {
            return [("the transcript has a native scroll view", false)]
        }
        let tolerance: CGFloat = 2
        let viewport = scroll.contentView
        let startsAtBottom = abs(document.frame.height - viewport.bounds.maxY) < tolerance && viewport.bounds.minY > 0
        wheel(180, in: scroll)
        let historyOffset = viewport.bounds.minY
        let scrolledUp = viewport.bounds.maxY < document.frame.height - tolerance
        glance.live.append(Sound.Line(source: .computer, text: text))
        settle()
        let staysInHistory = abs(viewport.bounds.minY - historyOffset) < tolerance
        wheel(-500, in: scroll)
        glance.live.append(Sound.Line(source: .computer, text: text))
        settle()
        let followsAgain = abs(document.frame.height - viewport.bounds.maxY) < tolerance
        let liveHeight = document.frame.height
        glance.turns = [.init(question: "Summarize this.", withScreen: false, withSound: true, transcript: glance.live,
                              answer: "Here is the summary.", done: true)]
        glance.live = []
        settle()
        let keepsFullTranscript = document.frame.height >= liveHeight
        return [("live transcription opens at the latest line", startsAtBottom),
                ("a wheel event scrolls up through live transcription", scrolledUp),
                ("new speech preserves the scroll position while reading history", staysInHistory),
                ("scrolling back to the latest line resumes following speech", followsAgain),
                ("sending a question keeps the entire transcript in the scroll view", keepsFullTranscript)]
    }

    static func conversation() async -> Bool {
        var requests: [Codex.Request] = []
        var completion: CheckedContinuation<String?, Never>?
        let conversation = Conversation(run: { request in
            requests.append(request)
            switch request.role {
            case .transcript: return #"{"notes":"analysis token","question":"","reply":{"answer":"","lookup":"","scope":"none"}}"#
            case .webResearch: return "public citation"
            case .sourceResearch: return "source citation"
            case .chat:
                if request.text.contains("research: now") && !request.text.contains("public citation") {
                    return #"{"answer":"","lookup":"public question","scope":"web"}"#
                }
                return #"{"answer":"answer token","lookup":"","scope":"none"}"#
            }
        }, load: { typed in
            switch typed {
            case "scan folder": return [ContextSource(name: "Files", content: "repository token")]
            case "scan discussion": return [ContextSource(name: "One Text", content: "discussion token")]
            default: return []
            }
        }, loadPinned: { [] }, onEvent: { event in
            switch event {
            case .progress, .text, .heardQuestion: break
            case .done(let answer): completion?.resume(returning: answer)
            case .failed, .noQuestion: completion?.resume(returning: nil)
            }
        })
        func ask(_ typed: String, heard: String? = nil, images: [Data] = []) async -> String? {
            await withCheckedContinuation { continuation in
                completion = continuation
                conversation.send(typed, heard: heard, images: images)
            }
        }
        let image = Data([1])
        _ = await ask("scan folder", images: [image])
        _ = await ask("scan discussion")
        let answer = await ask("research: now", heard: "transcript token")
        let shared = requests.filter { $0.role != .webResearch }.suffix(3).allSatisfy {
            ["repository token", "discussion token", "transcript token"].allSatisfy($0.text.contains)
        }
        let passed = requests.map(\.role) == [.chat, .chat, .transcript, .chat, .webResearch, .chat] && shared
            && requests[3].text.contains("analysis token") && requests[4].text == "public question"
            && requests[5].text.contains("public citation") && requests[5].images == [image] && answer == "answer token"
        print(passed ? "  ok    both assistants share sources and use one research result"
                     : "  FAIL  both assistants share sources and use one research result")
        return passed
    }

    static func spokenQuestions() async -> Bool {
        var requests: [Codex.Request] = []
        var events: [Conversation.Event] = []
        let question = Sound.Line(source: .computer, text: "Who checks the block")
        let sources = [ContextSource(name: "Project files", content: "repository marker"),
                       ContextSource(name: "Discord chat", content: "Discord marker")]
        let seenEvents = await withCheckedContinuation { (complete: CheckedContinuation<[Conversation.Event], Never>) in
            var conversation: Conversation!
            conversation = Conversation(run: { request in
                requests.append(request)
                if requests.count == 1 {
                    return #"{"notes":"A statement.","question":"","reply":{"answer":"","lookup":"","scope":"none"}}"#
                }
                return #"{"notes":"A question.","question":"Who checks the block?","reply":{"answer":"The validator checks it.","lookup":"","scope":"none"}}"#
            }, loadPinned: { sources }, onEvent: { event in
                events.append(event)
                switch event {
                case .done, .failed, .noQuestion:
                    conversation?.stop()
                    conversation = nil
                    complete.resume(returning: events)
                default: break
                }
            })
            conversation.hear(Sound.Line(source: .computer, text: "The proposer sends the block."))
            conversation.hear(question)
        }
        let passed = requests.map(\.role) == [.transcript, .transcript]
            && seenEvents == [.heardQuestion("Who checks the block?", lineID: question.id), .done("The validator checks it.")]
            && requests.allSatisfy { $0.text.contains("repository marker") && $0.text.contains("Discord marker") }
            && requests.last?.text.contains("The proposer sends the block.") == true
            && requests.last?.instructions.contains("in one sentence") == true
        print(passed ? "  ok    answers a spoken question briefly in one request and stays quiet for a statement"
                     : "  FAIL  answers a spoken question briefly in one request and stays quiet for a statement")
        return passed
    }
}
