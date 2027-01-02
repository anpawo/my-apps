#!/usr/bin/env bash
# Builds dist/Tally.app (Tauri, ad-hoc signed). Does not install: `./install.sh` does.
set -euo pipefail
cd "$(dirname "$0")"
node tests/logic.mjs
(cd src-tauri && build-stack npx --yes @tauri-apps/cli build --bundles app)
rm -rf dist; mkdir -p dist
cp -R "src-tauri/target/release/bundle/macos/Tally.app" dist/
codesign --force --deep --sign - "dist/Tally.app"
echo "==> dist/Tally.app"
