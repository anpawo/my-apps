import CoreGraphics
import ScreenLinkCore

func expect(_ holds: Bool, _ behaviour: String) {
    guard holds else { fatalError("FAILED: \(behaviour)") }
    print("ok: \(behaviour)")
}

let mac = CGRect(x: 0, y: 0, width: 1470, height: 956)
let size = CGSize(width: 1920, height: 1080)
for side in Side.allCases {
    let screen = CGRect(origin: side.origin(of: size, around: mac), size: size)
    expect(Side(of: screen, around: mac) == side, "a screen placed \(side) is read back as \(side)")
    expect(!screen.intersects(mac), "a screen placed \(side) does not overlap the Mac's")
    expect(screen.insetBy(dx: -1, dy: -1).intersects(mac), "a screen placed \(side) touches the Mac's, so the pointer can cross")
}
expect(Side(of: mac, around: mac) == nil, "a mirrored screen is on no side")
