import CoreVideo
import Metal
import MetalPerformanceShaders

/// Reduces captured pictures to the size of `pool`'s. ScreenCaptureKit can do it too, but leaves small text softer.
/// Lanczos is no sharper here, takes 6 ms a frame instead of 1.5 and tints the edges.
final class Downscaler {
    private static let planes: [MTLPixelFormat] = [.r8Unorm, .rg8Unorm]  // brightness, then colour at half the size

    private let commands: MTLCommandQueue
    private let filter: MPSImageBilinearScale
    private let textures: CVMetalTextureCache
    private let pool: CVPixelBufferPool

    init(pool: CVPixelBufferPool) throws {
        var cache: CVMetalTextureCache?
        guard let device = MTLCreateSystemDefaultDevice(), let commands = device.makeCommandQueue(),
              CVMetalTextureCacheCreate(nil, nil, device, nil, &cache) == kCVReturnSuccess, let cache
        else { throw LinkError("this Mac's GPU is not available") }
        self.commands = commands
        self.pool = pool
        textures = cache
        filter = MPSImageBilinearScale(device: device)
    }

    func reduce(_ image: CVImageBuffer) -> CVImageBuffer? {
        var output: CVPixelBuffer?
        CVPixelBufferPoolCreatePixelBuffer(nil, pool, &output)
        guard let output, let buffer = commands.makeCommandBuffer() else { return nil }
        // Held until the GPU is done: Core Video may reuse their memory as soon as they go.
        var used: [CVMetalTexture] = []
        for (plane, format) in Self.planes.enumerated() {
            guard let from = texture(of: image, plane, format), let to = texture(of: output, plane, format),
                  let source = CVMetalTextureGetTexture(from), let destination = CVMetalTextureGetTexture(to) else { return nil }
            used += [from, to]
            filter.encode(commandBuffer: buffer, sourceTexture: source, destinationTexture: destination)
        }
        buffer.commit()
        withExtendedLifetime(used) { buffer.waitUntilCompleted() }
        CVBufferPropagateAttachments(image, output)
        return buffer.status == .completed ? output : nil
    }

    private func texture(of image: CVImageBuffer, _ plane: Int, _ format: MTLPixelFormat) -> CVMetalTexture? {
        var texture: CVMetalTexture?
        let usage = [kCVMetalTextureUsage: MTLTextureUsage([.shaderRead, .shaderWrite]).rawValue] as CFDictionary
        CVMetalTextureCacheCreateTextureFromImage(
            nil, textures, image, usage, format, CVPixelBufferGetWidthOfPlane(image, plane),
            CVPixelBufferGetHeightOfPlane(image, plane), plane, &texture)
        return texture
    }
}
