#!/usr/bin/env bash
# Builds, copies to ~/apps (else ~/Applications) and opens it. No login agent: the link runs while the app is open.
set -euo pipefail
APPS="$HOME/apps"; [ -d "$APPS" ] || APPS="$HOME/Applications"
cd "$(dirname "$0")"
./build.sh
pkill -x "Screen Link" 2>/dev/null && sleep 1 || true
rm -rf "$APPS/Screen Link.app"; cp -R "dist/Screen Link.app" "$APPS/"
# Without CLAUDE_PID, or Fleet ends the app with the session that installed it.
env -u CLAUDE_PID open -g "$APPS/Screen Link.app"
