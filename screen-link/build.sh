#!/usr/bin/env bash
# Builds and signs "dist/Screen Link.app". Does not install: `./install.sh` does.
# Signed with "Shot Self-Signed" (../screenshot/make-signing-identity.sh) if present, else ad-hoc,
# and an ad-hoc signature loses the Screen Recording grant at every rebuild.
set -euo pipefail
cd "$(dirname "$0")"
APP="dist/Screen Link.app"
swift run -c release check
swift build -c release --product screen-link
rm -rf "$APP"; mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$(swift build -c release --show-bin-path)/screen-link" "$APP/Contents/MacOS/Screen Link"
cp Resources/Info.plist "$APP/Contents/"
cp Resources/AppIcon.icns "$APP/Contents/Resources/"
if [[ "$(security find-identity -v -p codesigning)" == *"Shot Self-Signed"* ]]; then
  codesign --force --sign "Shot Self-Signed" "$APP"
else
  codesign --force --sign - "$APP"
fi
echo "==> $APP"
