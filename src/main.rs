use adw::prelude::*;

const APP_ID: &str = "org.example.WebClip";

fn main() {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run();
}

fn build_ui(app: &adw::Application) {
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

    let start_page = gtk::Box::new(gtk::Orientation::Vertical, 18);
    start_page.set_halign(gtk::Align::Center);
    start_page.set_valign(gtk::Align::Center);
    start_page.set_margin_top(32);
    start_page.set_margin_bottom(32);
    start_page.set_margin_start(24);
    start_page.set_margin_end(24);

    let image_icon = gtk::Image::from_icon_name("image-x-generic-symbolic");
    image_icon.set_pixel_size(64);
    image_icon.add_css_class("dim-label");

    let title = gtk::Label::new(Some("Choose an image to edit"));
    title.add_css_class("title-1");

    let description = gtk::Label::new(Some(
        "Open a screenshot or image to get started with WebClip.",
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

    let status = gtk::Label::new(None);
    status.add_css_class("error");
    status.set_wrap(true);

    start_page.append(&image_icon);
    start_page.append(&title);
    start_page.append(&description);
    start_page.append(&choose_button);
    start_page.append(&status);
    stack.add_named(&start_page, Some("start"));

    let picture = gtk::Picture::new();
    picture.set_can_shrink(true);
    picture.set_keep_aspect_ratio(true);
    picture.set_alternative_text(Some("Image selected for annotation"));

    let image_view = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .child(&picture)
        .build();
    stack.add_named(&image_view, Some("image"));

    toolbar.set_content(Some(&stack));
    window.set_content(Some(&toolbar));

    let open_image = {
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
            let picture = picture.clone();
            let stack = stack.clone();
            let status = status.clone();
            dialog.connect_response(move |dialog, response| {
                if response == gtk::ResponseType::Accept {
                    match dialog.file().and_then(|file| file.path()) {
                        Some(path) => {
                            match gtk::gdk::Texture::from_file(&gtk::gio::File::for_path(path)) {
                                Ok(texture) => {
                                    picture.set_paintable(Some(&texture));
                                    stack.set_visible_child_name("image");
                                    status.set_text("");
                                }
                                Err(error) => {
                                    status.set_text(&format!("Could not open image: {error}"))
                                }
                            }
                        }
                        None => status.set_text("The selected file could not be accessed."),
                    }
                }
                dialog.destroy();
            });
            dialog.show();
        }
    };

    choose_button.connect_clicked({
        let open_image = open_image.clone();
        move |_| {
            open_image();
        }
    });
    open_button.connect_clicked(move |_| {
        open_image();
    });

    window.present();
}
