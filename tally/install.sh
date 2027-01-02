#!/usr/bin/env bash
# Checks the page headlessly, builds, copies to ~/Applications and relaunches it behind the app in front if it was running.
set -euo pipefail
cd "$(dirname "$0")"
node tests/ui.mjs
./build.sh
DEST="$HOME/Applications/Tally.app"
running=false
if pgrep -xq tally; then
  running=true
  osascript -e 'tell application id "com.mr.tally" to quit'
  while pgrep -xq tally; do sleep 0.2; done
fi
rm -rf "$DEST"; mkdir -p "$HOME/Applications"; cp -R "dist/Tally.app" "$DEST"
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$DEST"
if $running; then open -g "$DEST"; fi
echo "==> $DEST"
