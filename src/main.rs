mod canvas;
mod clipboard;
mod export;
mod recent;

use adw::prelude::*;
use canvas::{AnnotationCanvas, TextRequest, Tool};
use export::ImageFormat;
use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

const APP_ID: &str = "io.github.ndunks.WebClip";
const TOOL_ICONS: [(Tool, &str, &str); 11] = [
    (Tool::Select, "webclip-select-symbolic", "Select and move"),
    (Tool::Pen, "webclip-pen-symbolic", "Pen"),
    (Tool::Arrow, "webclip-arrow-symbolic", "Arrow"),
    (Tool::Line, "webclip-line-symbolic", "Line"),
    (Tool::Rectangle, "webclip-rectangle-symbolic", "Rectangle"),
    (Tool::Ellipse, "webclip-ellipse-symbolic", "Ellipse"),
    (Tool::Text, "webclip-text-symbolic", "Text"),
    (Tool::Number, "webclip-number-symbolic", "Number"),
    (Tool::Pixelate, "webclip-pixelate-symbolic", "Pixelate"),
    (Tool::Blur, "webclip-blur-symbolic", "Blur"),
    (Tool::Highlight, "webclip-highlight-symbolic", "Highlight"),
];

#[derive(Clone)]
struct AppSession {
    window: adw::ApplicationWindow,
    stack: gtk::Stack,
    status: gtk::Label,
    canvas: AnnotationCanvas,
    source_path: Rc<RefCell<Option<PathBuf>>>,
}

fn main() {
    gtk::gio::resources_register_include!("webclip.gresource")
        .expect("Failed to register application resources");
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gtk::gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    let session = Rc::new(RefCell::new(None));
    app.connect_activate({
        let session = session.clone();
        move |app| {
            let session = get_or_create_session(app, &session);
            session.window.present();
        }
    });
    app.connect_open({
        let session = session.clone();
        move |app, files, _| {
            let session = get_or_create_session(app, &session);
            if let Some(file) = files.first() {
                match file.path() {
                    Some(path) => open_image(&session, path),
                    None => set_error(&session, "The selected image is not a local file."),
                }
            }
            session.window.present();
        }
    });
    app.run();
}

fn get_or_create_session(
    app: &adw::Application,
    current: &Rc<RefCell<Option<AppSession>>>,
) -> AppSession {
    if let Some(session) = current.borrow().clone() {
        return session;
    }
    let session = build_ui(app);
    *current.borrow_mut() = Some(session.clone());
    session
}

fn build_ui(app: &adw::Application) -> AppSession {
    if let Some(display) = gtk::gdk::Display::default() {
        gtk::IconTheme::for_display(&display).add_resource_path("/io/github/ndunks/WebClip/icons");
    }
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("WebClip")
        .default_width(960)
        .default_height(680)
        .build();
    let close_guard = Rc::new(Cell::new(false));

    let header = adw::HeaderBar::new();
    let back_button = gtk::Button::builder()
        .icon_name("go-previous-symbolic")
        .tooltip_text("Back to image selection")
        .visible(false)
        .build();
    header.pack_start(&back_button);
    let open_button = gtk::Button::builder()
        .icon_name("document-open-symbolic")
        .tooltip_text("Open an image")
        .build();
    header.pack_start(&open_button);

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);

    let stack = gtk::Stack::new();
    stack.set_transition_type(gtk::StackTransitionType::Crossfade);

    let start_page = gtk::Box::new(gtk::Orientation::Vertical, 10);
    start_page.set_halign(gtk::Align::Fill);
    start_page.set_valign(gtk::Align::Center);
    start_page.set_margin_top(16);
    start_page.set_margin_bottom(16);
    start_page.set_margin_start(24);
    start_page.set_margin_end(24);

    let image_icon = gtk::Image::from_icon_name(APP_ID);
    image_icon.set_pixel_size(40);

    let title = gtk::Label::new(Some("Choose an image to edit"));
    title.add_css_class("title-1");

    let description = gtk::Label::new(Some(
        "Open an image or paste one from the clipboard with Ctrl+V.",
    ));
    description.add_css_class("dim-label");
    description.set_wrap(true);
    description.set_justify(gtk::Justification::Center);

    let choose_button = gtk::Button::builder()
        .label("Open Image")
        .icon_name("document-open-symbolic")
        .halign(gtk::Align::Center)
        .build();
    choose_button.add_css_class("suggested-action");

    let paste_button = gtk::Button::builder()
        .label("Paste Image")
        .icon_name("edit-paste-symbolic")
        .halign(gtk::Align::Center)
        .build();

    let status = gtk::Label::new(None);
    status.add_css_class("error");
    status.set_wrap(true);

    let canvas = AnnotationCanvas::new();
    let source_path = Rc::new(RefCell::new(None));

    start_page.append(&image_icon);
    start_page.append(&title);
    start_page.append(&description);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    actions.set_halign(gtk::Align::Center);
    actions.append(&choose_button);
    actions.append(&paste_button);
    start_page.append(&actions);

    let recent_title = gtk::Label::new(Some("Recent screenshots"));
    recent_title.add_css_class("heading");
    recent_title.set_halign(gtk::Align::Start);
    recent_title.set_margin_top(4);
    start_page.append(&recent_title);

    let recent_grid = gtk::FlowBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .row_spacing(12)
        .column_spacing(12)
        .max_children_per_line(4)
        .homogeneous(true)
        .hexpand(true)
        .build();
    refresh_recent_grid(
        &recent_grid,
        &window,
        &canvas,
        &stack,
        &status,
        &source_path,
    );
    start_page.append(&recent_grid);
    start_page.append(&status);

    let start_scroll = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&start_page)
        .build();
    stack.add_named(&start_scroll, Some("start"));

    let image_view = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(canvas.widget())
        .build();

    let editor_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let tool_row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    tool_row.add_css_class("toolbar");
    tool_row.set_halign(gtk::Align::Center);
    tool_row.set_margin_top(6);
    tool_row.set_margin_bottom(6);

    let mut group: Option<gtk::ToggleButton> = None;
    for (tool, icon, label) in TOOL_ICONS {
        let button = gtk::ToggleButton::builder()
            .icon_name(icon)
            .tooltip_text(label)
            .build();
        if let Some(group) = group.as_ref() {
            button.set_group(Some(group));
        } else {
            button.set_active(true);
            group = Some(button.clone());
        }
        let canvas_for_tool = canvas.clone();
        button.connect_toggled(move |button| {
            if button.is_active() {
                canvas_for_tool.set_tool(tool);
            }
        });
        tool_row.append(&button);
    }
    let color_button = gtk::ColorButton::new();
    color_button.set_title("Annotation color");
    color_button.set_tooltip_text(Some("Annotation color"));
    let default_color = gtk::gdk::RGBA::new(0.92, 0.18, 0.14, 1.0);
    color_button.set_rgba(&default_color);
    let canvas_for_color = canvas.clone();
    color_button.connect_color_set(move |button| {
        canvas_for_color.set_color(button.rgba());
    });
    tool_row.append(&color_button);

    let effects_button = gtk::MenuButton::builder()
        .icon_name("preferences-system-symbolic")
        .tooltip_text("Effect settings")
        .build();
    let effects_popover = gtk::Popover::new();
    let effects_panel = gtk::Box::new(gtk::Orientation::Vertical, 8);
    effects_panel.set_margin_top(12);
    effects_panel.set_margin_bottom(12);
    effects_panel.set_margin_start(12);
    effects_panel.set_margin_end(12);

    let blur_label = gtk::Label::new(Some("Blur radius"));
    blur_label.set_halign(gtk::Align::Start);
    let blur_scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 1.0, 40.0, 1.0);
    blur_scale.set_size_request(200, -1);
    blur_scale.set_draw_value(true);
    blur_scale.set_digits(0);
    blur_scale.set_value(10.0);
    let canvas_for_blur = canvas.clone();
    blur_scale.connect_value_changed(move |scale| {
        canvas_for_blur.set_blur_sigma(scale.value() as f32);
    });

    let opacity_label = gtk::Label::new(Some("Highlight opacity"));
    opacity_label.set_halign(gtk::Align::Start);
    let opacity_scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, 0.05, 0.9, 0.05);
    opacity_scale.set_size_request(200, -1);
    opacity_scale.set_draw_value(true);
    opacity_scale.set_digits(2);
    opacity_scale.set_value(0.35);
    let canvas_for_opacity = canvas.clone();
    opacity_scale.connect_value_changed(move |scale| {
        canvas_for_opacity.set_highlight_opacity(scale.value());
    });

    effects_panel.append(&blur_label);
    effects_panel.append(&blur_scale);
    effects_panel.append(&opacity_label);
    effects_panel.append(&opacity_scale);
    effects_popover.set_child(Some(&effects_panel));
    effects_button.set_popover(Some(&effects_popover));
    tool_row.append(&effects_button);

    let save_button = gtk::Button::builder()
        .icon_name("document-save-symbolic")
        .tooltip_text("Save (Ctrl+S)")
        .sensitive(false)
        .build();
    let copy_button = gtk::Button::builder()
        .label("Copy PNG")
        .icon_name("edit-copy-symbolic")
        .sensitive(false)
        .build();
    let canvas_for_copy = canvas.clone();
    let status_for_copy = status.clone();
    copy_button.connect_clicked(move |_| {
        copy_to_clipboard(&canvas_for_copy, &status_for_copy);
    });
    header.pack_end(&copy_button);
    header.pack_end(&save_button);

    let undo_button = gtk::Button::builder()
        .icon_name("edit-undo-symbolic")
        .tooltip_text("Undo (Ctrl+Z)")
        .sensitive(false)
        .build();
    let redo_button = gtk::Button::builder()
        .icon_name("edit-redo-symbolic")
        .tooltip_text("Redo (Ctrl+Shift+Z)")
        .sensitive(false)
        .build();
    let canvas_for_undo = canvas.clone();
    undo_button.connect_clicked(move |_| {
        canvas_for_undo.undo();
    });
    let canvas_for_redo = canvas.clone();
    redo_button.connect_clicked(move |_| {
        canvas_for_redo.redo();
    });
    tool_row.append(&gtk::Separator::new(gtk::Orientation::Vertical));
    tool_row.append(&undo_button);
    tool_row.append(&redo_button);

    canvas.connect_state_changed({
        let window = window.clone();
        let back_button = back_button.clone();
        let undo_button = undo_button.clone();
        let redo_button = redo_button.clone();
        let save_button = save_button.clone();
        let copy_button = copy_button.clone();
        move |dirty, can_undo, can_redo, has_image| {
            back_button.set_visible(has_image);
            undo_button.set_sensitive(can_undo);
            redo_button.set_sensitive(can_redo);
            save_button.set_sensitive(has_image);
            copy_button.set_sensitive(has_image);

            let title = window
                .title()
                .map(|title| title.to_string())
                .unwrap_or_else(|| "WebClip".to_string());
            let clean_title = title.strip_suffix(" *").unwrap_or(&title);
            let title = if dirty {
                format!("{clean_title} *")
            } else {
                clean_title.to_string()
            };
            window.set_title(Some(&title));
        }
    });
    editor_page.append(&tool_row);
    editor_page.append(&image_view);
    stack.add_named(&editor_page, Some("image"));

    toolbar.set_content(Some(&stack));
    window.set_content(Some(&toolbar));

    let return_to_start: Rc<dyn Fn()> = {
        let window = window.clone();
        let canvas = canvas.clone();
        let stack = stack.clone();
        let status = status.clone();
        let source_path = source_path.clone();
        let recent_grid = recent_grid.clone();
        Rc::new(move || {
            canvas.clear_image();
            *source_path.borrow_mut() = None;
            status.set_text("");
            window.set_title(Some("WebClip"));
            refresh_recent_grid(
                &recent_grid,
                &window,
                &canvas,
                &stack,
                &status,
                &source_path,
            );
            stack.set_visible_child_name("start");
        })
    };
    back_button.connect_clicked({
        let window = window.clone();
        let canvas = canvas.clone();
        let source_path = source_path.clone();
        let status = status.clone();
        move |_| {
            if canvas.is_dirty() {
                show_unsaved_dialog(
                    &window,
                    &canvas,
                    &source_path,
                    &status,
                    "Save your changes before returning to image selection?",
                    return_to_start.clone(),
                );
            } else {
                return_to_start();
            }
        }
    });

    let clipboard_texture = Rc::new(RefCell::new(None));
    let clipboard_generation = Rc::new(Cell::new(0u64));
    if let Some(display) = gtk::gdk::Display::default() {
        let clipboard = display.clipboard();
        refresh_clipboard(
            &clipboard,
            &paste_button,
            &clipboard_texture,
            &clipboard_generation,
        );

        let paste_button_for_change = paste_button.clone();
        let clipboard_texture_for_change = clipboard_texture.clone();
        let clipboard_generation_for_change = clipboard_generation.clone();
        clipboard.connect_changed(move |clipboard| {
            refresh_clipboard(
                clipboard,
                &paste_button_for_change,
                &clipboard_texture_for_change,
                &clipboard_generation_for_change,
            );
        });

        let clipboard_for_active = clipboard.clone();
        let paste_button_for_active = paste_button.clone();
        let clipboard_texture_for_active = clipboard_texture.clone();
        let clipboard_generation_for_active = clipboard_generation.clone();
        window.connect_is_active_notify(move |win| {
            if win.is_active() {
                refresh_clipboard(
                    &clipboard_for_active,
                    &paste_button_for_active,
                    &clipboard_texture_for_active,
                    &clipboard_generation_for_active,
                );
            }
        });
    } else {
        paste_button.set_sensitive(false);
    }

    let paste_image = {
        let window = window.clone();
        let canvas = canvas.clone();
        let stack = stack.clone();
        let status = status.clone();
        let paste_button = paste_button.clone();
        let clipboard_texture = clipboard_texture.clone();
        let source_path = source_path.clone();

        move || {
            if let Some(texture) = clipboard_texture.borrow().clone() {
                open_clipboard_texture(&window, &canvas, &stack, &status, &source_path, texture);
                return;
            }
            let Some(display) = gtk::gdk::Display::default() else {
                status.set_text("No image is available on the clipboard.");
                return;
            };
            let clipboard = display.clipboard();
            let window = window.clone();
            let canvas = canvas.clone();
            let stack = stack.clone();
            let status = status.clone();
            let paste_button = paste_button.clone();
            let clipboard_texture = clipboard_texture.clone();
            let source_path = source_path.clone();
            status.set_text("Checking clipboard…");
            gtk::glib::MainContext::default().spawn_local(async move {
                match clipboard::read_clipboard_texture(&clipboard).await {
                    Some(texture) => {
                        paste_button.set_sensitive(true);
                        *clipboard_texture.borrow_mut() = Some(texture.clone());
                        open_clipboard_texture(
                            &window,
                            &canvas,
                            &stack,
                            &status,
                            &source_path,
                            texture,
                        );
                    }
                    None => status.set_text("No image is available on the clipboard."),
                }
            });
        }
    };

    let open_image_dialog = {
        let window = window.clone();
        let canvas = canvas.clone();
        let stack = stack.clone();
        let status = status.clone();
        let source_path = source_path.clone();

        move || {
            let dialog = gtk::FileChooserNative::new(
                Some("Open Image"),
                Some(&window),
                gtk::FileChooserAction::Open,
                Some("Open"),
                Some("Cancel"),
            );
            let filter = gtk::FileFilter::new();
            filter.set_name(Some("Images (PNG, JPEG, GIF, WebP)"));
            filter.add_mime_type("image/png");
            filter.add_mime_type("image/jpeg");
            filter.add_mime_type("image/gif");
            filter.add_mime_type("image/webp");
            dialog.add_filter(&filter);

            let canvas = canvas.clone();
            let stack = stack.clone();
            let status = status.clone();
            let source_path = source_path.clone();
            let window = window.clone();
            dialog.connect_response(move |dialog, response| {
                if response == gtk::ResponseType::Accept {
                    match dialog.file().and_then(|file| file.path()) {
                        Some(path) => open_image_widgets(
                            &window,
                            &canvas,
                            &stack,
                            &status,
                            &source_path,
                            path,
                        ),
                        None => status.set_text("The selected file could not be accessed."),
                    }
                }
                dialog.destroy();
            });
            dialog.show();
        }
    };

    save_button.connect_clicked({
        let window = window.clone();
        let canvas = canvas.clone();
        let source_path = source_path.clone();
        let status = status.clone();
        move |_| save_document(&window, &canvas, &source_path, &status, false, None)
    });
    choose_button.connect_clicked({
        let open_image_dialog = open_image_dialog.clone();
        move |_| {
            open_image_dialog();
        }
    });
    open_button.connect_clicked({
        let open_image_dialog = open_image_dialog.clone();
        move |_| {
            open_image_dialog();
        }
    });
    paste_button.connect_clicked({
        let paste_image = paste_image.clone();
        move |_| {
            paste_image();
        }
    });

    canvas.connect_text_request({
        let window = window.clone();
        let canvas = canvas.clone();
        move |request| show_text_dialog(&window, &canvas, request)
    });

    let key_controller = gtk::EventControllerKey::new();
    key_controller.connect_key_pressed({
        let paste_image = paste_image.clone();
        let canvas = canvas.clone();
        let window = window.clone();
        let source_path = source_path.clone();
        let status = status.clone();
        move |_, key, _, modifiers| {
            let control = modifiers.contains(gtk::gdk::ModifierType::CONTROL_MASK);
            let shift = modifiers.contains(gtk::gdk::ModifierType::SHIFT_MASK);
            if control && key == gtk::gdk::Key::v {
                paste_image();
                gtk::glib::Propagation::Stop
            } else if control && (key == gtk::gdk::Key::z || key == gtk::gdk::Key::Z) {
                if shift {
                    canvas.redo();
                } else {
                    canvas.undo();
                }
                gtk::glib::Propagation::Stop
            } else if control && (key == gtk::gdk::Key::y || key == gtk::gdk::Key::Y) {
                canvas.redo();
                gtk::glib::Propagation::Stop
            } else if control && key == gtk::gdk::Key::s {
                save_document(&window, &canvas, &source_path, &status, shift, None);
                gtk::glib::Propagation::Stop
            } else if (key == gtk::gdk::Key::BackSpace || key == gtk::gdk::Key::Delete)
                && canvas.delete_selected()
            {
                gtk::glib::Propagation::Stop
            } else {
                gtk::glib::Propagation::Proceed
            }
        }
    });
    window.add_controller(key_controller);

    window.connect_close_request({
        let canvas = canvas.clone();
        let source_path = source_path.clone();
        let status = status.clone();
        let close_guard = close_guard.clone();
        move |window| {
            if close_guard.replace(false) {
                return gtk::glib::Propagation::Proceed;
            }
            if !canvas.is_dirty() {
                return gtk::glib::Propagation::Proceed;
            }
            let window_for_close = window.clone();
            let close_guard = close_guard.clone();
            let close: Rc<dyn Fn()> = Rc::new(move || {
                close_guard.set(true);
                window_for_close.close();
            });
            show_unsaved_dialog(
                window,
                &canvas,
                &source_path,
                &status,
                "Save your changes before closing WebClip?",
                close,
            );
            gtk::glib::Propagation::Stop
        }
    });

    window.present();
    AppSession {
        window,
        stack,
        status,
        canvas,
        source_path,
    }
}

fn open_image(session: &AppSession, path: PathBuf) {
    open_image_widgets(
        &session.window,
        &session.canvas,
        &session.stack,
        &session.status,
        &session.source_path,
        path,
    );
}

fn open_image_widgets(
    window: &adw::ApplicationWindow,
    canvas: &AnnotationCanvas,
    stack: &gtk::Stack,
    status: &gtk::Label,
    source_path: &Rc<RefCell<Option<PathBuf>>>,
    path: PathBuf,
) {
    status.set_text("Opening image…");
    let window = window.clone();
    let canvas = canvas.clone();
    let stack = stack.clone();
    let status = status.clone();
    let source_path = source_path.clone();
    let image_generation = canvas.image_generation();
    gtk::glib::MainContext::default().spawn_local(async move {
        let file = gtk::gio::File::for_path(&path);
        let result = async {
            let stream = file.read_future(gtk::glib::Priority::DEFAULT).await?;
            gdk_pixbuf::Pixbuf::from_stream_future(&stream).await
        }
        .await;

        if canvas.image_generation() != image_generation {
            return;
        }
        match result {
            Ok(pixbuf) => {
                canvas.set_image(pixbuf);
                *source_path.borrow_mut() = Some(path.clone());
                stack.set_visible_child_name("image");
                let title = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("WebClip");
                window.set_title(Some(title));
                status.set_text("");
            }
            Err(error) => status.set_text(&format!("Could not open image: {error}")),
        }
    });
}

fn open_clipboard_texture(
    window: &adw::ApplicationWindow,
    canvas: &AnnotationCanvas,
    stack: &gtk::Stack,
    status: &gtk::Label,
    source_path: &Rc<RefCell<Option<PathBuf>>>,
    texture: gtk::gdk::Texture,
) {
    status.set_text("Opening clipboard image…");
    let png = texture.save_to_png_bytes();
    let stream = gtk::gio::MemoryInputStream::from_bytes(&png);
    let window = window.clone();
    let canvas = canvas.clone();
    let stack = stack.clone();
    let status = status.clone();
    let source_path = source_path.clone();
    let image_generation = canvas.image_generation();
    gtk::glib::MainContext::default().spawn_local(async move {
        let result = gdk_pixbuf::Pixbuf::from_stream_future(&stream).await;
        if canvas.image_generation() != image_generation {
            return;
        }
        match result {
            Ok(pixbuf) => {
                if canvas.has_image() {
                    if !canvas.add_image_overlay(pixbuf) {
                        status.set_text("Could not paste clipboard image onto the canvas.");
                        return;
                    }
                } else {
                    canvas.set_image(pixbuf);
                    *source_path.borrow_mut() = None;
                    stack.set_visible_child_name("image");
                    window.set_title(Some("Clipboard Content"));
                }
                status.set_text("");
            }
            Err(error) => status.set_text(&format!("Could not open clipboard image: {error}")),
        }
    });
}

fn save_document(
    window: &adw::ApplicationWindow,
    canvas: &AnnotationCanvas,
    source_path: &Rc<RefCell<Option<PathBuf>>>,
    status: &gtk::Label,
    force_save_as: bool,
    after_save: Option<Rc<dyn Fn()>>,
) {
    if !canvas.has_image() {
        status.set_text("Open an image before saving.");
        return;
    }

    let path = source_path.borrow().clone();
    if !force_save_as && path.as_deref().is_some_and(has_supported_extension) {
        let path = path.unwrap();
        match save_to_path(canvas, &path) {
            Ok(()) => finish_save(window, canvas, source_path, status, path, after_save),
            Err(error) => status.set_text(&format!("Could not save image: {error}")),
        }
    } else {
        show_save_dialog(window, canvas, source_path, status, after_save);
    }
}

fn show_save_dialog(
    window: &adw::ApplicationWindow,
    canvas: &AnnotationCanvas,
    source_path: &Rc<RefCell<Option<PathBuf>>>,
    status: &gtk::Label,
    after_save: Option<Rc<dyn Fn()>>,
) {
    let dialog = gtk::FileChooserNative::new(
        Some("Save Annotated Image"),
        Some(window),
        gtk::FileChooserAction::Save,
        Some("Save"),
        Some("Cancel"),
    );
    dialog.set_current_name("Untitled.png");

    let png_filter = gtk::FileFilter::new();
    png_filter.set_name(Some("PNG image"));
    png_filter.add_mime_type("image/png");
    dialog.add_filter(&png_filter);
    let webp_filter = gtk::FileFilter::new();
    webp_filter.set_name(Some("WebP image"));
    webp_filter.add_mime_type("image/webp");
    dialog.add_filter(&webp_filter);
    let jpeg_filter = gtk::FileFilter::new();
    jpeg_filter.set_name(Some("JPEG image"));
    jpeg_filter.add_mime_type("image/jpeg");
    dialog.add_filter(&jpeg_filter);
    let gif_filter = gtk::FileFilter::new();
    gif_filter.set_name(Some("GIF image"));
    gif_filter.add_mime_type("image/gif");
    dialog.add_filter(&gif_filter);

    let window = window.clone();
    let canvas = canvas.clone();
    let source_path = source_path.clone();
    let status = status.clone();
    dialog.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            match dialog.file().and_then(|file| file.path()) {
                Some(path) => {
                    let path = normalized_save_path(path);
                    match save_to_path(&canvas, &path) {
                        Ok(()) => finish_save(
                            &window,
                            &canvas,
                            &source_path,
                            &status,
                            path,
                            after_save.clone(),
                        ),
                        Err(error) => status.set_text(&format!("Could not save image: {error}")),
                    }
                }
                None => status.set_text("The selected destination could not be accessed."),
            }
        }
        dialog.destroy();
    });
    dialog.show();
}

fn normalized_save_path(mut path: PathBuf) -> PathBuf {
    if !has_supported_extension(&path) {
        path.set_extension("png");
    }
    path
}

fn has_supported_extension(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "gif" | "webp"
            )
        })
}

fn save_to_path(canvas: &AnnotationCanvas, path: &std::path::Path) -> anyhow::Result<()> {
    let image = canvas.render_export()?;
    export::save_image(&image, path)
}

fn finish_save(
    window: &adw::ApplicationWindow,
    canvas: &AnnotationCanvas,
    source_path: &Rc<RefCell<Option<PathBuf>>>,
    status: &gtk::Label,
    path: PathBuf,
    after_save: Option<Rc<dyn Fn()>>,
) {
    *source_path.borrow_mut() = Some(path.clone());
    canvas.mark_saved();
    let title = path
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_else(|| "WebClip".to_string());
    window.set_title(Some(&title));
    status.set_text(&format!("Saved {}", path.display()));
    if let Some(after_save) = after_save {
        after_save();
    }
}

fn copy_to_clipboard(canvas: &AnnotationCanvas, status: &gtk::Label) {
    let rendered = match canvas.render_export_pixels() {
        Ok(rendered) => rendered,
        Err(error) => {
            status.set_text(&format!("Could not prepare clipboard image: {error}"));
            return;
        }
    };
    let Some(display) = gtk::gdk::Display::default() else {
        status.set_text("The system clipboard is unavailable.");
        return;
    };
    let clipboard = display.clipboard();
    let status = status.clone();
    status.set_text("Preparing clipboard image…");
    gtk::glib::MainContext::default().spawn_local(async move {
        let result = gtk::gio::spawn_blocking(move || {
            export::encode_rgba(
                rendered.width,
                rendered.height,
                &rendered.rgba,
                ImageFormat::Png,
            )
        })
        .await;

        let encoded = match result {
            Ok(Ok(encoded)) => encoded,
            Ok(Err(error)) => {
                status.set_text(&format!("Could not encode clipboard image: {error}"));
                return;
            }
            Err(error) => {
                status.set_text(&format!("Clipboard encoder failed: {error:?}"));
                return;
            }
        };
        let bytes = gtk::glib::Bytes::from_owned(encoded);
        let provider = gtk::gdk::ContentProvider::for_bytes("image/png", &bytes);
        if let Err(error) = clipboard.set_content(Some(&provider)) {
            status.set_text(&format!("Could not copy image: {error}"));
            return;
        }

        status.set_text("Copied PNG image to clipboard");
    });
}

fn show_unsaved_dialog(
    window: &adw::ApplicationWindow,
    canvas: &AnnotationCanvas,
    source_path: &Rc<RefCell<Option<PathBuf>>>,
    status: &gtk::Label,
    message: &str,
    proceed: Rc<dyn Fn()>,
) {
    let dialog = adw::AlertDialog::new(Some("Unsaved Changes"), Some(message));
    dialog.add_response("cancel", "Cancel");
    dialog.add_response("discard", "Discard");
    dialog.add_response("save", "Save");
    dialog.set_response_appearance("discard", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("save"));
    dialog.set_close_response("cancel");

    let window = window.clone();
    let canvas = canvas.clone();
    let source_path = source_path.clone();
    let status = status.clone();
    let parent = window.clone();
    dialog.choose(
        Some(&parent),
        None::<&gtk::gio::Cancellable>,
        move |response| match response.as_str() {
            "save" => save_document(
                &window,
                &canvas,
                &source_path,
                &status,
                false,
                Some(proceed),
            ),
            "discard" => proceed(),
            _ => {}
        },
    );
}

fn show_text_dialog(
    window: &adw::ApplicationWindow,
    canvas: &AnnotationCanvas,
    request: TextRequest,
) {
    let dialog = gtk::Dialog::builder()
        .title("Add Text")
        .transient_for(window)
        .modal(true)
        .default_width(360)
        .default_height(200)
        .build();
    dialog.add_button("Cancel", gtk::ResponseType::Cancel);
    dialog.add_button("Add", gtk::ResponseType::Accept);

    let text_view = gtk::TextView::builder()
        .wrap_mode(gtk::WrapMode::WordChar)
        .vexpand(true)
        .build();
    text_view.set_top_margin(12);
    text_view.set_bottom_margin(12);
    text_view.set_left_margin(12);
    text_view.set_right_margin(12);
    if let TextRequest::Edit(_, value) = &request {
        text_view.buffer().set_text(value);
    }
    dialog.content_area().append(&text_view);

    let canvas = canvas.clone();
    dialog.connect_response(move |dialog, response| {
        if response == gtk::ResponseType::Accept {
            let buffer = text_view.buffer();
            let (start, end) = buffer.bounds();
            let value = buffer.text(&start, &end, true).to_string();
            match request {
                TextRequest::Add(position) => canvas.add_text(position, value),
                TextRequest::Edit(index, _) => canvas.replace_text(index, value),
            }
        }
        dialog.close();
    });
    dialog.present();
}

fn refresh_recent_grid(
    grid: &gtk::FlowBox,
    window: &adw::ApplicationWindow,
    canvas: &AnnotationCanvas,
    stack: &gtk::Stack,
    status: &gtk::Label,
    source_path: &Rc<RefCell<Option<PathBuf>>>,
) {
    while let Some(child) = grid.first_child() {
        grid.remove(&child);
    }
    let recent_images = recent::recent_screenshots();
    if recent_images.is_empty() {
        let empty_recent = gtk::Label::new(Some("No recent screenshots found"));
        empty_recent.add_css_class("dim-label");
        empty_recent.set_halign(gtk::Align::Start);
        grid.insert(&empty_recent, -1);
    } else {
        for path in recent_images.into_iter().take(4) {
            let recent_button = gtk::Button::new();
            recent_button.add_css_class("flat");
            recent_button.set_tooltip_text(Some(&path.to_string_lossy()));
            let tile = gtk::Box::new(gtk::Orientation::Vertical, 6);
            let thumbnail = gtk::Picture::new();
            thumbnail.set_can_shrink(true);
            thumbnail.set_keep_aspect_ratio(true);
            thumbnail.set_size_request(200, 128);
            thumbnail.set_alternative_text(Some("Screenshot preview"));
            let filename = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("Screenshot");
            let name_label = gtk::Label::new(Some(filename));
            name_label.set_max_width_chars(24);
            name_label.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
            tile.append(&thumbnail);
            tile.append(&name_label);
            recent_button.set_child(Some(&tile));

            let image_path = path.clone();
            let window = window.clone();
            let canvas = canvas.clone();
            let stack = stack.clone();
            let status = status.clone();
            let source_path = source_path.clone();
            recent_button.connect_clicked(move |_| {
                open_image_widgets(
                    &window,
                    &canvas,
                    &stack,
                    &status,
                    &source_path,
                    image_path.clone(),
                );
            });
            load_thumbnail(&thumbnail, path);
            grid.insert(&recent_button, -1);
        }
    }
}

fn load_thumbnail(picture: &gtk::Picture, path: PathBuf) {
    let picture = picture.clone();
    gtk::glib::MainContext::default().spawn_local(async move {
        let file = gtk::gio::File::for_path(path);
        let result = async {
            let stream = file.read_future(gtk::glib::Priority::DEFAULT).await?;
            gdk_pixbuf::Pixbuf::from_stream_at_scale_future(&stream, 400, 256, true).await
        }
        .await;

        if let Ok(pixbuf) = result {
            let texture = gtk::gdk::Texture::for_pixbuf(&pixbuf);
            picture.set_paintable(Some(&texture));
        }
    });
}

fn refresh_clipboard(
    clipboard: &gtk::gdk::Clipboard,
    button: &gtk::Button,
    texture_state: &Rc<RefCell<Option<gtk::gdk::Texture>>>,
    generation: &Rc<Cell<u64>>,
) {
    let next_gen = generation.get().wrapping_add(1);
    generation.set(next_gen);
    let clipboard = clipboard.clone();
    let button = button.clone();
    let texture_state = texture_state.clone();
    let generation = generation.clone();
    gtk::glib::MainContext::default().spawn_local(async move {
        let texture = clipboard::read_clipboard_texture(&clipboard).await;
        if generation.get() != next_gen {
            return;
        }
        button.set_sensitive(texture.is_some());
        *texture_state.borrow_mut() = texture;
    });
}

fn set_error(session: &AppSession, message: &str) {
    session.window.set_title(Some("WebClip"));
    session.status.set_text(message);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_icons_are_embedded_and_available_as_symbolic_icons() {
        gtk::gio::resources_register_include!("webclip.gresource").unwrap();
        assert!(gtk::gio::resources_lookup_data(
            "/io/github/ndunks/WebClip/icons/scalable/apps/io.github.ndunks.WebClip.svg",
            gtk::gio::ResourceLookupFlags::NONE,
        )
        .is_ok());
        for (_, icon, _) in TOOL_ICONS {
            let path = format!("/io/github/ndunks/WebClip/icons/scalable/actions/{icon}.svg");
            assert!(
                gtk::gio::resources_lookup_data(&path, gtk::gio::ResourceLookupFlags::NONE).is_ok(),
                "Missing resource {path}"
            );
        }

        if gtk::init().is_ok() {
            let embedded_theme = gtk::IconTheme::new();
            embedded_theme.set_search_path(&[]);
            embedded_theme.add_resource_path("/io/github/ndunks/WebClip/icons");
            assert!(embedded_theme.has_icon(APP_ID));

            let display = gtk::gdk::Display::default().unwrap();
            let theme = gtk::IconTheme::for_display(&display);
            theme.add_resource_path("/io/github/ndunks/WebClip/icons");
            for (_, icon, _) in TOOL_ICONS {
                assert!(theme.has_icon(icon), "Icon theme cannot find {icon}");
                let paintable = theme.lookup_icon(
                    icon,
                    &[],
                    16,
                    1,
                    gtk::TextDirection::None,
                    gtk::IconLookupFlags::empty(),
                );
                assert!(paintable.is_symbolic(), "Icon {icon} is not symbolic");
                for color in [
                    gtk::gdk::RGBA::new(1.0, 0.0, 0.0, 1.0),
                    gtk::gdk::RGBA::WHITE,
                ] {
                    let snapshot = gtk::Snapshot::new();
                    paintable.snapshot_symbolic(&snapshot, 32.0, 32.0, &[color]);
                    let node = snapshot.to_node().expect("Icon should render");
                    let mut surface =
                        gtk::cairo::ImageSurface::create(gtk::cairo::Format::ARgb32, 32, 32)
                            .unwrap();
                    let context = gtk::cairo::Context::new(&surface).unwrap();
                    node.draw(&context);
                    drop(context);
                    let pixels = surface.data().unwrap();
                    let rendered = pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|pixel| u32::from_ne_bytes(*pixel))
                        .filter(|pixel| pixel >> 24 != 0)
                        .collect::<Vec<_>>();
                    assert!(!rendered.is_empty(), "Icon {icon} rendered blank");
                    if color == gtk::gdk::RGBA::WHITE {
                        assert!(
                            rendered.iter().any(|pixel| pixel & 0x00ffffff != 0),
                            "Icon {icon} did not render in white"
                        );
                    } else {
                        assert!(
                            rendered
                                .iter()
                                .any(|pixel| pixel & 0x00ff0000 != 0 && pixel & 0x0000ffff == 0),
                            "Icon {icon} did not use the foreground color"
                        );
                    }
                }
            }
        }
    }
}
