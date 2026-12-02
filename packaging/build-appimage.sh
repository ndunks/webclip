#!/usr/bin/env bash
# Builds WebClip-<version>-x86_64.AppImage in ./dist. Run on Ubuntu 24.04 or newer
# (needs libgtk-4-dev, libadwaita-1-dev, librsvg2-common, file, wget, patchelf).
set -euo pipefail

root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

arch="$(uname -m)"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
tools="$root/target/appimage-tools"
appdir="$root/target/AppDir"
app_id=io.github.ndunks.WebClip

cargo build --release --locked

mkdir -p "$tools" dist
fetch() { [[ -x "$tools/$2" ]] || { wget -q -O "$tools/$2" "$1" && chmod +x "$tools/$2"; }; }
fetch "https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-$arch.AppImage" "linuxdeploy-$arch.AppImage"
fetch "https://raw.githubusercontent.com/linuxdeploy/linuxdeploy-plugin-gtk/master/linuxdeploy-plugin-gtk.sh" "linuxdeploy-plugin-gtk.sh"

rm -rf "$appdir"
sed 's/^Exec=.*/Exec=webclip %F/' assets/webclip.desktop > "$tools/$app_id.desktop"

export PATH="$tools:$PATH"
export DEPLOY_GTK_VERSION=4
export APPIMAGE_EXTRACT_AND_RUN=1
export LINUXDEPLOY_OUTPUT_VERSION="$version"
export OUTPUT="dist/WebClip-$version-$arch.AppImage"

"$tools/linuxdeploy-$arch.AppImage" \
    --appdir "$appdir" \
    --executable target/release/webclip \
    --desktop-file "$tools/$app_id.desktop" \
    --icon-file assets/webclip.svg \
    --icon-filename "$app_id" \
    --plugin gtk \
    --output appimage

echo "Built $OUTPUT"
