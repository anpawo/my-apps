#!/usr/bin/env bash
# Builds, copies to ~/Applications (where Opener lists apps) and registers it with Launch Services; relaunches it
# if it was running (PCMonitor is the name of the Swift build it replaced).
set -euo pipefail
cd "$(dirname "$0")"
./build.sh
DEST="$HOME/Applications/PC Monitor.app"
WINDOW_UP_S=1  # time the new process takes to show its window and take the focus
running=false
for name in pc-monitor PCMonitor; do
  if pgrep -xq "$name"; then
    running=true
    osascript -e 'tell application id "com.mr.pc-monitor" to quit' || true
    while pgrep -xq "$name"; do sleep 0.2; done
  fi
done
rm -rf "$DEST"; mkdir -p "$HOME/Applications"; cp -R "dist/PC Monitor.app" "$DEST"
xattr -dr com.apple.quarantine "$DEST" 2>/dev/null || true
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$DEST"
if $running; then
  # The app brings itself forward when it starts: the app that was in front gets the focus back.
  front=$(lsappinfo info -only bundleid "$(lsappinfo front)" | sed -n 's/.*="\(.*\)"/\1/p')
  open -g "$DEST"
  until pgrep -xq pc-monitor; do sleep 0.2; done
  sleep "$WINDOW_UP_S"
  [ -n "$front" ] && osascript -e "tell application id \"$front\" to activate" >/dev/null || true
fi
echo "==> $DEST"
