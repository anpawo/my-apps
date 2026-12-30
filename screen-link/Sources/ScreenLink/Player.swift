import Foundation

/// mpv on the tower, drawing straight on the screen plugged into it, fed through ssh.
final class Player {
    private static let host = "mr-msi"
    private static let address = "192.168.0.9"  // straight over the home network: the tailnet proxy adds delay
    private static let ready = "ready"
    // Decoding on the GPU takes 340 MB of its memory and a quarter of the CPU time.
    // A fixed unit name lets a new start end a player left behind by a dropped link.
    private static let command = """
        mpv=$(nix build --no-link --print-out-paths --inputs-from /etc/nixos nixpkgs#mpv-unwrapped^out </dev/null) || exit 1
        sudo -n systemctl stop screen-link 2>/dev/null </dev/null
        echo \(ready)
        exec sudo -n systemd-run --quiet --pipe --collect --unit=screen-link \
        "$mpv/bin/mpv" --no-config --no-audio --no-input-terminal --msg-level=all=error \
        --vo=gpu --gpu-context=drm --hwdec=nvdec --swapchain-depth=1 --drm-mode=1920x1080@60 \
        --profile=low-latency --untimed --no-correct-pts \
        --vd-lavc-o=flags=+low_delay --demuxer-lavf-format=h264 -
        """

    private let ssh = Process()
    private let input = Pipe()
    var video: FileHandle { input.fileHandleForWriting }

    /// Both are called on the main queue; `onEnd` once, however the link ends.
    init(onReady: @escaping () -> Void, onEnd: @escaping () -> Void) throws {
        ssh.executableURL = URL(fileURLWithPath: "/usr/bin/ssh")
        ssh.arguments = [
            "-T", "-o", "BatchMode=yes", "-o", "ConnectTimeout=5", "-o", "ServerAliveInterval=5",
            "-o", "ProxyCommand=none", "-o", "HostName=\(Self.address)", "-o", "HostKeyAlias=\(Self.host)",
            Self.host, Self.command,
        ]
        let output = Pipe()
        ssh.standardInput = input
        ssh.standardOutput = output
        output.fileHandleForReading.readabilityHandler = { handle in
            let data = handle.availableData
            if data.isEmpty { handle.readabilityHandler = nil }
            if String(decoding: data, as: UTF8.self).contains(Self.ready) { DispatchQueue.main.async(execute: onReady) }
        }
        ssh.terminationHandler = { _ in DispatchQueue.main.async(execute: onEnd) }
        try ssh.run()
    }

    func stop() {
        try? video.close()
        ssh.terminate()
    }
}
