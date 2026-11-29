import Foundation

/// One reading of the PC, as Resources/probe.py prints it. Sizes are bytes, times are epoch seconds.
public struct Snapshot: Decodable {
    public var now: Double
    public var host: String
    public var boot: Double
    public var load: [Double]
    public var cpus: Int
    public var memory: Memory
    public var disks: [Disk]
    public var services: [Service]
    public var jobs: [Job]
    public var loose: [Loose]
    public var ssh: [Command]
    public var downloads: [Download]
    public var models: [ModelFile]
    public var clients: [Client]
    public var ollama: [OllamaModel]?
    public var rotation: Rotation?
    public var history: [Past]
    public var gpu: GPU?

    public static func decode(_ data: Data) throws -> Snapshot {
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return try decoder.decode(Snapshot.self, from: data)
    }
}

public struct Memory: Decodable {
    public var total: Int64
    public var available: Int64
    public var swapTotal: Int64
    public var swapUsed: Int64
}

public struct Disk: Decodable {
    public var mount: String
    public var total: Int64
    public var free: Int64
}

public struct GPU: Decodable {
    public var name: String
    public var total: Int64
    public var used: Int64
    public var util: Int
    public var procs: [GPUProcess]
}

public struct GPUProcess: Decodable {
    public var pid: Int
    public var bytes: Int64
}

public struct ModelFile: Decodable, Hashable {
    public var name: String
    public var size: Int64?
    public var partial: Bool?

    public init(name: String, size: Int64?, partial: Bool? = nil) {
        self.name = name; self.size = size; self.partial = partial
    }
}

public struct LogTail: Decodable {
    public var path: String
    public var lines: [String]
    public var mtime: Double
}

public struct Phase: Decodable {
    public var kind: String  // download, model, process
    public var what: String
    public var since: Double?
}

public struct Service: Decodable {
    public var unit: String
    public var description: String
    public var active: String
    public var sub: String
    public var since: Double?
    public var restarts: Int
    public var rss: Int64
    public var gpu: Int64
    public var models: [ModelFile]
    public var ports: [Int]
    public var alias: String?
    public var pid: Int?
}

public struct Job: Decodable {
    public var unit: String
    public var description: String
    public var script: String?
    public var since: Double?
    public var pid: Int
    public var rss: Int64
    public var gpu: Int64
    public var waits: [String]
    public var stops: [String]
    public var models: [ModelFile]
    public var ports: [Int]
    public var phase: Phase?
    public var log: LogTail?
    public var processes: Int
}

public struct Loose: Decodable {
    public var pid: Int
    public var since: Double
    public var args: String
    public var rss: Int64
    public var gpu: Int64
    public var phase: Phase
    public var models: [ModelFile]
    public var ports: [Int]
    public var log: LogTail?
}

public struct Command: Decodable {
    public var pid: Int
    public var since: Double
    public var args: String
    public var rss: Int64
}

public struct Download: Decodable {
    public var name: String
    public var mtime: Double
    public var total: Int64?
    public var done: Int64
    public var active: Bool?

    public init(name: String, mtime: Double, total: Int64?, done: Int64, active: Bool? = true) {
        self.name = name; self.mtime = mtime; self.total = total; self.done = done; self.active = active
    }
}

public struct Client: Decodable {
    public var port: Int
    public var peer: String
}

public struct OllamaModel: Decodable {
    public var name: String
    public var size: Int64
    public var vram: Int64
}

public struct Rotation: Decodable {
    public var task: String?
    public var tasks: Int
    public var used: Int
    public var hold: Bool
    public var last: String?
}

public struct Past: Decodable {
    public var unit: String
    public var description: String
    public var start: Double
    public var end: Double
    public var result: String
    public var log: LogTail?
}
