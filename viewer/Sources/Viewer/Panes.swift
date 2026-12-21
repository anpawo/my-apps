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

/// QuickTime's layout in a band under the video: the volume on the left, to start, play or pause and to end
/// centred, the speed on the right, then the time on either side of the slider to seek. The speed keeps one
/// width, so a new speed moves nothing.
@MainActor final class Controls: NSView {
    static let height: CGFloat = 72
    private static let padding: CGFloat = 14
    private static let rowInset: CGFloat = 12
    /// The widest label `Speed.steps` makes.
    private static let widestSpeed = "0.25×"
    private static let volumeSliderWidth: CGFloat = 72
    private static let playSymbol = "play.fill"
    private static let pauseSymbol = "pause.fill"
    var perform: (Action) -> Void = { _ in }
    var setVolume: (Float) -> Void = { _ in }
    weak var media: Media? { didSet { refresh() } }
    private lazy var playButton = button(Self.playSymbol, .playPause)
    private lazy var muteButton = button("speaker.wave.3.fill", .mute)
    private let volume = HoverSlider(value: 1, minValue: 0, maxValue: 1, target: nil, action: nil)
    private let speed = NSTextField(labelWithString: Speed.label(1))
    private let elapsed = NSTextField(labelWithString: "0:00")
    private let total = NSTextField(labelWithString: "0:00")
    private let slider = HoverSlider(value: 0, minValue: 0, maxValue: 1, target: nil, action: nil)
    /// Fires on each screen refresh, so the slider glides instead of jumping a few times a second.
    private var displayLink: CADisplayLink?

    init() {
        super.init(frame: .zero)
        for field in [speed, elapsed, total] {
            field.font = .monospacedDigitSystemFont(ofSize: 12, weight: .medium)
            field.textColor = .labelColor
        }
        slider.controlSize = .small
        slider.target = self
        slider.action = #selector(seek)
        volume.controlSize = .small
        volume.target = self
        volume.action = #selector(volumeMoved)
        speed.alignment = .right
        let speedWidth = (Self.widestSpeed as NSString).size(withAttributes: [.font: speed.font!]).width
        // The two symbols differ in width: the wider one's keeps the buttons beside it still.
        let playWidth = [Self.playSymbol, Self.pauseSymbol].compactMap { symbol($0)?.size.width }.max() ?? 0
        let transport = NSStackView(views: [button("backward.end.fill", .toStart), playButton,
                                            button("forward.end.fill", .toEnd)])
        transport.spacing = 18
        let time = NSStackView(views: [elapsed, slider, total])
        time.spacing = 10
        let sound = NSStackView(views: [muteButton, volume])
        sound.spacing = 6
        let separator = NSBox()
        separator.boxType = .separator
        for view in [separator, sound, transport, time, speed] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: Self.height),
            separator.topAnchor.constraint(equalTo: topAnchor),
            separator.leadingAnchor.constraint(equalTo: leadingAnchor),
            separator.trailingAnchor.constraint(equalTo: trailingAnchor),
            transport.centerXAnchor.constraint(equalTo: centerXAnchor),
            transport.topAnchor.constraint(equalTo: topAnchor, constant: Self.rowInset),
            sound.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Self.padding),
            sound.centerYAnchor.constraint(equalTo: transport.centerYAnchor),
            volume.widthAnchor.constraint(equalToConstant: Self.volumeSliderWidth),
            playButton.widthAnchor.constraint(equalToConstant: ceil(playWidth)),
            speed.widthAnchor.constraint(equalToConstant: ceil(speedWidth)),
            speed.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Self.padding - 4),
            speed.centerYAnchor.constraint(equalTo: transport.centerYAnchor),
            time.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -Self.rowInset),
            time.leadingAnchor.constraint(equalTo: leadingAnchor, constant: Self.padding),
            time.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -Self.padding),
        ])
        displayLink = displayLink(target: self, selector: #selector(refresh))
        displayLink?.add(to: .main, forMode: .common)
    }

    required init?(coder: NSCoder) { fatalError() }

    func update(playing: Bool, speed label: String, volume level: Float) {
        playButton.image = symbol(playing ? Self.pauseSymbol : Self.playSymbol)
        speed.stringValue = label
        muteButton.image = symbol(volumeSymbol(level))
        if NSEvent.pressedMouseButtons == 0 { volume.floatValue = level }
    }

    @objc private func refresh() {
        guard !isHidden, let progress = media?.progress else { return }
        setText(elapsed, Details.duration(progress.current))
        setText(total, Details.duration(progress.total))
        // A drag in progress owns the knob.
        guard NSEvent.pressedMouseButtons == 0 else { return }
        let maximum = max(progress.total, 0.01)
        // Setting the same value redraws the slider anyway, 60 times a second on a paused video.
        if slider.maxValue != maximum { slider.maxValue = maximum }
        if slider.doubleValue != progress.current { slider.doubleValue = progress.current }
    }

    /// Skips the redraw when the second has not changed, as most refreshes are.
    private func setText(_ field: NSTextField, _ text: String) {
        if field.stringValue != text { field.stringValue = text }
    }

    private func symbol(_ name: String) -> NSImage? { NSImage(systemSymbolName: name, accessibilityDescription: nil) }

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

/// Its knob shows only while the pointer is over it or drags it; the filled track tells the value meanwhile.
final class HoverSlider: NSSlider {
    override class var cellClass: AnyClass? {
        get { KnobCell.self }
        set {}
    }

    private final class KnobCell: NSSliderCell {
        var showsKnob = false
        override func drawKnob(_ knobRect: NSRect) { if showsKnob { super.drawKnob(knobRect) } }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if trackingAreas.isEmpty {
            addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
                                           owner: self, userInfo: nil))
        }
    }

    override func mouseEntered(with event: NSEvent) { showKnob(true) }
    override func mouseExited(with event: NSEvent) { showKnob(false) }

    /// The drag runs inside `super.mouseDown`; the pointer may have left by the time it ends.
    override func mouseDown(with event: NSEvent) {
        super.mouseDown(with: event)
        guard let location = window?.mouseLocationOutsideOfEventStream else { return }
        showKnob(bounds.contains(convert(location, from: nil)))
    }

    private func showKnob(_ shown: Bool) {
        (cell as? KnobCell)?.showsKnob = shown
        needsDisplay = true
    }
}
