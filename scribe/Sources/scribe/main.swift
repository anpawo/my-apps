import AppKit

setvbuf(stdout, nil, _IOLBF, 0)
let args = CommandLine.arguments
func value(of option: String) -> String? {
    args.firstIndex(of: option).flatMap { args.indices.contains($0 + 1) ? args[$0 + 1] : nil }
}

if args.contains("--selftest") { exit(MainActor.assumeIsolated { Check.selftest() } ? 0 : 1) }
if let recording = value(of: "--hear") { MainActor.assumeIsolated { Check.hear(recording) } }
if let folder = value(of: "--render-docs") {
    MainActor.assumeIsolated { Check.docs(into: URL(fileURLWithPath: folder)) }
    exit(0)
}

let app = NSApplication.shared
let delegate = App()
app.delegate = delegate
app.setActivationPolicy(.accessory)
app.run()
