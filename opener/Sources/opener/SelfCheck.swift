import AppKit
import Carbon.HIToolbox

/// `opener --selftest`: the ranking and the keys, on made-up apps. Runs headless, before every install.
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

        let names = ["Firefox", "FaceTime", "Finder", "Visual Studio Code", "Terminal", "Activity Monitor",
                     "System Settings", "Élève"]
        let apps = names.map { AppEntry(path: "/x/\($0).app", name: $0) }
        func top(_ query: String, _ uses: [String: Int] = [:]) -> [String] {
            Rank.matches(query, in: apps, uses: uses).map(\.name)
        }
        expect(top("fi"), ["Finder", "Firefox", "FaceTime"], "the start of the name, the shorter first, then letters in order")
        expect(top("fi", ["/x/Firefox.app": 3]).first, "Firefox", "the one opened most often first")
        expect(top("vsc").first, "Visual Studio Code", "initials")
        expect(top("mon").first, "Activity Monitor", "the start of a word")
        expect(top("ff"), ["Firefox"], "letters in order")
        expect(top("ELEVE"), ["Élève"], "neither accents nor case count")
        expect(top("zzz"), [], "no match, no row")
        expect(top("  "), [], "nothing typed, nothing shown")

        let vcx = vcxWindow()
        expect([vcx.executableURL?.path, vcx.currentDirectoryURL?.path] + (vcx.arguments ?? []),
               [NSHomeDirectory() + "/.local/bin/vcx", "/", "--focus"], "⌥⌘J opens a VCX window through the vcx command, in /")

        _ = NSApplication.shared
        let opener = Opener()
        opener.apps = apps
        @discardableResult
        func press(_ code: Int, _ chars: String, _ flags: NSEvent.ModifierFlags = []) -> Bool {
            let event = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: flags, timestamp: 0,
                                         windowNumber: 0, context: nil, characters: chars,
                                         charactersIgnoringModifiers: chars, isARepeat: false, keyCode: UInt16(code))!
            return opener.key(event)
        }
        press(kVK_ANSI_T, "t")
        press(kVK_ANSI_E, "e")
        expect(opener.query, "te", "letters type")
        expect(opener.results.first?.name, "Terminal", "and the list follows")
        press(kVK_DownArrow, "\u{F701}")
        expect(opener.index, 1, "↓ moves down")
        press(kVK_UpArrow, "\u{F700}")
        press(kVK_UpArrow, "\u{F700}")
        expect(opener.index, opener.results.count - 1, "↑ from the top wraps to the bottom")
        press(kVK_Delete, "\u{7F}")
        expect(opener.query, "t", "⌫ takes a letter")
        press(kVK_Delete, "\u{7F}", .command)
        expect(opener.query, "", "⌘⌫ takes them all")
        expect(press(kVK_ANSI_Q, "q", .command), false, "a ⌘ chord is not typed")
        expect(press(kVK_F5, "\u{F708}"), false, "nor a function key")
        expect(Catalog.apps().contains { $0.name == "Finder" }, true, "Finder is listed")
        expect(Catalog.apps().contains { $0.name == "Opener" }, false, "Opener does not list itself")
        expect(Catalog.apps().last, Trash.entry, "the Trash is listed among the apps")

        let fm = FileManager.default
        let root = fm.temporaryDirectory.appendingPathComponent("opener-selftest-\(ProcessInfo.processInfo.processIdentifier)")
        let bin = root.appendingPathComponent(".Trash")
        defer { try? fm.removeItem(at: root) }
        try? fm.createDirectory(at: bin, withIntermediateDirectories: true)
        let trashedName = "a 12.00.01.txt"
        let store = Data("Bud1".utf8) + Trash.record(trashedName) + Data("ptbLustr".utf8) + Trash.record("was/here/")
            + Trash.record(trashedName) + Data("ptbNustr".utf8) + Trash.record("a.txt")
        try? store.write(to: bin.appendingPathComponent(Trash.storeName))
        let trashedPath = bin.appendingPathComponent(trashedName).path
        fm.createFile(atPath: trashedPath, contents: Data("x".utf8))
        fm.createFile(atPath: bin.appendingPathComponent("stray").path, contents: nil)
        expect(Trash.origin(of: trashedName, in: store), "was/here/a.txt", "where an item came from is read in the Trash's .DS_Store")
        expect(Trash.origin(of: "stray", in: store), nil, "no record, no origin")
        expect(Trash.items(in: bin)?.map(\.name).sorted(), [trashedName, "stray"], "the Trash lists its items, not its .DS_Store")
        expect(Trash.items(in: root.appendingPathComponent("missing")) == nil, true, "a Trash that cannot be read is not an empty one")
        let home = root.appendingPathComponent("was/here/a.txt").path
        expect(try? Trash.putBack(trashedPath, root: root.path), home, "an item is put back where it came from")
        expect([fm.fileExists(atPath: home), fm.fileExists(atPath: trashedPath)], [true, false], "and leaves the Trash")
        fm.createFile(atPath: trashedPath, contents: nil)
        var refusal: Trash.Failure?
        do { _ = try Trash.putBack(trashedPath, root: root.path) } catch { refusal = error as? Trash.Failure }
        expect(refusal, .taken(home), "nothing is put back over a file already there")
        expect([Trash.delete([AppEntry(path: trashedPath, name: trashedName)]), fm.fileExists(atPath: trashedPath) ? 1 : 0], [0, 0],
               "emptying deletes for good")

        opener.showTrash([AppEntry(path: "/t/one", name: "one"), AppEntry(path: "/t/two", name: "two")])
        expect(opener.results.map(\.name), ["one", "two"], "the Trash entry lists what the Trash holds, as given")
        expect(opener.note, "2 items · ↵ puts back · ⇧⌘⌫ empties", "with its keys under the list")
        press(kVK_Delete, "\u{7F}", [.command, .shift])
        expect([opener.emptyArmed, opener.trashed?.count == 2], [true, true], "⇧⌘⌫ once only asks")
        press(kVK_ANSI_T, "t")
        expect([opener.emptyArmed, opener.results.map(\.name) == ["two"]], [false, true], "typing filters the Trash and calls the emptying off")
        opener.showTrash(nil)
        expect(opener.note, "Opener needs Full Disk Access to read the Trash", "a Trash it may not read says what it needs")
        return failures
    }
}
