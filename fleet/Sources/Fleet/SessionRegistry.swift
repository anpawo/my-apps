import Foundation

/// The sessions Fleet shows: VCX's windows, each as VCX's own record describes it (`VCX.sessions`).
@MainActor
final class SessionRegistry {

    private let grouping = ProjectGrouping()

    func refresh() -> [Session] {
        // The one you have left alone longest first, top left, and so on across the grid: the
        // panel is for picking a session back up, so the most neglected is the nearest to hand.
        // A tile moves only when you prompt it, which is the one moment you know where it is.
        grouping.apply(to: VCX.sessions()).sorted { $0.lastTouched < $1.lastTouched }
    }
}
