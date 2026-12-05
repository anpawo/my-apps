import Foundation

struct ContextSource: Codable, Equatable, Sendable {
    enum Origin: Equatable, Sendable {
        case project(String)
        case chat(String)
    }

    let name: String
    let content: String
    var origin: Origin?

    private enum CodingKeys: String, CodingKey { case name, content }
}

enum ContextSources {
    static let blockchainMemo: ContextSource? = {
        guard let url = Bundle.main.url(forResource: "Glimpse", withExtension: "md"),
              let content = read(url) else { return nil }
        return ContextSource(name: "Glimpse project memo", content: content, origin: .project(url.path))
    }()

    private static let maximumEntries = 1_000
    private static let maximumFiles = 36
    private static let maximumFilesInListing = 140
    private static let maximumFileBytes = 6_000
    private static let maximumSearchFileBytes = 48_000
    private static let maximumSearchHits = 30
    private static let maximumSourceCharacters = 30_000
    private static let maximumRequestsPerTurn = 4
    private static let messageLimit = 60
    private static let chatTimeout: Duration = .seconds(15)
    private static let excludedDirectories: Set<String> = ["node_modules", "vendor", "target", "build", "dist", "coverage"]
    private static let excludedExtensions: Set<String> = ["key", "pem", "p12", "pfx", "mobileprovision", "lock"]
    private static let projectFiles: Set<String> = [
        "package.json", "cargo.toml", "pyproject.toml", "go.mod", "package.swift", "makefile", "dockerfile",
        "compose.yaml", "compose.yml", "foundry.toml", "hardhat.config.ts", "hardhat.config.js",
    ]

    static func paths(in typed: String) -> [String] {
        let pattern = #"[`"']((?:~/|/)[^`"'\r\n]+)[`"']|(?<!\S)((?:~/|/)[^\s`"'<>]+)"#
        return matches(pattern, in: typed).prefix(maximumRequestsPerTurn).compactMap { match in
            let path = (match[1] ?? match[2] ?? "").trimmingCharacters(in: CharacterSet(charactersIn: ",.;:!?)]"))
            return path.count > 1 && path != "~/" ? path : nil
        }
    }

    static func chat(in typed: String) -> String? {
        let patterns = [
            #"(?i)\b(?:discussion|conversation|fil|thread|chat|channel|salon|groupe|group)\s+(?:sur\s+|about\s+)?(.+?)\s+(?:dans|sur|in|on|from|de|of)\s+one[ -]?text\b"#,
            #"(?i)\b(?:the|called|named)\s+(.+?)\s+(?:discussion|conversation|thread|chat|channel|group)\s+(?:in|on|from)\s+one[ -]?text\b"#,
            #"(?i)\bone[ -]?text\s*(?::|pour\b|for\b|about\b)\s*(.+?)(?:[\r\n]|$)"#,
            #"(?i)\bone[ -]?text\s+(?:(?:discussion|conversation|thread|chat|channel|group)\s+)?["“`'](.+?)["”`']"#,
        ]
        for pattern in patterns {
            guard let match = matches(pattern, in: typed).first, let name = match[1] else { continue }
            let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines.union(CharacterSet(charactersIn: "`'\"«»“”.,;!?")))
            if !trimmed.isEmpty { return trimmed }
        }
        return nil
    }

    private static func matches(_ pattern: String, in text: String) -> [[String?]] {
        guard let regex = try? NSRegularExpression(pattern: pattern) else { return [] }
        return regex.matches(in: text, range: NSRange(text.startIndex..., in: text)).map { match in
            (0..<match.numberOfRanges).map { Range(match.range(at: $0), in: text).map { String(text[$0]) } }
        }
    }

    @MainActor
    static func load(_ typed: String) async -> [ContextSource] {
        let paths = paths(in: typed)
        let local = Task.detached { paths.map { repository($0) } }
        let chat = if let name = chat(in: typed) { await oneText(name) } else { nil as ContextSource? }
        return await local.value + (chat.map { [$0] } ?? [])
    }

    @MainActor
    static func pinned() async -> [ContextSource] {
        let defaults = UserDefaults.standard
        let project = defaults.string(forKey: "contextProject")
        let discord = defaults.string(forKey: "contextDiscordRoom")
        let local = Task.detached { project.map { repository($0) } }
        let chat = if let discord { await oneText(discord, label: "Pinned Discord conversation") } else { nil as ContextSource? }
        return [blockchainMemo, await local.value, chat].compactMap { $0 }
    }

    static func repository(_ path: String) -> ContextSource {
        let root = URL(fileURLWithPath: NSString(string: path).expandingTildeInPath).standardizedFileURL.resolvingSymlinksInPath()
        let name = "Files at \(path)"
        let origin = ContextSource.Origin.project(root.path)
        let fileManager = FileManager.default
        var isDirectory: ObjCBool = false
        guard fileManager.fileExists(atPath: root.path, isDirectory: &isDirectory) else {
            return ContextSource(name: name, content: "The path could not be opened.")
        }
        guard isDirectory.boolValue else {
            return ContextSource(name: name, content: read(root) ?? "The file could not be read as project text.", origin: origin)
        }
        let entries = projectEntries(root)
        let listing = entries.prefix(maximumFilesInListing).map { relative($0, to: root) }.joined(separator: "\n")
        var excerpts = ""
        for file in entries.prefix(maximumFiles) {
            guard let text = read(file) else { continue }
            let excerpt = "\n\n--- \(relative(file, to: root)) ---\n\(text)"
            excerpts += excerpt.prefix(max(0, maximumSourceCharacters - excerpts.count))
            if excerpts.count >= maximumSourceCharacters { break }
        }
        let content = "Project files and selected excerpts (bounded scan):\n\(listing)\(excerpts)"
        return ContextSource(name: name, content: String(content.prefix(maximumSourceCharacters)), origin: origin)
    }

    private static func projectEntries(_ root: URL) -> [URL] {
        let keys: Set<URLResourceKey> = [.isDirectoryKey, .isRegularFileKey, .isSymbolicLinkKey]
        guard let entries = FileManager.default.enumerator(at: root, includingPropertiesForKeys: Array(keys),
                                                            options: [.skipsHiddenFiles, .skipsPackageDescendants]) else { return [] }
        var files: [URL] = []
        for case let file as URL in entries.prefix(maximumEntries) {
            guard let values = try? file.resourceValues(forKeys: keys), values.isSymbolicLink != true else { continue }
            if values.isDirectory == true && excludedDirectories.contains(file.lastPathComponent.lowercased()) {
                entries.skipDescendants()
            }
            if values.isRegularFile == true && allowed(file) { files.append(file) }
        }
        return files.sorted {
            let lhs = relative($0, to: root), rhs = relative($1, to: root)
            return (priority($0), lhs.split(separator: "/").count, lhs) <
                   (priority($1), rhs.split(separator: "/").count, rhs)
        }
    }

    private static func relative(_ file: URL, to root: URL) -> String {
        String(file.path.dropFirst(root.path.hasSuffix("/") ? root.path.count : root.path.count + 1))
    }

    private static func priority(_ file: URL) -> Int {
        let name = file.lastPathComponent.lowercased()
        if name.hasPrefix("readme") || projectFiles.contains(name) { return 0 }
        if name.hasSuffix(".md") || name.hasSuffix(".txt") { return 1 }
        return 2
    }

    private static func allowed(_ file: URL) -> Bool {
        let name = file.lastPathComponent.lowercased()
        return !name.hasPrefix(".") && !name.contains("credential") && !name.hasPrefix("secret")
            && !excludedExtensions.contains(file.pathExtension.lowercased())
    }

    private static func read(_ file: URL, bytes: Int = maximumFileBytes) -> String? {
        guard allowed(file), (try? file.resourceValues(forKeys: [.isRegularFileKey]))?.isRegularFile == true,
              let handle = try? FileHandle(forReadingFrom: file) else { return nil }
        defer { try? handle.close() }
        guard let data = try? handle.read(upToCount: bytes), !data.contains(0) else { return nil }
        return String(decoding: data, as: UTF8.self)
    }

    @MainActor
    static func search(_ needle: String, in sources: [ContextSource]) async -> [ContextSource] {
        var results: [ContextSource] = []
        for source in sources {
            guard !Task.isCancelled else { break }
            switch source.origin {
            case .project(let path):
                let result = await Task.detached { searchProject(URL(fileURLWithPath: path), for: needle) }.value
                results.append(ContextSource(name: source.name, content: result))
            case .chat(let id):
                if let result = await beeper(["search", "--chat", id, "-n", String(maximumSearchHits), "--raw", "--", needle]) {
                    results.append(ContextSource(name: source.name, content: String(result.suffix(maximumSourceCharacters))))
                }
            case nil: break
            }
        }
        return results
    }

    private static func searchProject(_ root: URL, for needle: String) -> String {
        var directory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: root.path, isDirectory: &directory) else { return "The project is unavailable." }
        let files = directory.boolValue ? projectEntries(root) : [root]
        var hits: [String] = []
        for file in files {
            guard let text = read(file, bytes: maximumSearchFileBytes) else { continue }
            let name = directory.boolValue ? relative(file, to: root) : file.lastPathComponent
            for (index, line) in text.split(separator: "\n", omittingEmptySubsequences: false).enumerated() {
                guard line.localizedCaseInsensitiveContains(needle) else { continue }
                hits.append("\(name):\(index + 1): \(line.prefix(maximumFileBytes))")
                if hits.count >= maximumSearchHits { break }
            }
            if hits.count >= maximumSearchHits { break }
        }
        return String(hits.joined(separator: "\n").prefix(maximumSourceCharacters))
    }

    @MainActor
    private static func oneText(_ name: String, label pinnedLabel: String? = nil) async -> ContextSource {
        let label = pinnedLabel ?? "One Text conversation \(name)"
        guard let output = await beeper(["read", "-n", String(messageLimit), "--raw", "--", name]),
              !output.isEmpty else {
            return ContextSource(name: label, content: "Could not read the conversation from One Text's Beeper index.")
        }
        let lines = output.split(separator: "\n")
        let header = lines.first?.split(separator: " ") ?? []
        let id = header.last.map(String.init)
        let origin = id.flatMap { $0.hasPrefix("!") ? ContextSource.Origin.chat($0) : nil }
        let title = header.dropLast().joined(separator: " ")
        let history = lines.dropFirst().filter { !$0.hasPrefix("# other matches:") }.joined(separator: "\n")
        return ContextSource(name: label, content: "\(title)\n\(history.suffix(maximumSourceCharacters))", origin: origin)
    }

    @MainActor
    private static func beeper(_ args: [String]) async -> String? {
        let home = URL(fileURLWithPath: NSHomeDirectory())
        let reader = home.appendingPathComponent(".claude/skills/messages/beeper.py").path
        let python = URL(fileURLWithPath: "/usr/bin/python3")
        guard let data = try? await BackgroundCommand.run(python, arguments: ["-I", reader] + args,
                                                          directory: home, timeout: chatTimeout) else { return nil }
        return String(decoding: data, as: UTF8.self)
    }
}
