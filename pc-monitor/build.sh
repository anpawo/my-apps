#!/usr/bin/env bash
# Builds and ad-hoc signs dist/PC Monitor.app. Does not install: `./install.sh` does.
# Ad-hoc signed: it asks macOS for no permission, so no certificate has a grant to keep.
set -euo pipefail
cd "$(dirname "$0")"
APP="dist/PC Monitor.app"
swift run -c release check
swift build -c release --product pc-monitor
rm -rf "$APP"; mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$(swift build -c release --show-bin-path)/pc-monitor" "$APP/Contents/MacOS/PCMonitor"
cp Resources/Info.plist "$APP/Contents/"
cp Resources/AppIcon.icns Resources/probe.py "$APP/Contents/Resources/"
codesign --force --sign - "$APP"
echo "==> $APP"
