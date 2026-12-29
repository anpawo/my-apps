import Foundation

/// The words said so far, each keeping its place in time: a pass that corrects one leaves the others where they were.
struct Transcript {
    struct Word: Identifiable, Equatable {
        let id: Int
        var text: String
        /// When its sweep starts.
        let born: Date

        /// The same word with another ending mark or capital is the same one.
        static func key(_ text: String) -> String {
            let bare = text.lowercased().filter { $0.isLetter || $0.isNumber }
            return bare.isEmpty ? text : bare
        }
    }

    /// Each new word sets off this long after the one before it, and all of them before the next pass, half a second later.
    private static let stagger = 0.07
    private static let spread = 0.35

    private(set) var words: [Word] = []
    private(set) var settled = ""
    private var live = ""
    private var nextID = 0

    var text: String { (settled + live).trimmingCharacters(in: .whitespacesAndNewlines) }

    mutating func pass(settled more: String, live: String, at now: Date = .now) {
        settled += more
        self.live = live
        let next = text.split(whereSeparator: \.isWhitespace).map(String.init)
        let change = next.map(Word.key).difference(from: words.map { Word.key($0.text) })
        let removed = Set(change.removals.map(\.offset)), fresh = change.insertions.map(\.offset)
        var kept = words.indices.filter { !removed.contains($0) }.map { words[$0] }[...]
        let step = min(Self.stagger, Self.spread / Double(max(1, fresh.count)))
        let births = Dictionary(uniqueKeysWithValues: fresh.enumerated().map { ($1, now + Double($0) * step) })
        words = next.enumerated().map { at, text in
            if let born = births[at] {
                nextID += 1
                return Word(id: nextID, text: text, born: born)
            }
            var word = kept.removeFirst()
            word.text = text
            return word
        }
    }
}

private extension CollectionDifference.Change {
    var offset: Int {
        switch self {
        case let .insert(offset, _, _), let .remove(offset, _, _): offset
        }
    }
}
