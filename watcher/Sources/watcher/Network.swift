import Foundation
import Network
import os

/// Whether the network is up, and whether it came back since the last look.
final class Reach: Sendable {
    struct Look: Equatable { var up = false, back = false }

    private let monitor = NWPathMonitor()
    private let look = OSAllocatedUnfairLock(initialState: (up: Bool?.none, back: false))

    func start() {
        monitor.pathUpdateHandler = { [self] path in note(path.status == .satisfied) }
        monitor.start(queue: .global(qos: .utility))
    }

    /// The first path is no return: a Mac that starts online had nothing cut off.
    func note(_ up: Bool) {
        look.withLock { look in
            if up, look.up == false { look.back = true }
            look.up = up
        }
    }

    /// A return is told once.
    func take() -> Look {
        look.withLock { look in
            defer { look.back = false }
            return Look(up: look.up == true, back: look.back)
        }
    }
}
