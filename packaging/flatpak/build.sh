#!/usr/bin/env bash
# Builds and installs the Flatpak of Updainium into the user installation.
# The app binary is built from this repository into stage/ when it is missing.
#
#   ./build.sh            build and install
#   ./build.sh --bundle   also create Updainium-<version>.flatpak for other machines
#
# Requirements: flatpak and flatpak-builder. The runtime and SDK (about 4 GB) are
# downloaded from Flathub on the first run into ~/.local/share/flatpak.
set -euo pipefail

APP_ID=com.livrasand.updainium
RUNTIME=org.gnome.Platform//51
SDK=org.gnome.Sdk//51
DIR=$(cd "$(dirname "$0")" && pwd)
cd "$DIR"

for tool in flatpak flatpak-builder; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "Missing: $tool"
    echo "  Debian, Ubuntu, Mint:  sudo apt install $tool"
    echo "  Fedora:                sudo dnf install $tool"
    echo "  Arch:                  sudo pacman -S $tool"
    exit 1
  fi
done

# Flathub as a user remote, so that everything below works without root.
if ! flatpak --user remotes --columns=name | grep -qx flathub; then
  flatpak --user remote-add --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
fi
flatpak --user install -y --noninteractive flathub "$RUNTIME" "$SDK"

if [[ ! -x "$DIR/stage/updainium" ]]; then
  echo "Building Updainium from source into stage/ (needs Node 22, Rust and the Tauri Linux dependencies)."
  (cd "$DIR/../.." && npm ci && npm run tauri -- build --no-bundle)
  mkdir -p "$DIR/stage/icons"
  cp "$DIR/../../src-tauri/target/release/updainium" "$DIR/stage/updainium"
  cp "$DIR/../../src-tauri/icons/32x32.png" "$DIR/../../src-tauri/icons/128x128.png" \
    "$DIR/../../src-tauri/icons/128x128@2x.png" "$DIR/stage/icons/"
fi

builder_args=(--user --install --force-clean --repo="$DIR/ostree-repo")
# flatpak-builder protects finished files with FUSE. Without a FUSE device that fails,
# so fall back to building without this protection.
if [[ ! -e /dev/fuse ]]; then
  echo "No /dev/fuse: building without rofiles-fuse protection."
  builder_args+=(--disable-rofiles-fuse)
fi
flatpak-builder "${builder_args[@]}" build-dir "$APP_ID.json"

if [[ "${1:-}" == "--bundle" ]]; then
  manifest_value() { sed -n "s/^ *\"$1\": *\"\([^\"]*\)\".*/\1/p" "$DIR/$APP_ID.json" | head -n 1; }
  version=$(manifest_value version)
  branch=$(manifest_value branch)
  flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
    "$DIR/ostree-repo" "$DIR/Updainium-$version.flatpak" "$APP_ID" "${branch:-master}"
  echo
  echo "Bundle: $DIR/Updainium-$version.flatpak"
  echo "Install it elsewhere with: flatpak install --user Updainium-$version.flatpak"
fi

echo
echo "Start with: flatpak run $APP_ID"
