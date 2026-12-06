import AppKit

/// The Trash without Finder: the Dock's Trash only opens through Finder, which stays quit on this Mac.
enum Trash {
    static let entry = AppEntry(path: "opener:trash", name: "Trash")
    static let storeName = ".DS_Store"
    static var folder: URL { FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".Trash") }

    enum Failure: Error, Equatable { case noOrigin, taken(String) }

    /// Newest first. Nil when the folder cannot be read: `~/.Trash` needs Full Disk Access.
    static func items(in folder: URL = folder) -> [AppEntry]? {
        let keys: Set<URLResourceKey> = [.addedToDirectoryDateKey]
        guard let urls = try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: Array(keys)) else { return nil }
        return urls.filter { $0.lastPathComponent != storeName }
            .map { (url: $0, added: (try? $0.resourceValues(forKeys: keys))?.addedToDirectoryDate ?? .distantPast) }
            .sorted { ($0.added, $0.url.path) > ($1.added, $1.url.path) }
            .map { AppEntry(path: $0.url.path, name: $0.url.lastPathComponent) }
    }

    /// Where Finder would put it back. The Trash's `.DS_Store` keeps, per trashed name, the folder it came from
    /// (`ptbL`, relative to the volume) and the name it had there (`ptbN`). Each record is the name's length and
    /// UTF-16, the field, its type and the value the same way, so a search for that prefix finds it without
    /// walking the file's tree.
    static func origin(of name: String, in store: Data) -> String? {
        func value(_ field: String) -> String? {
            for form in [name, name.precomposedStringWithCanonicalMapping, name.decomposedStringWithCanonicalMapping] {
                guard let hit = store.range(of: record(form) + Data((field + "ustr").utf8)) else { continue }
                let start = hit.upperBound + 4
                guard start <= store.endIndex else { continue }
                let length = store[hit.upperBound..<start].reduce(0) { $0 << 8 | Int($1) } * 2
                guard start + length <= store.endIndex else { continue }
                return String(data: store[start..<start + length], encoding: .utf16BigEndian)
            }
            return nil
        }
        guard let from = value("ptbL"), let old = value("ptbN"), !old.isEmpty else { return nil }
        return from + old
    }

    static func record(_ text: String) -> Data {
        let units = Array(text.utf16)
        return Data(withUnsafeBytes(of: UInt32(units.count).bigEndian, Array.init)) + units.reduce(into: Data()) {
            $0.append(UInt8($1 >> 8)); $0.append(UInt8($1 & 0xFF))
        }
    }

    /// Moves it where it came from, under `root` (the volume), and returns that place.
    static func putBack(_ path: String, root: String = "/") throws -> String {
        let item = URL(fileURLWithPath: path)
        let store = (try? Data(contentsOf: item.deletingLastPathComponent().appendingPathComponent(storeName))) ?? Data()
        guard let origin = origin(of: item.lastPathComponent, in: store) else { throw Failure.noOrigin }
        let target = URL(fileURLWithPath: root).appendingPathComponent(origin)
        if FileManager.default.fileExists(atPath: target.path) { throw Failure.taken(target.path) }
        try FileManager.default.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
        try FileManager.default.moveItem(at: item, to: target)
        return target.path
    }

    /// Deletes for good. Returns how many would not go.
    static func delete(_ items: [AppEntry]) -> Int {
        items.filter { (try? FileManager.default.removeItem(atPath: $0.path)) == nil }.count
    }

    static func icon() -> NSImage { NSImage(named: NSImage.trashFullName) ?? NSImage() }
}
