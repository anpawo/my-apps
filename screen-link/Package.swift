// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "screen-link",
    platforms: [.macOS(.v15)],
    targets: [
        // Where the screen goes around the Mac's: no AppKit, so `check` can run it headless.
        .target(name: "ScreenLinkCore", swiftSettings: [.swiftLanguageMode(.v5)]),
        .target(name: "VirtualDisplay", linkerSettings: [.linkedFramework("CoreGraphics")]),
        .executableTarget(name: "screen-link", dependencies: ["ScreenLinkCore", "VirtualDisplay"],
                          path: "Sources/ScreenLink", swiftSettings: [.swiftLanguageMode(.v5)]),
        // `swift test` runs nothing without Xcode (no XCTest runner in the CLT): `swift run check`.
        .executableTarget(name: "check", dependencies: ["ScreenLinkCore"], path: "Sources/check",
                          swiftSettings: [.swiftLanguageMode(.v5)]),
    ]
)
