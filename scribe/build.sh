#!/usr/bin/env bash
# Builds, tests and signs dist/Scribe.app. Does not install: `./install.sh` does.
# Signed with a certificate when there is one: macOS ties the Accessibility and microphone grants to the signature,
# and an ad-hoc one changes with every build.
set -euo pipefail
cd "$(dirname "$0")"
APP="dist/Scribe.app"
IDENTITY="Shot Self-Signed"
# The speech engine is VCX's own, so a fix there reaches both apps; a clone of my-apps alone fetches it.
ENGINE="../../vcx/dictation"
if [ ! -d "$ENGINE" ]; then
  [ -d .build/vcx ] || git clone --depth 1 https://github.com/anpawo/vcx .build/vcx
  ENGINE=".build/vcx/dictation"
fi
(cd "$ENGINE" && swift build -c release)
swift build -c release --product scribe
rm -rf "$APP"; mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$(swift build -c release --show-bin-path)/scribe" "$APP/Contents/MacOS/Scribe"
cp "$ENGINE/.build/release/vcx-dictation" "$APP/Contents/MacOS/"
cp Resources/Info.plist "$APP/Contents/"
cp Resources/AppIcon.icns "$APP/Contents/Resources/"
"$APP/Contents/MacOS/Scribe" --selftest
SIGNER="-"
if [[ "$(security find-identity -v -p codesigning)" == *"$IDENTITY"* ]]; then SIGNER="$IDENTITY"; fi
for code in "$APP/Contents/MacOS/vcx-dictation" "$APP"; do
  # A keychain dialog would hold a script forever; give up after a minute.
  perl -e 'alarm 60; exec @ARGV' codesign --force --sign "$SIGNER" "$code"
done
echo "==> $APP"
