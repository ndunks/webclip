# Agent Instructions

These instructions apply to the WebClip workspace.

## Mission

Build a small, native GNOME screenshot annotation app in Rust. Prioritize correctness, responsiveness, and maintainability over feature breadth.

## Required Behavior

1. On launch, show an image selection/start screen.
2. Show recent GNOME screenshot images from standard screenshot directories.
3. Support clipboard image input. Choose which is simpler: auto detect clipboard content or CTRL-V.
4. Open one image from a file or command-line argument.
5. Provide pen, line, arrow, rectangle, ellipse, text, highlight, and pixelation tools.
6. Provide Save to File, Copy to Clipboard, and Copy and Close actions.
7. Supports multiple image format (PNG/Webp), also when Copy to Clipboard.
8. For file-backed sources, Save should replace the source only when it is safe; otherwise save to a chosen destination.
9. Prompt for an unsaved exit only when annotations or edits exist.
10. Follow system light/dark preference and use libadwaita styling.
11. Produce one user-mode executable with no root requirement.

## Explicit Exclusions

Do not implement:

- Screenshot capture or screen recording.
- OCR or Tesseract integration.
- Image recoloring, color effects, filters, or batch effects.
- An account system, cloud storage, or network upload.
- A plugin system during the initial implementation.
- Electron, web views, Python, or a browser runtime.

## Architecture Rules

- Use GTK 4 and libadwaita widgets rather than custom title bars or marketing layouts.
- Use `GtkDrawingArea` or a single Cairo rendering surface for the annotation canvas.
- Keep source ownership, document state, annotation state, and export logic separate.
- Represent image coordinates independently from widget coordinates.
- Scale and pan annotations consistently when window or image size changes.
- Keep the image file and annotated export as separate states until save/export.
- Do not mutate the source file until an explicit save or replace action succeeds.
- Save atomically where possible and report filesystem failures clearly.

## Rust Guidance

- Use edition 2021 or newer.
- Keep public modules small and intentional.
- Prefer typed enums for tools and annotation kinds.
- Use `Rc<RefCell<_>>` only when GTK callbacks require shared state; seek cleaner `GObject` properties or controller callbacks first.
- Do not block the GTK main thread during file decoding or clipboard export.
- Propagate recoverable errors with `anyhow` or a project-specific error type.
- Avoid unsafe code unless a GTK binding or native API genuinely requires it.
- Run `cargo fmt`, `cargo test`, and `cargo clippy --all-targets --all-features -- -D warnings` after substantive changes.

## GTK/Adwaita Guidance

- Use `AdwApplication`, `AdwApplicationWindow`, `AdwHeaderBar`, `AdwToolbarView`, `AdwAlertDialog`, and native GTK file dialogs.
- Use system accent colors and theme tokens; do not hard-code separate light/dark application themes.
- Make controls keyboard and screen-reader friendly.
- Use GNOME conventions for desktop application IDs and desktop entry metadata.
- Support compact and normal window widths.
- Follow GNOME human interface conventions for icons and labels.

## Testing Requirements

Add tests for:

- Image-coordinate to widget-coordinate transforms.
- Annotation bounds and hit testing.
- Undo and redo state transitions.
- Dirty-state transitions.
- Recent screenshot discovery and sorting.
- Clipboard source detection.
- PNG export and source replacement behavior.
- Save conflict and write-failure handling.

GUI tests are secondary until core document and annotation logic is separated into testable Rust modules.

## Implementation Order

Implement in this order:

1. Window shell and system theme integration.
2. File opening and image decoding.
3. Startup picker, recent screenshots, and clipboard support.
4. Drawing surface and image scaling.
5. Pen, arrow, line, rectangle, ellipse, and text tools.
6. Pixelation tool.
7. Undo, redo, and dirty state.
8. Save, copy, copy-and-close, and unsaved exit.
9. Desktop integration and packaging metadata.

Do not broaden scope until the core annotation/export loop works.

## Validation Before Completion

A feature is complete only when:

- `cargo fmt --check` passes.
- `cargo test` passes.
- `cargo clippy --all-targets --all-features -- -D warnings` passes.
- The app starts in both light and dark themes.
- Opening, editing, copying, saving, and closing can be exercised without a terminal.
- The executable is a normal user-owned binary and has no privileged setup requirement.
