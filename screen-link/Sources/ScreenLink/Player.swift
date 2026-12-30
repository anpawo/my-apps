import Foundation

/// mpv on the tower, drawing straight on the screen plugged into it, fed through ssh.
final class Player {
    private static let host = "mr-msi"
    private static let address = "192.168.0.9"  // straight over the home network: the tailnet proxy adds delay
    private static let ready = "ready"
    private static let framesPerSecond = VirtualScreen.framesPerSecond
    // Decoding on the GPU takes 340 MB of its memory and a quarter of the CPU time.
    // A fixed unit name lets a new start end a player left behind by a dropped link.
    // Its script prints how many frames were shown: the raw stream has no clock, so mpv counts time in frames.
    private static let command = """
        script=~/.cache/screen-link.lua
        echo 'mp.observe_property("time-pos", "number", function(_, time)
            if time then io.write(math.floor(time * \(framesPerSecond) + 0.5) + 1, "\\n") io.flush() end
        end)' > $script
        mpv=$(nix build --no-link --print-out-paths --inputs-from /etc/nixos nixpkgs#mpv-unwrapped^out </dev/null) || exit 1
        sudo -n systemctl stop screen-link 2>/dev/null </dev/null
        echo \(ready)
        exec sudo -n systemd-run --quiet --pipe --collect --unit=screen-link \
        "$mpv/bin/mpv" --no-config --no-audio --no-input-terminal --msg-level=all=error \
        --vo=gpu --gpu-context=drm --hwdec=nvdec --swapchain-depth=1 --drm-mode=\(VirtualScreen.pixelsWide)x\(VirtualScreen.pixelsHigh)@\(framesPerSecond) \
        --profile=low-latency --untimed --no-correct-pts --container-fps-override=\(framesPerSecond) --script=$script \
        --vd-lavc-o=flags=+low_delay --demuxer-lavf-format=h264 -
        """

    private let ssh = Process()
    private let input = Pipe()
    var video: FileHandle { input.fileHandleForWriting }

    /// `onReady` and `onEnd` are called on the main queue, `onEnd` once, however the link ends. `onShown` is called
    /// from the reading thread, with the number of frames shown since the start.
    init(onReady: @escaping () -> Void, onShown: @escaping (Int) -> Void, onEnd: @escaping () -> Void) throws {
        ssh.executableURL = URL(fileURLWithPath: "/usr/bin/ssh")
        ssh.arguments = [
            "-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=5", "-o", "ServerAliveInterval=5",
            "-o", "ProxyCommand=none", "-o", "HostName=\(Self.address)", "-o", "HostKeyAlias=\(Self.host)",
            Self.host, Self.command,
        ]
        let output = Pipe()
        ssh.standardInput = input
        ssh.standardOutput = output
        var pending = Data()
        output.fileHandleForReading.readabilityHandler = { handle in
            let data = handle.availableData
            if data.isEmpty { handle.readabilityHandler = nil }
            pending += data
            while let end = pending.firstIndex(of: UInt8(ascii: "\n")) {
                let line = String(decoding: pending[..<end], as: UTF8.self)
                pending = Data(pending[pending.index(after: end)...])
                if line == Self.ready { DispatchQueue.main.async(execute: onReady) } else if let count = Int(line) { onShown(count) }
            }
        }
        ssh.terminationHandler = { _ in DispatchQueue.main.async(execute: onEnd) }
        try ssh.run()
    }

    func stop() {
        try? video.close()
        ssh.terminate()
    }
}
