#!/usr/bin/env bash
set -euo pipefail

DIR=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$DIR/../.." && pwd)
TOOLS=$(mktemp -d)
trap 'rm -rf "$TOOLS"' EXIT

git clone --depth 1 https://github.com/flatpak/flatpak-builder-tools.git "$TOOLS/fbt"
python3 -m venv "$TOOLS/venv"
"$TOOLS/venv/bin/pip" install -q aiohttp tomlkit pyyaml toml
"$TOOLS/venv/bin/pip" install -q "$TOOLS/fbt/node"

"$TOOLS/venv/bin/python3" "$TOOLS/fbt/cargo/flatpak-cargo-generator.py" \
  "$ROOT/src-tauri/Cargo.lock" -o "$DIR/cargo-sources.json"
"$TOOLS/venv/bin/flatpak-node-generator" npm "$ROOT/package-lock.json" -o "$DIR/node-sources.json"

echo "Updated $DIR/cargo-sources.json and $DIR/node-sources.json"
