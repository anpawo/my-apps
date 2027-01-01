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

let acer = CGRect(x: -225, y: -1050, width: 1920, height: 1050)
let macSize = CGSize(width: 1470, height: 923)
let same = WindowSize.sameAsMac.frame(for: acer, filling: acer, mac: macSize)
expect(same?.size == macSize, "a maximized window takes the size it has on the Mac")
expect(same.map(acer.contains) == true, "a resized window stays inside the screen")
expect(same.flatMap { WindowSize.sameAsMac.frame(for: $0, filling: acer, mac: macSize) } == nil, "a resized window is not resized again")
expect(WindowSize.slightlyLarger.frame(for: acer, filling: acer, mac: macSize)?.width == 1617, "slightly larger is 10% wider than on the Mac")
expect(WindowSize.wholeScreen.frame(for: acer, filling: acer, mac: macSize) == nil, "whole screen leaves maximized windows alone")
let half = CGRect(x: acer.minX, y: acer.minY, width: acer.width / 2, height: acer.height)
expect(WindowSize.sameAsMac.frame(for: half, filling: acer, mac: macSize) == nil, "a window on half the screen is left alone")

var placed: [CGRect] = []
for _ in 1...4 {
    WindowSize.quarter.frame(for: acer, filling: acer, mac: macSize, others: placed).map { placed.append($0) }
}
expect(placed.allSatisfy { $0.size == CGSize(width: 960, height: 525) && acer.contains($0) }, "a maximized window takes a quarter of the screen")
expect(placed.count == 4 && placed.indices.allSatisfy { i in placed[..<i].allSatisfy { $0.intersection(placed[i]).isEmpty } },
       "four maximized windows sit side by side without overlap")
expect(placed.allSatisfy { WindowSize.quarter.frame(for: $0, filling: acer, mac: macSize, others: placed) == nil }, "a window on a quarter stays there")
let taken = [placed[0], placed[1], placed[3]]
expect(WindowSize.quarter.frame(for: acer, filling: acer, mac: macSize, others: taken) == placed[2], "a maximized window takes the free quarter")
expect(same.flatMap { WindowSize.quarter.frame(for: $0, filling: acer, mac: macSize) } == placed[0], "a window centred by another size moves to a quarter")
expect(WindowSize.quarter.frame(for: half, filling: acer, mac: macSize) == nil, "a window on half the screen is not moved to a quarter")
