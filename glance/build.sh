#!/usr/bin/env bash
# Builds and signs dist/glance.app. Does not install: `./install.sh` does.
# Signed "Shot Self-Signed" when the keychain has it (screenshot/make-signing-identity.sh), else ad-hoc: an ad-hoc
# signature loses the Screen Recording grant at every rebuild.
set -euo pipefail
cd "$(dirname "$0")"
APP="dist/glance.app"
swift build -c release --product glance
rm -rf "$APP"; mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$(swift build -c release --show-bin-path)/glance" "$APP/Contents/MacOS/glance"
cp Resources/Info.plist "$APP/Contents/"
cp Resources/Glimpse.md "$APP/Contents/Resources/"
"$APP/Contents/MacOS/glance" --selftest
# Not a pipe into grep: under pipefail, grep -q closing early fails the test and the build falls back to ad-hoc.
if [[ "$(security find-identity -v -p codesigning)" == *"Shot Self-Signed"* ]]; then
  codesign --force --sign "Shot Self-Signed" "$APP"
else
  codesign --force --sign - "$APP"
fi
echo "==> $APP"
