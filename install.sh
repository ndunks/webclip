#!/usr/bin/env bash
set -euo pipefail

project_dir="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
bin_dir="$HOME/.local/bin"
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
applications_dir="$data_dir/applications"
icon_dir="$data_dir/icons/hicolor/scalable/apps"
target_dir="${CARGO_TARGET_DIR:-$project_dir/target}"

if [[ "$target_dir" != /* ]]; then
    target_dir="$project_dir/$target_dir"
fi

if ! command -v cargo >/dev/null 2>&1; then
    printf 'Cargo is required to build WebClip. Install Rust and try again.\n' >&2
    exit 1
fi

cd "$project_dir"
cargo build --manifest-path "$project_dir/Cargo.toml" --release

install -d "$bin_dir" "$applications_dir" "$icon_dir"
install -m 755 "$target_dir/release/webclip" "$bin_dir/webclip"
install -m 644 "$project_dir/assets/webclip.svg" \
    "$icon_dir/io.github.ndunks.WebClip.svg"

if command -v gtk4-update-icon-cache >/dev/null 2>&1; then
    icon_cache_command=gtk4-update-icon-cache
elif command -v gtk-update-icon-cache >/dev/null 2>&1; then
    icon_cache_command=gtk-update-icon-cache
else
    icon_cache_command=
fi

if [[ -z "$icon_cache_command" ]] || ! "$icon_cache_command" -f -t "$data_dir/icons/hicolor"; then
    printf 'Warning: Could not refresh the icon cache; the app icon may not appear until it is refreshed.\n' >&2
fi

desktop_exec="$bin_dir/webclip"
desktop_exec="${desktop_exec//\\/\\\\}"
desktop_exec="${desktop_exec//\"/\\\"}"
desktop_tmp="$applications_dir/io.github.ndunks.WebClip.desktop.tmp"
while IFS= read -r line; do
    if [[ "$line" == Exec=* ]]; then
        printf 'Exec="%s" %%F\n' "$desktop_exec"
    else
        printf '%s\n' "$line"
    fi
done < "$project_dir/assets/webclip.desktop" > "$desktop_tmp"
chmod 644 "$desktop_tmp"
mv -f "$desktop_tmp" "$applications_dir/io.github.ndunks.WebClip.desktop"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$applications_dir" >/dev/null 2>&1 || true
fi

printf 'Installed WebClip for this user.\n'
printf '  Application: %s\n' "$bin_dir/webclip"
printf '  App menu:    %s\n' "$applications_dir/io.github.ndunks.WebClip.desktop"