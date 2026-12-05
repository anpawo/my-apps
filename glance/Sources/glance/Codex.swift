import Foundation

@MainActor
enum BackgroundCommand {
    static func run(_ executable: URL, arguments: [String], directory: URL, input: Data? = nil,
                    environment: [String: String]? = nil, timeout: Duration) async throws -> Data {
        try Task.checkCancellation()
        let process = Process(), output = Pipe()
        process.executableURL = executable
        process.arguments = arguments
        process.currentDirectoryURL = directory
        process.environment = environment
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        // A file keeps a child that rejects its arguments from blocking the input writer.
        var inputFile: FileHandle?
        if let input {
            let url = directory.appendingPathComponent("prompt")
            try input.write(to: url)
            inputFile = try FileHandle(forReadingFrom: url)
        }
        defer { try? inputFile?.close() }
        process.standardInput = inputFile ?? FileHandle.nullDevice
        try process.run()
        let deadline = Task {
            try await Task.sleep(for: timeout)
            if process.isRunning { process.terminate() }
        }
        defer { deadline.cancel() }
        let reader = Task.detached {
            let data = try output.fileHandleForReading.readToEnd() ?? Data()
            process.waitUntilExit()
            guard process.terminationStatus == 0 else { throw Failure() }
            return data
        }
        let data = try await withTaskCancellationHandler {
            try await reader.value
        } onCancel: {
            DispatchQueue.main.async {
                if process.isRunning { process.terminate() }
            }
        }
        try Task.checkCancellation()
        return data
    }

    struct Failure: LocalizedError {
        var errorDescription: String? { "The background request failed or timed out." }
    }
}

@MainActor
enum Codex {
    enum Role: Equatable {
        case chat, transcript, webResearch, sourceResearch

        var searches: Bool { self == .webResearch || self == .sourceResearch }
        var model: String { searches ? "gpt-6-luna" : "gpt-6.2-sol" }
        var effort: String { searches ? "low" : "medium" }
    }

    struct Request {
        let role: Role
        let instructions: String
        let text: String
        var images: [Data] = []
    }

    private static let timeout: Duration = .seconds(90)
    private static let researchTimeout: Duration = .seconds(35)
    private static let chatSchema = """
    {"type":"object","properties":{"answer":{"type":"string"},"lookup":{"type":"string"},"scope":{"type":"string","enum":["none","web","sources"]}},"required":["answer","lookup","scope"],"additionalProperties":false}
    """

    private static let transcriptSchema = """
    {"type":"object","properties":{"notes":{"type":"string"},"question":{"type":"string"},"reply":\(chatSchema)},"required":["notes","question","reply"],"additionalProperties":false}
    """

    static func run(_ request: Request) async throws -> String {
        let candidates = ["/opt/homebrew/bin/codex", "\(NSHomeDirectory())/.local/bin/codex", "/usr/local/bin/codex"]
        guard let binary = candidates.first(where: FileManager.default.isExecutableFile(atPath:)) else {
            throw Failure("Codex is not installed.")
        }
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: false,
                                                attributes: [.posixPermissions: 0o700])
        defer { try? FileManager.default.removeItem(at: directory) }
        let arguments = try arguments(for: request, in: directory)
        let environment = ProcessInfo.processInfo.environment.filter {
            !$0.key.hasPrefix("CODEX_") && !$0.key.hasPrefix("OPENAI_")
        }
        let output = try await BackgroundCommand.run(URL(fileURLWithPath: binary), arguments: arguments,
                                                     directory: directory, input: Data(request.text.utf8),
                                                     environment: environment,
                                                     timeout: request.role.searches ? researchTimeout : timeout)
        return try answer(in: output)
    }

    private static func arguments(for request: Request, in directory: URL) throws -> [String] {
        let web = request.role == .webResearch ? "live" : "disabled"
        let instructions = String(decoding: try JSONEncoder().encode(request.instructions), as: UTF8.self)
        var args = [
            "exec", "--ephemeral", "--ignore-user-config", "--ignore-rules", "--skip-git-repo-check",
            "--sandbox", "read-only", "--json", "--model", request.role.model,
            "-c", #"forced_login_method="chatgpt""#, "-c", #"approval_policy="never""#,
            "-c", "model_reasoning_effort=\"\(request.role.effort)\"", "-c", "project_doc_max_bytes=0",
            "-c", "features.shell_tool=false", "-c", "features.view_image=false",
            "-c", "features.code_mode=false", "-c", "features.multi_agent=false", "-c", "features.multi_agent_v2=false",
            "-c", "features.plugins=false", "-c", "features.apps=false", "-c", "features.hooks=false",
            "-c", "features.codex_hooks=false", "-c", "features.skip_host_skill_discovery=true",
            "-c", "web_search=\"\(web)\"", "-c", "developer_instructions=\(instructions)",
        ]
        if !request.role.searches {
            let url = directory.appendingPathComponent("response.json")
            let schema = request.role == .chat ? chatSchema : transcriptSchema
            try schema.write(to: url, atomically: true, encoding: .utf8)
            args += ["--output-schema", url.path]
        }
        for (index, image) in request.images.enumerated() {
            let url = directory.appendingPathComponent("\(index).jpg")
            try image.write(to: url)
            args += ["--image=\(url.path)"]
        }
        return args + ["-"]
    }

    static func answer(in output: Data) throws -> String {
        var answer: String?
        var completed = false
        for line in output.split(separator: 0x0A) {
            guard let event = try? JSONSerialization.jsonObject(with: Data(line)) as? [String: Any] else { continue }
            switch event["type"] as? String {
            case "item.completed":
                let item = event["item"] as? [String: Any]
                if item?["type"] as? String == "agent_message" { answer = item?["text"] as? String }
            case "turn.completed": completed = true
            default: break
            }
        }
        guard completed, let answer, !answer.isEmpty else { throw Failure("ChatGPT returned no answer.") }
        return answer
    }

    struct Failure: LocalizedError {
        let message: String
        init(_ message: String) { self.message = message }
        var errorDescription: String? { message }
    }
}
