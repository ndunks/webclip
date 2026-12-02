# WebClip Implementation Protocol

This document defines implementation phases and acceptance criteria for the WebClip Rust/GTK4 application.

## 1. Project Identity

- Application name: WebClip
- Binary name: `webclip`
- Desktop ID: `org.example.WebClip` until a final maintainers-controlled reverse-DNS ID is chosen
- Language: Rust
- UI toolkit: GTK 4 + libadwaita
- Render toolkit: Cairo
- Build tool: Cargo
- Distribution goal: a single native executable for normal user accounts

## 2. Core Data Model

### Document

```text
Document {
    source: Source
    image: DecodedImage
    annotations: Vec<Annotation>
    undo_stack: Vec<DocumentSnapshot>
    redo_stack: Vec<DocumentSnapshot>
    dirty: bool
}
```

`Source` is one of:

```text
File { path: PathBuf }
Clipboard
NewUntitled
```

For file-backed sources, retain the original path and compare exported output to the original before replacing it.

### Annotation

Use a tagged enum:

```text
enum Annotation {
    Pen(PenAnnotation),
    Line(LineAnnotation),
    Arrow(ArrowAnnotation),
    Rectangle(RectangleAnnotation),
    Ellipse(EllipseAnnotation),
    Text(TextAnnotation),
    Highlight(HighlightAnnotation),
    Pixelate(PixelateAnnotation),
}
```

Store point and size values in original image coordinates, not widget coordinates.

### Tool State

Keep separate state for:

- Active tool.
- Active primary color.
- Active fill mode.
- Stroke width.
- Font family and size.
- Text insertion cursor.
- Active drag gesture.
- Zoom level if viewport zoom is added.

## 3. Source Discovery

When the app starts:

1. Determine GNOME screenshot directories.
2. Check `XDG_PICTURES_DIR` and `XDG_SCREENSHOTS_DIR` when available.
3. Check `$HOME/Pictures/Screenshots`.
4. Check `$HOME/Pictures` only as a fallback, without recursively scanning the home directory.
5. Filter supported image formats.
6. Sort by modification time, newest first.
7. Limit the initial recent list to a reasonable count, such as 12 or 20.

Supported initial formats:

- PNG
- JPEG
- WebP

Do not attempt format conversion until an image is opened successfully.

## 4. Startup Flow

The startup page has three entry points:

- Choose an image file.
- Open a recent GNOME screenshot.
- Paste an image from the clipboard.

If no clipboard image is available, disable or hide that entry.

A file or clipboard passed on launch bypasses the startup page and opens the editor directly.

## 5. Canvas Flow

The canvas must:

- Load the original image at full resolution.
- Fit it inside the available viewport.
- Preserve aspect ratio.
- Map pointer coordinates from widget space to image space.
- Render annotations over the image without rewriting the source buffer.
- Redraw continuously during drag gestures.
- Mark the document dirty after gesture completion, not every pointer motion.

All destructive export operations must use a separate rendered buffer.

## 6. Annotation Rendering

Rendering order:

1. Original image.
2. Existing annotations, ordered newest to oldest or oldest to newest consistently.
3. Active unfinished annotation.
4. Selection handles only in editing mode.

Use Cairo for strokes and fills. Pixelation must sample original pixels and redraw only inside the selected region.

The text tool must support:

- Font selection.
- Size selection.
- Primary text color.
- Optional text background.
- Multiline input.
- Keyboard editing without a GTK text area being confused with canvas gestures.

## 7. Interaction Contract

Mouse, trackpad, and keyboard:

- Left pointer drag creates an annotation.
- Escape cancels an unfinished annotation or closes an active dialog.
- Ctrl+Z undoes.
- Ctrl+Shift+Z or Ctrl+Y redoes.
- Ctrl+S saves.
- Ctrl+Shift+S or Save As chooses a destination.
- Ctrl+C copies when no text field owns the shortcut.
- Ctrl+O opens a file.
- Ctrl+W closes, with dirty-state confirmation.

Selection and text editing can be separate from annotation drawing in later iterations. The minimum viable editor should support undo, redo, and delete of the active annotation.

## 8. Save Contract

`Save to File` behavior:

- File source: render to a temporary file in the destination directory, then atomically replace the source where supported.
- Untitled or clipboard source: open Save As.
- PNG, JPEG, and WebP are supported output formats; use PNG by default for lossless annotations.
- A saved document becomes clean.
- Failure keeps the document dirty and displays a recoverable error.

`Save Replace` should be shown for file-backed sources as a replacement of the original. `Save to File` may be used as a neutral label if the UI can state the destination clearly.

## 9. Clipboard Contract

Clipboard image detection:

- Check for MIME types containing `image/`.
- Decode clipboard textures or image MIME payloads through GDK/GDK-Pixbuf.
- Mark the resulting document as untitled.

Copy result:
- add multiple buttons for it, eg: Copy as PNG, Copy as WEBP
- Render at original image resolution.
- Encode image in memory when possible or in a temporary image surface.
- Set the GDK clipboard image/texture or equivalent supported image format payload.
- Copy and close returns to the previous shell state after the clipboard is populated.

Do not copy a low-resolution preview.

## 10. Exit Contract

Before close:

- If clean, close immediately.
- If dirty and source is clipboard or untitled, offer Save As, Copy and Close, Discard, and Cancel.
- If dirty and source is file-backed, offer Save, Discard, and Cancel.
- Cancel must keep the window open.
- If Copy and Close succeeds, close immediately.

Use libadwaita alert dialogs. Do not implement destructive confirmation as an ad-hoc question dialog.

## 11. User Interface

### Startup Window

Select image to edit:

- First item, display clipboard content if possible.
- Next items: display recent images from screenshots directory, (show 4 items if no clipboard image)
- Open file dialog or "Blank" with common resolution sizes.
- If user press CTRL-V, load it from clipboard.
- Add note about CTRL-V support in UI.

### Editor Window

Header bar:

- Window title: filename or `Clipboard Content` or `New Clip`
- Clear: Clear all edits
- Copy buttons: as PNG or WEBP
- Split or standalone Save button.

Left or compact toolbar:

- Select
- Pen
- Line
- Arrow
- Rectangle
- Ellipse
- Text
- Highlight
- Pixelate
- Undo
- Redo

The first implementation should avoid card-heavy layouts. The canvas should dominate the window and controls should remain dense and practical.

## 12. Packaging Contract

Initial implementation:

- No installation script that requires `sudo`.
- No write access outside the user's directories.
- Desktop entry at `assets/webclip.desktop`.
- Icon at `assets/webclip.svg`.
- App ID in a stable GNOME-compatible form.

Later packaging:

- Deb package metadata.
- Optional AppImage build.

## 13. Acceptance Checklist

The implementation is accepted only when:

- A user can launch it and choose an image.
- A recent screenshot appears without global home-directory recursion.
- A clipboard image can be opened.
- Pen and shape tools render correctly at original and zoomed scales.
- Pixelation produces stable rectangular blocks.
- Undo and redo restore annotation state.
- Save replaces a file safely and reports errors.
- Copy copies an original-resolution rendered image.
- Copy and Close closes after clipboard copy succeeds.
- Unsaved close prompts appear only for real edits.
- Dark and light themes both work without custom theme switching.
- The binary runs under a normal user account.
