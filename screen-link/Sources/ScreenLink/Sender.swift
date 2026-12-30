import CoreMedia
import Foundation
import ScreenCaptureKit
import VideoToolbox

private let bitsPerSecond = 25_000_000
// A whole picture weighs 700 kB and held the stream up to 160 ms on his Wi-Fi: over ssh nothing is lost, so only the
// first one is needed.
private let keyframeSeconds = 3600
// Frames sent and not shown yet. Past this the newest waits: the tower shows 60 a second at most, so a queue left by a
// Wi-Fi stall would never empty, and every picture after it would come late.
private let maxUnseenFrames = 2
private let silenceSeconds = 1.0  // no news of a frame for this long: its count was lost, start again
private let idleRefreshSeconds = 0.1
private let displayAppearSeconds = 10
private let pixelFormat = kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
private let startCode = Data([0, 0, 0, 1])
// The player shows a frame once it sees the next one begin; this delimiter ends it at once.
private let accessUnitDelimiter = Data([0, 0, 0, 1, 9, 0xF0])

/// Captures a display and writes it to `output` as raw H.264.
final class Sender: NSObject, SCStreamOutput, SCStreamDelegate {
    private let queue = DispatchQueue(label: "encode", qos: .userInteractive)
    private let writing = DispatchQueue(label: "write", qos: .userInteractive)
    private var session: VTCompressionSession!
    private let downscaler: Downscaler
    private var sent = 0
    private var seen = 0
    private var hasStarted = false  // mpv reads some twenty frames before it shows the first
    private var lastSeenAt = Date()
    private var isWaiting = false  // lastImage is newer than the last frame sent
    private var lastImage: CVImageBuffer?
    private var pendingRefresh: DispatchWorkItem?
    private var stream: SCStream?
    private let output: FileHandle
    private let onFailure: (Error) -> Void

    init(output: FileHandle, onFailure: @escaping (Error) -> Void) throws {
        self.output = output
        self.onFailure = onFailure
        let pictures: [CFString: Any] = [
            kCVPixelBufferPixelFormatTypeKey: pixelFormat,
            kCVPixelBufferWidthKey: VirtualScreen.pixelsWide,
            kCVPixelBufferHeightKey: VirtualScreen.pixelsHigh,
            kCVPixelBufferMetalCompatibilityKey: true,
            kCVPixelBufferIOSurfacePropertiesKey: [:] as CFDictionary,
        ]
        VTCompressionSessionCreate(
            allocator: nil, width: Int32(VirtualScreen.pixelsWide), height: Int32(VirtualScreen.pixelsHigh),
            codecType: kCMVideoCodecType_H264, encoderSpecification: nil,
            imageBufferAttributes: pictures as CFDictionary, compressedDataAllocator: nil,
            outputCallback: nil, refcon: nil, compressionSessionOut: &session)
        guard session != nil, let pool = VTCompressionSessionGetPixelBufferPool(session) else {
            throw LinkError("this Mac has no H.264 encoder")
        }
        downscaler = try Downscaler(pool: pool)
        super.init()
        let properties: [CFString: Any] = [
            kVTCompressionPropertyKey_RealTime: true,
            kVTCompressionPropertyKey_AllowFrameReordering: false,
            kVTCompressionPropertyKey_ProfileLevel: kVTProfileLevel_H264_High_AutoLevel,
            kVTCompressionPropertyKey_AverageBitRate: bitsPerSecond,
            kVTCompressionPropertyKey_ExpectedFrameRate: VirtualScreen.framesPerSecond,
            kVTCompressionPropertyKey_MaxKeyFrameInterval: keyframeSeconds * VirtualScreen.framesPerSecond,
            kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration: keyframeSeconds,
        ]
        guard VTSessionSetProperties(session, propertyDictionary: properties as CFDictionary) == noErr else {
            throw LinkError("the H.264 encoder refused its settings")
        }
    }

    func start(capturing id: CGDirectDisplayID) async throws {
        let configuration = SCStreamConfiguration()
        configuration.width = VirtualScreen.width
        configuration.height = VirtualScreen.height
        // Half a frame: with a whole one, macOS holds some frames back 12 ms to keep the pace.
        configuration.minimumFrameInterval = CMTime(value: 1, timescale: CMTimeScale(VirtualScreen.framesPerSecond * 2))
        configuration.pixelFormat = pixelFormat
        configuration.colorMatrix = CGDisplayStream.yCbCrMatrix_ITU_R_709_2
        configuration.showsCursor = true
        let filter = SCContentFilter(display: try await Self.captured(id), excludingWindows: [])
        let stream = SCStream(filter: filter, configuration: configuration, delegate: self)
        try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
        try await stream.startCapture()
        self.stream = stream
    }

    /// The tower has shown `count` frames since the start.
    func shown(_ count: Int) {
        queue.async { [self] in
            hasStarted = true
            guard count > seen else { return }
            seen = count
            lastSeenAt = Date()
            if isWaiting, let lastImage { encode(lastImage) }
        }
    }

    func stop() {
        stream?.stopCapture { _ in }
        stream = nil
    }

    /// ScreenCaptureKit lists a new display a moment after macOS makes it.
    private static func captured(_ id: CGDirectDisplayID) async throws -> SCDisplay {
        for _ in 0..<displayAppearSeconds {
            let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
            if let display = content.displays.first(where: { $0.displayID == id }) { return display }
            try await Task.sleep(for: .seconds(1))
        }
        throw LinkError("the display never appeared")
    }

    func stream(_ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType) {
        guard let image = sample.imageBuffer else { return }
        lastImage = image
        encode(image)
        scheduleRefresh()
    }

    func stream(_ stream: SCStream, didStopWithError error: Error) {
        onFailure(error)
    }

    // macOS sends nothing while the picture is still: a repeat replaces a last frame that was skipped or came out blurry.
    private func scheduleRefresh() {
        pendingRefresh?.cancel()
        let refresh = DispatchWorkItem { [weak self] in
            guard let self, let image = self.lastImage else { return }
            self.encode(image)
            if self.isWaiting || !self.hasStarted { self.scheduleRefresh() }
        }
        pendingRefresh = refresh
        queue.asyncAfter(deadline: .now() + idleRefreshSeconds, execute: refresh)
    }

    private func encode(_ image: CVImageBuffer) {
        if sent - seen >= maxUnseenFrames, Date().timeIntervalSince(lastSeenAt) > silenceSeconds {
            seen = sent
            lastSeenAt = Date()
        }
        isWaiting = hasStarted && sent - seen >= maxUnseenFrames
        guard !isWaiting, let picture = downscaler.reduce(image) else { return }
        if sent == seen { lastSeenAt = Date() }
        sent += 1
        let status = VTCompressionSessionEncodeFrame(
            session, imageBuffer: picture, presentationTimeStamp: CMClockGetTime(CMClockGetHostTimeClock()),
            duration: .invalid, frameProperties: nil, infoFlagsOut: nil
        ) { [self] _, _, encoded in
            writing.async { [self] in
                if let encoded { write(encoded) } else { queue.async { self.sent -= 1 } }
            }
        }
        if status != noErr { sent -= 1 }
    }

    private func write(_ sample: CMSampleBuffer) {
        guard let block = sample.dataBuffer, let bytes = try? block.dataBytes() else { return }
        var packet = parameterSets(of: sample)
        var offset = 0
        while offset + 4 <= bytes.count {
            let length = bytes[offset..<offset + 4].reduce(0) { $0 << 8 | Int($1) }
            packet += startCode + bytes[offset + 4..<offset + 4 + length]
            offset += 4 + length
        }
        packet += accessUnitDelimiter
        // A closed pipe means ssh ended: the link hears it from ssh itself.
        try? output.write(contentsOf: packet)
    }

    private func parameterSets(of sample: CMSampleBuffer) -> Data {
        let attachments = sample.sampleAttachments.first
        let isKeyframe = attachments?[.notSync] as? Bool != true
        guard isKeyframe, let format = sample.formatDescription else { return Data() }
        return format.parameterSets.reduce(Data()) { $0 + startCode + $1 }
    }
}
