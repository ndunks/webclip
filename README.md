# WebClip

WebClip is a simple, native GNOME app for annotating one image at a time. Open a screenshot or paste an image, add your annotations, then save it or copy it to the clipboard.

WebClip does not capture screenshots. Use GNOME's built-in screenshot tool to take one, then open or paste it into WebClip.

![WebClip image selection screen](assets/screenshots/1-startup-window.png)

![WebClip canvas editor](assets/screenshots/2-canvas-editor.png)

## Features

- Open a file, choose a recent screenshot, or paste an image from the clipboard.
- Add drawings, shapes, text, highlights, pixelation, or blur.
- Save the result or copy it as a PNG.
- Follow the system light or dark style.

## Technology

- Rust edition 2021 or newer
- GTK 4
- libadwaita 1
- Cairo through the Rust Cairo bindings
- Cargo build system

## Development Setup

WebClip is best developed from a Linux user account. It does not require root privileges.

### Debian / Ubuntu Dependencies

```bash
sudo apt update
sudo apt install -y \
  build-essential pkg-config curl \
  libgtk-4-dev libadwaita-1-dev \
  libgdk-pixbuf-2.0-dev libcairo2-dev
```

### Install Rust

```bash
curl --proto '=https' --tlsv1.2 -sSf https://rustup.rs | sh
source "$HOME/.cargo/env"
```

Activate the stable toolchain and verify it:

```bash
rustup default stable
rustc --version
cargo --version
```

### Build and Run

```bash
cargo build
cargo run
```

Release build:

```bash
cargo build --release
./target/release/webclip
```

### Install for the Current User

```bash
./install.sh
```

The installer places the executable in `~/.local/bin`, the desktop entry in
`${XDG_DATA_HOME:-~/.local/share}/applications`, and the app icon in the user's
`hicolor` icon theme. It does not require root access.

To remove the user-level installation:

```bash
./uninstall.sh
```

The bundled toolbar icons are from [Google Material Icons](https://github.com/google/material-design-icons),
licensed under the Apache License 2.0; see [the icon license](assets/icons/LICENSE).

### Useful Development Commands

```bash
cargo fmt --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test
cargo run -- path/to/screenshot.png
cargo run -- --help
```

### AppImage Release

```bash
./packaging/build-appimage.sh   # writes dist/WebClip-<version>-x86_64.AppImage
```

To publish: bump `version` in `Cargo.toml`, then push a matching tag:

```bash
git tag v0.1.0 && git push origin v0.1.0
```

The `Release` GitHub Actions workflow builds the AppImage on Ubuntu 24.04 and
attaches it to a GitHub release. Users download it, run `chmod +x WebClip-*.AppImage`,
and launch it (requires FUSE 2, or run with `--appimage-extract-and-run`).
