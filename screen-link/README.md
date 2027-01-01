# screen-link

![Screen Link's icon: two displays side by side, white on a dark tile](docs/icon.png)

A second screen for a Mac with no cable to it: the screen is plugged into another computer on the home network, and the
Mac uses it as an ordinary display, to drag windows to and from.

Opening the app connects it, quitting disconnects it. Its menu bar icon turns the link on or off and puts the screen
above, left, right or below the Mac's; System Settings → Displays places it more finely, and macOS remembers it.

A window maximized on that screen takes the size it has on the Mac, centred, or 10% more, or a free quarter of the
screen so four fit, or the whole screen: the menu chooses. A window alone on that screen goes to its middle. Full screen
is left alone.

## How

- **The display:** a virtual one, through CoreGraphics' private `CGVirtualDisplay` (as [DeskPad](https://github.com/Stengo/DeskPad) does).
- **The size:** the display has more points than the screen has pixels, so everything looks 15% bigger than on the Mac; the
  picture is reduced on the Mac's GPU.
- **The picture:** ScreenCaptureKit, encoded in H.264 by the Mac's video chip, up to 60 frames a second.
- **The other computer:** NixOS with an NVIDIA card, where `mpv` draws straight on the screen, with no desktop running.
  Its address is in `Sources/ScreenLink/Player.swift`; ssh needs a key, and `sudo` without a password.

The display only appears once the other computer answers. If the link drops, its windows come back to the Mac and the
app tries again every 5 seconds.

## Install

```sh
./install.sh
```

macOS asks for Screen Recording (the app reads the virtual display), Local Network (it sends it) and Accessibility (it
resizes maximized windows).
