#!/usr/bin/env bash
# Builds, copies to ~/Applications (where Opener lists apps) and registers it with Launch Services; relaunches it
# if it was running.
set -euo pipefail
cd "$(dirname "$0")"
./build.sh
DEST="$HOME/Applications/PC Monitor.app"
running=false
if pgrep -xq PCMonitor; then
  running=true
  osascript -e 'tell application id "com.mr.pc-monitor" to quit' || true
  while pgrep -xq PCMonitor; do sleep 0.2; done
fi
rm -rf "$DEST"; mkdir -p "$HOME/Applications"; cp -R "dist/PC Monitor.app" "$DEST"
xattr -dr com.apple.quarantine "$DEST" 2>/dev/null || true
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$DEST"
if $running; then open "$DEST"; fi
echo "==> $DEST"
