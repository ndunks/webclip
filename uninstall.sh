#!/usr/bin/env bash
set -euo pipefail

bin_dir="$HOME/.local/bin"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
applications_dir="$data_dir/applications"
icon_dir="$data_dir/icons/hicolor/scalable/apps"

rm -f -- \
    "$bin_dir/webclip" \
    "$applications_dir/io.github.ndunks.WebClip.desktop" \
    "$icon_dir/io.github.ndunks.WebClip.svg"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$applications_dir" >/dev/null 2>&1 || true
fi

if command -v gtk4-update-icon-cache >/dev/null 2>&1; then
    icon_cache_command=gtk4-update-icon-cache
elif command -v gtk-update-icon-cache >/dev/null 2>&1; then
    icon_cache_command=gtk-update-icon-cache
else
    icon_cache_command=
fi

if [[ -n "$icon_cache_command" ]]; then
    "$icon_cache_command" -f -t "$data_dir/icons/hicolor" >/dev/null 2>&1 || true
fi

printf 'Uninstalled WebClip for this user.\n'