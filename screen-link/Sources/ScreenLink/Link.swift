import CoreGraphics
import Foundation
import ScreenLinkCore

/// The whole link: the player on the tower first, then the display and its capture, so windows never go to a dark screen.
final class Link {
    enum State: Equatable {
        case off, connecting, on
        case waiting(String)
        case needsPermission
    }

    private static let retrySeconds = 5.0
    private static let placedKey = "placed"

    private(set) var state = State.off { didSet { if state != oldValue { onChange() } } }
    var onChange: () -> Void = {}
    private(set) var screen: VirtualScreen?
    private var player: Player?
    private var sender: Sender?
    private var fitter: WindowFitter?
    private var retry: DispatchWorkItem?
    private var attempt = 0  // callbacks of an earlier attempt are ignored

    func start() {
        guard CGPreflightScreenCaptureAccess() else {
            CGRequestScreenCaptureAccess()
            state = .needsPermission
            return
        }
        tearDown()
        if case .waiting = state {} else { state = .connecting }
        let current = attempt
        do {
            player = try Player(
                onReady: { [weak self] in if self?.attempt == current { self?.show() } },
                onShown: { [weak self] in self?.sender?.shown($0) },
                onEnd: { [weak self] in if self?.attempt == current { self?.failed("The MSI is not answering") } })
        } catch {
            failed(error.localizedDescription)
        }
    }

    func stop() {
        tearDown()
        state = .off
    }

    func place(on side: Side) {
        do { try screen?.place(on: side) } catch { NSLog("screen-link: %@", error.localizedDescription) }
        onChange()
    }

    private func show() {
        guard let player else { return }
        let current = attempt
        do {
            let screen = try VirtualScreen()
            self.screen = screen
            let sender = try Sender(output: player.video) { [weak self] error in
                DispatchQueue.main.async { if self?.attempt == current { self?.failed(error.localizedDescription) } }
            }
            self.sender = sender
            Task { @MainActor in
                do {
                    try await sender.start(capturing: screen.id)
                    guard self.attempt == current else { return sender.stop() }
                    try screen.useFullSize()
                    self.placeFirstTime()
                    self.fitter = WindowFitter(screen: screen.id)
                    if WindowFitter.size != .wholeScreen, !WindowFitter.isAllowed { WindowFitter.askPermission() }
                    self.state = .on
                } catch {
                    if self.attempt == current { self.failed(error.localizedDescription) }
                }
            }
        } catch {
            failed(error.localizedDescription)
        }
    }

    /// Later on macOS puts it back where he left it, from the menu or from System Settings.
    private func placeFirstTime() {
        guard let screen, screen.isMirrored || !UserDefaults.standard.bool(forKey: Self.placedKey) else { return }
        place(on: .above)
        UserDefaults.standard.set(true, forKey: Self.placedKey)
    }

    private func failed(_ reason: String) {
        NSLog("screen-link: %@", reason)
        tearDown()
        state = .waiting(reason)
        let retry = DispatchWorkItem { [weak self] in self?.start() }
        self.retry = retry
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.retrySeconds, execute: retry)
    }

    private func tearDown() {
        attempt += 1
        retry?.cancel()
        sender?.stop()
        player?.stop()
        sender = nil
        fitter = nil
        player = nil
        screen = nil
    }
}
