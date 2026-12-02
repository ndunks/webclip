# WebClip

WebClip is a lightweight, native GNOME screenshot annotation application. It is intended to open one image at a time, add annotations, and then save or copy the result. Optimized to copy image from your clipboard to web based application.

## Product Scope

WebClip will:

- Start with an image picker.
- Show recent screenshots from GNOME screenshot directories.
- Accept an image from the clipboard.
- Accept image files passed through `HANDLES_OPEN` or command-line arguments.
- Annotate an image with pen, line, arrow, rectangle, ellipse, text, highlight, and pixelation tools.
- Save an edited file in place when opened from a file, or prompt for a new destination.
- Prompt before exiting when edits are unsaved.
- Copy the rendered result to the system clipboard.
- Copy the result and close immediately.
- Follow GNOME system light/dark style and accent settings.
- Build as one native user-mode executable.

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
