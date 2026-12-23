// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "reels-check",
    platforms: [.macOS(.v14)],
    targets: [.executableTarget(name: "reels-check", swiftSettings: [.swiftLanguageMode(.v5)])]
)
