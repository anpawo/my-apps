#!/usr/bin/env bash
# Builds, copies Desk.app to ~/apps (else ~/Applications), puts the desks command on the PATH, and registers the
# LaunchAgent that holds the hotkeys from login on. Not `open -a`: an app opened from a Claude Code session inherits
# its environment, CLAUDE_PID included.
set -euo pipefail
cd "$(dirname "$0")"
APPS="$HOME/apps"; [ -d "$APPS" ] || APPS="$HOME/Applications"
LABEL="app.desk"
DEST="$APPS/Desk.app"
PLIST="$HOME/Library/LaunchAgents/$LABEL.plist"

./build.sh
launchctl bootout "gui/$UID/$LABEL" 2>/dev/null || true
rm -rf "$DEST"; mkdir -p "$APPS"; cp -R dist/Desk.app "$DEST"
# Login Items draws an agent with the icon of the file it runs, not of the app around it (only a Team ID links
# the two), so the binary carries the icon itself.
osascript -l JavaScript -e 'ObjC.import("AppKit"); function run(a) { $.NSWorkspace.sharedWorkspace.setIconForFileOptions($.NSImage.alloc.initWithContentsOfFile(a[0]), a[1], 0) }' \
  "$DEST/Contents/Resources/AppIcon.icns" "$DEST/Contents/MacOS/Desk" >/dev/null
mkdir -p "$HOME/.local/bin"; ln -sf "$DEST/Contents/MacOS/Desk" "$HOME/.local/bin/desks"
cat > "$PLIST" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>$LABEL</string>
	<key>ProgramArguments</key>
	<array>
		<string>$DEST/Contents/MacOS/Desk</string>
		<string>resident</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>KeepAlive</key>
	<true/>
	<key>ProcessType</key>
	<string>Interactive</string>
	<key>StandardErrorPath</key>
	<string>/tmp/desk.log</string>
</dict>
</plist>
EOF
launchctl bootstrap "gui/$UID" "$PLIST"
echo "==> $DEST: ⌥⌘← and ⌥⌘→ from now on, and desks on the PATH"
