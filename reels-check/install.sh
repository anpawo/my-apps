#!/usr/bin/env bash
# Builds reels-check, copies it with its download script to ~/.local/share/reels-check, and registers the hourly agent.
# Hourly because a run costs a folder listing when nothing is new, and a Reel saved at 10:20 is read at 11.
set -euo pipefail
cd "$(dirname "$0")"
LABEL="mac.reels"
BIN="$HOME/.local/bin"
SHARE="$HOME/.local/share/reels-check"
PLIST="$HOME/Library/LaunchAgents/$LABEL.plist"

swift build -c release
mkdir -p "$SHARE" "$BIN/agents"
cp "$(swift build -c release --show-bin-path)/reels-check" "$SHARE/reels-check.new"
mv "$SHARE/reels-check.new" "$SHARE/reels-check"
cp scripts/reels-fetch.py "$SHARE/"
# Login Items names the row after the program's file: without the link it would read `catchup`.
ln -sf /usr/bin/env "$BIN/agents/$LABEL"

cat > "$PLIST.new" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>$LABEL</string>
	<key>ProgramArguments</key>
	<array>
		<string>$BIN/agents/$LABEL</string>
		<string>$BIN/catchup</string>
		<string>$BIN/online</string>
		<string>$SHARE/reels-check</string>
	</array>
	<key>StartInterval</key>
	<integer>3600</integer>
	<key>RunAtLoad</key>
	<true/>
	<key>ProcessType</key>
	<string>Background</string>
	<key>LowPriorityIO</key>
	<true/>
	<key>Nice</key>
	<integer>5</integer>
	<key>StandardOutPath</key>
	<string>/tmp/reels-check.log</string>
	<key>StandardErrorPath</key>
	<string>/tmp/reels-check.log</string>
</dict>
</plist>
EOF
# A plist rewritten the same still makes macOS announce a new background item.
if cmp -s "$PLIST.new" "$PLIST"; then
	rm -f "$PLIST.new"
else
	mv "$PLIST.new" "$PLIST"
	launchctl bootout "gui/$UID/$LABEL" 2>/dev/null || true
fi
launchctl bootstrap "gui/$UID" "$PLIST" 2>/dev/null || true
echo "reels-check runs every hour, log in /tmp/reels-check.log"
