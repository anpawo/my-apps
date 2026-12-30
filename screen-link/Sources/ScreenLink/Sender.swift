import CoreMedia
import Foundation
import ScreenCaptureKit
import VideoToolbox

private let bitsPerSecond = 25_000_000
// A whole picture weighs 700 kB and held the stream up to 160 ms on his Wi-Fi: over ssh nothing is lost, so only the
// first one is needed.
private let keyframeSeconds = 3600
private let maxFramesInFlight = 2  // past this the network is behind: skipping frames keeps the delay from growing
private let idleRefreshSeconds = 0.1
private let displayAppearSeconds = 10
private let startCode = Data([0, 0, 0, 1])
// The player shows a frame once it sees the next one begin; this delimiter ends it at once.
private let accessUnitDelimiter = Data([0, 0, 0, 1, 9, 0xF0])

/// Captures a display and writes it to `output` as raw H.264.
final class Sender: NSObject, SCStreamOutput, SCStreamDelegate {
    private let queue = DispatchQueue(label: "encode", qos: .userInteractive)
    private let writing = DispatchQueue(label: "write", qos: .userInteractive)
    private var session: VTCompressionSession!
    private var inFlight = 0
    private var lastImage: CVImageBuffer?
    private var pendingRefresh: DispatchWorkItem?
    private var stream: SCStream?
    private let output: FileHandle
    private let onFailure: (Error) -> Void

    init(output: FileHandle, onFailure: @escaping (Error) -> Void) throws {
        self.output = output
        self.onFailure = onFailure
        super.init()
        VTCompressionSessionCreate(
            allocator: nil, width: Int32(VirtualScreen.width), height: Int32(VirtualScreen.height), codecType: kCMVideoCodecType_H264,
            encoderSpecification: nil, imageBufferAttributes: nil, compressedDataAllocator: nil,
            outputCallback: nil, refcon: nil, compressionSessionOut: &session)
        guard session != nil else { throw LinkError("this Mac has no H.264 encoder") }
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
        configuration.pixelFormat = kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange
        configuration.colorMatrix = CGDisplayStream.yCbCrMatrix_ITU_R_709_2
        configuration.showsCursor = true
        let filter = SCContentFilter(display: try await Self.captured(id), excludingWindows: [])
        let stream = SCStream(filter: filter, configuration: configuration, delegate: self)
        try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
        try await stream.startCapture()
        self.stream = stream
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
        }
        pendingRefresh = refresh
        queue.asyncAfter(deadline: .now() + idleRefreshSeconds, execute: refresh)
    }

    private func encode(_ image: CVImageBuffer) {
        guard inFlight < maxFramesInFlight else { return }
        inFlight += 1
        let status = VTCompressionSessionEncodeFrame(
            session, imageBuffer: image, presentationTimeStamp: CMClockGetTime(CMClockGetHostTimeClock()),
            duration: .invalid, frameProperties: nil, infoFlagsOut: nil
        ) { [self] _, _, encoded in
            writing.async { [self] in
                if let encoded { write(encoded) }
                queue.async { self.inFlight -= 1 }
            }
        }
        if status != noErr { inFlight -= 1 }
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
