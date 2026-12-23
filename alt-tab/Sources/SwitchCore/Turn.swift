import Foundation

/// Whether a switch that took its time is still the one wanted.
///
/// The window's application can keep a raise waiting for as long as it is stuck. Brought forward
/// after that, it takes the keyboard from whatever is being typed in by then.
public struct Turn: Equatable, Sendable {
    /// Past this, whoever pressed the keys has gone on to something else.
    public static let patience: TimeInterval = 1.5

    private let number: Int
    private let start: TimeInterval

    public init(after last: Turn?, at now: TimeInterval) {
        number = (last?.number ?? 0) + 1
        start = now
    }

    public func isWanted(latest: Turn?, at now: TimeInterval) -> Bool {
        self == latest && now - start <= Self.patience
    }
}
