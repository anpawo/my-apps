// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "pc-monitor",
    platforms: [.macOS(.v15)],
    targets: [
        // The snapshot, the fit between jobs, the Mac-side processes: no AppKit, so `check` runs it headless.
        .target(name: "PCCore", path: "Sources/PCCore", swiftSettings: [.swiftLanguageMode(.v5)]),
        .executableTarget(name: "pc-monitor", dependencies: ["PCCore"], path: "Sources/PCMonitor",
                          swiftSettings: [.swiftLanguageMode(.v5)]),
        // `swift test` runs nothing without Xcode (no XCTest runner in the CLT): `swift run check`.
        .executableTarget(name: "check", dependencies: ["PCCore"], path: "Sources/check",
                          swiftSettings: [.swiftLanguageMode(.v5)]),
    ]
)
