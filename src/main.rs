mod recent;

use adw::prelude::*;
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

const APP_ID: &str = "org.example.WebClip";

fn main() {
    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gtk::gio::ApplicationFlags::HANDLES_OPEN)
        .build();
    app.connect_activate(|app| {
        if app.active_window().is_none() {
            build_ui(app);
        } else if let Some(window) = app.active_window() {
            window.present();
        }
    });
    app.connect_open(|app, files, _| {
        let window = app
            .active_window()
            .and_then(|window| window.downcast::<adw::ApplicationWindow>().ok())
            .unwrap_or_else(|| build_ui(app));

        if let Some(file) = files.first() {
            match file.path() {
                Some(path) => open_image(&window, path),
                None => set_error(&window, "The selected image is not a local file."),
            }
        }
        window.present();
    });
    app.run();
}

fn build_ui(app: &adw::Application) -> adw::ApplicationWindow {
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

    let picture = gtk::Picture::new();
    picture.set_can_shrink(true);
    picture.set_keep_aspect_ratio(true);
    picture.set_alternative_text(Some("Image selected for annotation"));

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
            let picture = picture.clone();
            let stack = stack.clone();
            let status = status.clone();
            recent_button.connect_clicked(move |_| {
                open_image_widgets(&window, &picture, &stack, &status, image_path.clone());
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
        .child(&picture)
        .build();
    stack.add_named(&image_view, Some("image"));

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
        let picture = picture.clone();
        let stack = stack.clone();
        let status = status.clone();
        let clipboard_texture = clipboard_texture.clone();

        move || match clipboard_texture.borrow().clone() {
            Some(texture) => {
                picture.set_paintable(Some(&texture));
                stack.set_visible_child_name("image");
                window.set_title(Some("Clipboard Content"));
                status.set_text("");
            }
            None => status.set_text("No image is available on the clipboard."),
        }
    };

    let open_image_dialog = {
        let window = window.clone();
        let picture = picture.clone();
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

            let picture = picture.clone();
            let stack = stack.clone();
            let status = status.clone();
            let window = window.clone();
            dialog.connect_response(move |dialog, response| {
                if response == gtk::ResponseType::Accept {
                    match dialog.file().and_then(|file| file.path()) {
                        Some(path) => open_image_widgets(&window, &picture, &stack, &status, path),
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

    let key_controller = gtk::EventControllerKey::new();
    key_controller.connect_key_pressed({
        let paste_image = paste_image.clone();
        move |_, key, _, modifiers| {
            if key == gtk::gdk::Key::v && modifiers.contains(gtk::gdk::ModifierType::CONTROL_MASK) {
                paste_image();
                gtk::glib::Propagation::Stop
            } else {
                gtk::glib::Propagation::Proceed
            }
        }
    });
    window.add_controller(key_controller);

    window.present();
    window
}

fn open_image(window: &adw::ApplicationWindow, path: PathBuf) {
    let picture = window
        .child()
        .and_downcast::<adw::ToolbarView>()
        .and_then(|toolbar| toolbar.content())
        .and_downcast::<gtk::Stack>();
    let Some(stack) = picture else {
        return;
    };
    let Some(image_view) = stack.child_by_name("image") else {
        return;
    };
    let Some(image_view) = image_view.downcast_ref::<gtk::ScrolledWindow>() else {
        return;
    };
    let Some(picture) = image_view.child().and_downcast::<gtk::Picture>() else {
        return;
    };
    let status = stack
        .child_by_name("start")
        .and_then(|start| start.downcast::<gtk::ScrolledWindow>().ok())
        .and_then(|scroll| scroll.child())
        .and_then(|child| child.downcast::<gtk::Box>().ok())
        .and_then(|start| start.last_child())
        .and_then(|child| child.downcast::<gtk::Label>().ok());
    if let Some(status) = status {
        open_image_widgets(window, &picture, &stack, &status, path);
    }
}

fn open_image_widgets(
    window: &adw::ApplicationWindow,
    picture: &gtk::Picture,
    stack: &gtk::Stack,
    status: &gtk::Label,
    path: PathBuf,
) {
    status.set_text("Opening image…");
    let window = window.clone();
    let picture = picture.clone();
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
                let texture = gtk::gdk::Texture::for_pixbuf(&pixbuf);
                picture.set_paintable(Some(&texture));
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

fn set_error(window: &adw::ApplicationWindow, message: &str) {
    window.set_title(Some("WebClip"));
    if let Some(toolbar) = window.child().and_downcast::<adw::ToolbarView>() {
        if let Some(stack) = toolbar.content().and_downcast::<gtk::Stack>() {
            if let Some(start) = stack.child_by_name("start") {
                if let Some(scroll) = start.downcast_ref::<gtk::ScrolledWindow>() {
                    if let Some(content) = scroll.child().and_downcast::<gtk::Box>() {
                        if let Some(status) = content.last_child().and_downcast::<gtk::Label>() {
                            status.set_text(message);
                        }
                    }
                }
            }
        }
    }
}
