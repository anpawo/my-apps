#!/usr/bin/env bash
# Checks the page headlessly, then builds dist/PC Monitor.app (Tauri, ad-hoc signed). Does not install: `./install.sh` does.
set -euo pipefail
cd "$(dirname "$0")"
node tests/ui.mjs
(cd src-tauri && build-stack npx --yes @tauri-apps/cli build --bundles app)
rm -rf dist; mkdir -p dist
cp -R "src-tauri/target/release/bundle/macos/PC Monitor.app" dist/
codesign --force --deep --sign - "dist/PC Monitor.app"
echo "==> dist/PC Monitor.app"
