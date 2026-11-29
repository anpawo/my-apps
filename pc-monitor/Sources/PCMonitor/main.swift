import AppKit
import PCCore
import SwiftUI

/// `pc-monitor --render out.png`: reads the PC once and draws the window into a PNG, with no window shown.
@MainActor
func render(to path: String, width: CGFloat) async {
    let store = Store()
    await store.refresh()
    // A second reading gives the download speeds.
    try? await Task.sleep(for: .seconds(refreshSeconds))
    await store.refresh()
    let view = Monitor(store: store).frame(width: width).background(Color(nsColor: .windowBackgroundColor))
        .environment(\.colorScheme, .light)
    let host = NSHostingView(rootView: view)
    host.appearance = NSAppearance(named: .aqua)
    host.frame = NSRect(origin: .zero, size: host.fittingSize)
    host.layoutSubtreeIfNeeded()
    guard let rep = host.bitmapImageRepForCachingDisplay(in: host.bounds) else { exit(1) }
    host.cacheDisplay(in: host.bounds, to: rep)
    guard let png = rep.representation(using: .png, properties: [:]) else { exit(1) }
    try? png.write(to: URL(fileURLWithPath: path))
    print("wrote \(path) \(Int(host.bounds.width))x\(Int(host.bounds.height))")
}

struct MonitorWindow: View {
    @StateObject var store = Store()
    let timer = Timer.publish(every: refreshSeconds, on: .main, in: .common).autoconnect()
    var body: some View {
        ScrollView { Monitor(store: store) }
            .frame(minWidth: 640, idealWidth: 860, minHeight: 420, idealHeight: 900)
            .task { await store.refresh() }
            .onReceive(timer) { _ in Task { await store.refresh() } }
    }
}

struct PCMonitorApp: App {
    var body: some Scene {
        WindowGroup("PC Monitor") { MonitorWindow() }
            .defaultSize(width: 860, height: 900)
    }
}

let args = CommandLine.arguments
if let i = args.firstIndex(of: "--render"), i + 1 < args.count {
    let width = args.firstIndex(of: "--width").flatMap { $0 + 1 < args.count ? Double(args[$0 + 1]) : nil } ?? 860
    _ = NSApplication.shared
    Task { @MainActor in
        await render(to: args[i + 1], width: CGFloat(width))
        exit(0)
    }
    RunLoop.main.run()
} else {
    PCMonitorApp.main()
}
