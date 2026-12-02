mod canvas;
mod recent;

use adw::prelude::*;
use canvas::{AnnotationCanvas, TextRequest, Tool};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

const APP_ID: &str = "org.example.WebClip";

#[derive(Clone)]
struct AppSession {
    window: adw::ApplicationWindow,
    stack: gtk::Stack,
    status: gtk::Label,
    canvas: AnnotationCanvas,
}

fn main() {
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
    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("WebClip")
        .default_width(960)
        .default_height(680)
        .build();

    let header = adw::HeaderBar::new();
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

    let image_icon = gtk::Image::from_icon_name("image-x-generic-symbolic");
    image_icon.set_pixel_size(40);
    image_icon.add_css_class("dim-label");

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
    let recent_images = recent::recent_screenshots();
    if recent_images.is_empty() {
        let empty_recent = gtk::Label::new(Some("No recent screenshots found"));
        empty_recent.add_css_class("dim-label");
        empty_recent.set_halign(gtk::Align::Start);
        recent_grid.insert(&empty_recent, -1);
    } else {
        for path in recent_images.iter().take(4) {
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
            recent_button.connect_clicked(move |_| {
                open_image_widgets(&window, &canvas, &stack, &status, image_path.clone());
            });
            load_thumbnail(&thumbnail, path.clone());
            recent_grid.insert(&recent_button, -1);
        }
    }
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

    let tools = [
        (Tool::Select, "edit-select-all-symbolic", "Select and move"),
        (Tool::Pen, "draw-freehand-symbolic", "Pen"),
        (Tool::Arrow, "draw-arrow-symbolic", "Arrow"),
        (Tool::Line, "draw-line-symbolic", "Line"),
        (Tool::Rectangle, "draw-rectangle-symbolic", "Rectangle"),
        (Tool::Ellipse, "draw-ellipse-symbolic", "Ellipse"),
        (Tool::Text, "insert-text-symbolic", "Text"),
        (Tool::Number, "format-list-numbered-symbolic", "Number"),
        (Tool::Pixelate, "view-grid-symbolic", "Pixelate"),
    ];
    let mut group: Option<gtk::ToggleButton> = None;
    for (tool, icon, label) in tools {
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
        let undo_button = undo_button.clone();
        let redo_button = redo_button.clone();
        move |dirty, can_undo, can_redo| {
            undo_button.set_sensitive(can_undo);
            redo_button.set_sensitive(can_redo);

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

    let clipboard_texture = Rc::new(RefCell::new(None));
    if let Some(display) = gtk::gdk::Display::default() {
        let clipboard = display.clipboard();
        refresh_clipboard(&clipboard, &paste_button, &clipboard_texture);

        let paste_button_for_change = paste_button.clone();
        let clipboard_texture_for_change = clipboard_texture.clone();
        clipboard.connect_changed(move |clipboard| {
            refresh_clipboard(
                clipboard,
                &paste_button_for_change,
                &clipboard_texture_for_change,
            );
        });
    } else {
        paste_button.set_sensitive(false);
    }

    let paste_image = {
        let window = window.clone();
        let canvas = canvas.clone();
        let stack = stack.clone();
        let status = status.clone();
        let clipboard_texture = clipboard_texture.clone();

        move || match clipboard_texture.borrow().clone() {
            Some(texture) => open_clipboard_texture(&window, &canvas, &stack, &status, texture),
            None => status.set_text("No image is available on the clipboard."),
        }
    };

    let open_image_dialog = {
        let window = window.clone();
        let canvas = canvas.clone();
        let stack = stack.clone();
        let status = status.clone();

        move || {
            let dialog = gtk::FileChooserNative::new(
                Some("Open Image"),
                Some(&window),
                gtk::FileChooserAction::Open,
                Some("Open"),
                Some("Cancel"),
            );
            let filter = gtk::FileFilter::new();
            filter.set_name(Some("Images (PNG, JPEG, WebP)"));
            filter.add_mime_type("image/png");
            filter.add_mime_type("image/jpeg");
            filter.add_mime_type("image/webp");
            dialog.add_filter(&filter);

            let canvas = canvas.clone();
            let stack = stack.clone();
            let status = status.clone();
            let window = window.clone();
            dialog.connect_response(move |dialog, response| {
                if response == gtk::ResponseType::Accept {
                    match dialog.file().and_then(|file| file.path()) {
                        Some(path) => open_image_widgets(&window, &canvas, &stack, &status, path),
                        None => status.set_text("The selected file could not be accessed."),
                    }
                }
                dialog.destroy();
            });
            dialog.show();
        }
    };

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

    window.present();
    AppSession {
        window,
        stack,
        status,
        canvas,
    }
}

fn open_image(session: &AppSession, path: PathBuf) {
    open_image_widgets(
        &session.window,
        &session.canvas,
        &session.stack,
        &session.status,
        path,
    );
}

fn open_image_widgets(
    window: &adw::ApplicationWindow,
    canvas: &AnnotationCanvas,
    stack: &gtk::Stack,
    status: &gtk::Label,
    path: PathBuf,
) {
    status.set_text("Opening image…");
    let window = window.clone();
    let canvas = canvas.clone();
    let stack = stack.clone();
    let status = status.clone();
    gtk::glib::MainContext::default().spawn_local(async move {
        let file = gtk::gio::File::for_path(&path);
        let result = async {
            let stream = file.read_future(gtk::glib::Priority::DEFAULT).await?;
            gdk_pixbuf::Pixbuf::from_stream_future(&stream).await
        }
        .await;

        match result {
            Ok(pixbuf) => {
                canvas.set_image(pixbuf);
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
    texture: gtk::gdk::Texture,
) {
    status.set_text("Opening clipboard image…");
    let png = texture.save_to_png_bytes();
    let stream = gtk::gio::MemoryInputStream::from_bytes(&png);
    let window = window.clone();
    let canvas = canvas.clone();
    let stack = stack.clone();
    let status = status.clone();
    gtk::glib::MainContext::default().spawn_local(async move {
        match gdk_pixbuf::Pixbuf::from_stream_future(&stream).await {
            Ok(pixbuf) => {
                if canvas.has_image() {
                    if !canvas.add_image_overlay(pixbuf) {
                        status.set_text("Could not paste clipboard image onto the canvas.");
                        return;
                    }
                } else {
                    canvas.set_image(pixbuf);
                    stack.set_visible_child_name("image");
                    window.set_title(Some("Clipboard Content"));
                }
                status.set_text("");
            }
            Err(error) => status.set_text(&format!("Could not open clipboard image: {error}")),
        }
    });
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
) {
    let clipboard = clipboard.clone();
    let button = button.clone();
    let texture_state = texture_state.clone();
    gtk::glib::MainContext::default().spawn_local(async move {
        let texture = clipboard.read_texture_future().await.ok().flatten();
        button.set_sensitive(texture.is_some());
        *texture_state.borrow_mut() = texture;
    });
}

fn set_error(session: &AppSession, message: &str) {
    session.window.set_title(Some("WebClip"));
    session.status.set_text(message);
}
