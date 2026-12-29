// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "scribe",
    platforms: [.macOS(.v15)],
    targets: [
        .executableTarget(name: "scribe", path: "Sources/scribe", swiftSettings: [.swiftLanguageMode(.v5)]),
    ]
)
