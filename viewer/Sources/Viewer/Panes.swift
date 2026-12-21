import AppKit
import ViewerCore

private func label(_ text: String = "", size: CGFloat, weight: NSFont.Weight = .regular,
                   color: NSColor = .labelColor) -> NSTextField {
    let field = NSTextField(labelWithString: text)
    field.font = .systemFont(ofSize: size, weight: weight)
    field.textColor = color
    field.lineBreakMode = .byTruncatingMiddle
    field.translatesAutoresizingMaskIntoConstraints = false
    return field
}

// MARK: Viewer

/// The file shown, with the playback line under it when it plays.
@MainActor final class ViewerPane: NSViewController {
    let hud = HUD()
    let controls = Controls()
    /// Esc hides the line for every file until pressed again.
    var controlsHidden = false { didSet { showControls() } }
    /// After the line under the stage came or went, for the window to give or take back its height.
    var onBarChange: () -> Void = {}
    var barHeight: CGFloat { controls.isHidden ? 0 : Controls.height }
    private let empty = label("Drop images, videos, GIFs, music, PDFs or text files", size: 18, color: .secondaryLabelColor)
    private let stage = NSView()
    private var stageBottom: NSLayoutConstraint!
    var stageSize: NSSize { stage.frame.size }

    override func loadView() {
        let root = NSView(frame: NSRect(origin: .zero, size: initialWindowSize))
        for view in [stage, hud, controls] as [NSView] { view.translatesAutoresizingMaskIntoConstraints = false }
        for view in [stage, empty, hud, controls] as [NSView] { root.addSubview(view) }
        stageBottom = stage.bottomAnchor.constraint(equalTo: root.bottomAnchor)
        NSLayoutConstraint.activate([
            stage.topAnchor.constraint(equalTo: root.safeAreaLayoutGuide.topAnchor),
            stage.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            stage.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            stageBottom,
            empty.centerXAnchor.constraint(equalTo: root.centerXAnchor),
            empty.centerYAnchor.constraint(equalTo: root.centerYAnchor),
            hud.centerXAnchor.constraint(equalTo: root.centerXAnchor),
            hud.topAnchor.constraint(equalTo: stage.topAnchor, constant: 16),
            controls.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            controls.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            controls.bottomAnchor.constraint(equalTo: root.bottomAnchor),
        ])
        controls.isHidden = true
        view = root
    }

    func show(_ media: Media?, plays: Bool) {
        stage.subviews.forEach { $0.removeFromSuperview() }
        empty.isHidden = media != nil
        controls.media = plays ? media : nil
        showControls()
        guard let media else { return }
        view.layoutSubtreeIfNeeded()
        media.view.frame = stage.bounds
        media.view.autoresizingMask = [.width, .height]
        stage.addSubview(media.view)
        media.fit()
    }

    private func showControls() {
        let hidden = controlsHidden || controls.media == nil
        guard hidden != controls.isHidden else { return }
        controls.isHidden = hidden
        stageBottom.constant = -barHeight
        onBarChange()
    }
}

/// A line under the video, as the title bar is over it: play or pause, the seek slider and the length.
/// Hovering it adds the start and end buttons, the time played, the speed and the volume.
@MainActor final class Controls: NSView {
    static let height: CGFloat = 40
    private static let refreshInterval = 0.25
    private static let padding: CGFloat = 14
    private static let spacing: CGFloat = 10
    private static let revealDuration = 0.25
    private static let symbolSize: CGFloat = 13
    /// The widest label `Speed.steps` makes.
    private static let widestSpeed = "0.25×"
    private static let volumeSliderWidth: CGFloat = 72
    var perform: (Action) -> Void = { _ in }
    var setVolume: (Float) -> Void = { _ in }
    weak var media: Media? { didSet { refresh() } }
    private lazy var playButton = button("play.fill", .playPause)
    private lazy var muteButton = button("speaker.wave.3.fill", .mute)
    private let volume = NSSlider(value: 1, minValue: 0, maxValue: 1, target: nil, action: nil)
    private let speed = NSTextField(labelWithString: Speed.label(1))
    private let elapsed = NSTextField(labelWithString: "0:00")
    private let total = NSTextField(labelWithString: "0:00")
    private let slider = NSSlider(value: 0, minValue: 0, maxValue: 1, target: nil, action: nil)
    /// Shown only while the pointer is over the line.
    private var details: [NSView] = []
    private var timer: Timer?

    init() {
        super.init(frame: .zero)
        for field in [speed, elapsed, total] {
            field.font = .monospacedDigitSystemFont(ofSize: 12, weight: .medium)
            field.textColor = .secondaryLabelColor
        }
        slider.controlSize = .small
        slider.target = self
        slider.action = #selector(seek)
        slider.setContentHuggingPriority(.defaultLow, for: .horizontal)
        volume.controlSize = .small
        volume.target = self
        volume.action = #selector(volumeMoved)
        speed.alignment = .right
        let speedWidth = (Self.widestSpeed as NSString).size(withAttributes: [.font: speed.font!]).width
        let start = button("backward.end.fill", .toStart), end = button("forward.end.fill", .toEnd)
        details = [start, end, elapsed, speed, muteButton, volume]
        let row = NSStackView(views: [start, playButton, end, elapsed, slider, total, speed, muteButton, volume])
        row.spacing = Self.spacing
        let separator = NSBox()
        separator.boxType = .separator
        for view in [separator, row] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: Self.height),
            separator.topAnchor.constraint(equalTo: topAnchor),
            separator.leadingAnchor.constraint(equalTo: leadingAnchor),
            separator.trailingAnchor.constraint(equalTo: trailingAnchor),
            row.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Self.padding),
            row.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Self.padding),
            row.centerYAnchor.constraint(equalTo: centerYAnchor),
            volume.widthAnchor.constraint(equalToConstant: Self.volumeSliderWidth),
            speed.widthAnchor.constraint(equalToConstant: ceil(speedWidth)),
        ])
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
                                       owner: self, userInfo: nil))
        reveal(false, animated: false)
        timer = Timer.scheduledTimer(withTimeInterval: Self.refreshInterval, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.refresh() }
        }
    }

    required init?(coder: NSCoder) { fatalError() }

    override func mouseEntered(with event: NSEvent) { reveal(true) }
    override func mouseExited(with event: NSEvent) { reveal(false) }

    private func reveal(_ shown: Bool, animated: Bool = true) {
        NSAnimationContext.runAnimationGroup { context in
            context.duration = animated ? Self.revealDuration : 0
            context.timingFunction = CAMediaTimingFunction(name: .easeOut)
            context.allowsImplicitAnimation = true
            for view in details {
                view.isHidden = !shown
                view.animator().alphaValue = shown ? 1 : 0
            }
            layoutSubtreeIfNeeded()
        }
    }

    func update(playing: Bool, speed label: String, volume level: Float) {
        playButton.image = symbol(playing ? "pause.fill" : "play.fill")
        speed.stringValue = label
        muteButton.image = symbol(volumeSymbol(level))
        if NSEvent.pressedMouseButtons == 0 { volume.floatValue = level }
    }

    private func refresh() {
        guard !isHidden, let progress = media?.progress else { return }
        elapsed.stringValue = Details.duration(progress.current)
        total.stringValue = Details.duration(progress.total)
        // A drag in progress owns the knob.
        guard NSEvent.pressedMouseButtons == 0 else { return }
        slider.maxValue = max(progress.total, 0.01)
        slider.doubleValue = progress.current
    }

    private func symbol(_ name: String) -> NSImage? {
        NSImage(systemSymbolName: name, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: Self.symbolSize, weight: .medium))
    }

    private func button(_ name: String, _ action: Action) -> NSButton {
        let button = NSButton(image: symbol(name)!, target: self, action: #selector(clicked(_:)))
        button.isBordered = false
        button.contentTintColor = .labelColor
        button.tag = actions.count
        actions.append(action)
        return button
    }

    private var actions: [Action] = []
    @objc private func clicked(_ sender: NSButton) { perform(actions[sender.tag]) }
    @objc private func seek() { media?.seek(to: slider.doubleValue) }
    @objc private func volumeMoved() { setVolume(volume.floatValue) }
}
