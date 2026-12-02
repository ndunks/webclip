use gdk_pixbuf::{InterpType, Pixbuf};
use gtk::gdk::prelude::GdkCairoContextExt;
use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tool {
    Pen,
    Arrow,
    Line,
    Rectangle,
    Ellipse,
    Text,
    Pixelate,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Bounds {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl Bounds {
    fn from_points(start: Point, end: Point) -> Self {
        Self {
            x: start.x.min(end.x),
            y: start.y.min(end.y),
            width: (start.x - end.x).abs(),
            height: (start.y - end.y).abs(),
        }
    }

    fn contains(self, point: Point) -> bool {
        point.x >= self.x
            && point.y >= self.y
            && point.x <= self.x + self.width
            && point.y <= self.y + self.height
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ImageTransform {
    pub scale: f64,
    pub offset_x: f64,
    pub offset_y: f64,
    image_width: f64,
    image_height: f64,
}

impl ImageTransform {
    pub fn fit(
        image_width: i32,
        image_height: i32,
        viewport_width: i32,
        viewport_height: i32,
    ) -> Option<Self> {
        if image_width <= 0 || image_height <= 0 || viewport_width <= 0 || viewport_height <= 0 {
            return None;
        }

        let available_width = (viewport_width as f64 - 48.0).max(1.0);
        let available_height = (viewport_height as f64 - 48.0).max(1.0);
        let scale =
            (available_width / image_width as f64).min(available_height / image_height as f64);
        let fitted_width = image_width as f64 * scale;
        let fitted_height = image_height as f64 * scale;

        Some(Self {
            scale,
            offset_x: (viewport_width as f64 - fitted_width) / 2.0,
            offset_y: (viewport_height as f64 - fitted_height) / 2.0,
            image_width: image_width as f64,
            image_height: image_height as f64,
        })
    }

    pub fn widget_to_image(self, point: Point) -> Option<Point> {
        let image_point = Point {
            x: (point.x - self.offset_x) / self.scale,
            y: (point.y - self.offset_y) / self.scale,
        };
        let image_bounds = Bounds {
            x: 0.0,
            y: 0.0,
            width: self.image_width,
            height: self.image_height,
        };
        if !image_bounds.contains(image_point) {
            None
        } else {
            Some(image_point)
        }
    }

    #[cfg(test)]
    fn image_to_widget(self, point: Point) -> Point {
        Point {
            x: point.x * self.scale + self.offset_x,
            y: point.y * self.scale + self.offset_y,
        }
    }
}

#[derive(Clone, Copy)]
struct Color(f64, f64, f64, f64);

impl Color {
    const DEFAULT: Self = Self(0.92, 0.18, 0.14, 1.0);

    fn apply(self, context: &gtk::cairo::Context) {
        context.set_source_rgba(self.0, self.1, self.2, self.3);
    }
}

#[derive(Clone)]
enum AnnotationKind {
    Pen(Vec<Point>),
    Arrow { start: Point, end: Point },
    Line { start: Point, end: Point },
    Rectangle(Bounds),
    Ellipse(Bounds),
    Text { position: Point, value: String },
    Pixelate { bounds: Bounds, mosaic: Pixbuf },
}

#[derive(Clone)]
struct Annotation {
    kind: AnnotationKind,
    color: Color,
}

struct ActiveAnnotation {
    tool: Tool,
    start: Point,
    end: Point,
    points: Vec<Point>,
}

#[derive(Default)]
struct CanvasState {
    image: Option<Pixbuf>,
    annotations: Vec<Annotation>,
    active: Option<ActiveAnnotation>,
    tool: Option<Tool>,
}

#[derive(Clone)]
pub struct AnnotationCanvas {
    area: gtk::DrawingArea,
    state: Rc<RefCell<CanvasState>>,
}

impl AnnotationCanvas {
    pub fn new() -> Self {
        let area = gtk::DrawingArea::new();
        area.set_content_width(640);
        area.set_content_height(480);
        area.set_hexpand(true);
        area.set_vexpand(true);
        area.set_focusable(true);

        let state = Rc::new(RefCell::new(CanvasState {
            tool: Some(Tool::Pen),
            ..CanvasState::default()
        }));

        let draw_state = state.clone();
        area.set_draw_func(move |_, context, width, height| {
            draw_canvas(&draw_state.borrow(), context, width, height);
        });

        let drag = gtk::GestureDrag::new();
        drag.set_button(1);
        area.add_controller(drag.clone());

        let begin_state = state.clone();
        let begin_area = area.clone();
        drag.connect_drag_begin(move |_, x, y| {
            let mut state = begin_state.borrow_mut();
            let Some(image) = state.image.as_ref() else {
                return;
            };
            let Some(tool) = state.tool else {
                return;
            };
            if tool == Tool::Text {
                return;
            }
            let Some(transform) = ImageTransform::fit(
                image.width(),
                image.height(),
                begin_area.width(),
                begin_area.height(),
            ) else {
                return;
            };
            if let Some(start) = transform.widget_to_image(Point { x, y }) {
                state.active = Some(ActiveAnnotation {
                    tool,
                    start,
                    end: start,
                    points: vec![start],
                });
                begin_area.queue_draw();
            }
        });

        let update_state = state.clone();
        let update_area = area.clone();
        drag.connect_drag_update(move |_, offset_x, offset_y| {
            update_drag(
                &mut update_state.borrow_mut(),
                update_area.width(),
                update_area.height(),
                offset_x,
                offset_y,
            );
            update_area.queue_draw();
        });

        let end_state = state.clone();
        let end_area = area.clone();
        drag.connect_drag_end(move |_, offset_x, offset_y| {
            update_drag(
                &mut end_state.borrow_mut(),
                end_area.width(),
                end_area.height(),
                offset_x,
                offset_y,
            );
            finish_drag(&mut end_state.borrow_mut());
            end_area.queue_draw();
        });

        Self { area, state }
    }

    pub fn widget(&self) -> &gtk::DrawingArea {
        &self.area
    }

    pub fn set_image(&self, image: Pixbuf) {
        let mut state = self.state.borrow_mut();
        state.image = Some(image);
        state.annotations.clear();
        state.active = None;
        self.area.queue_draw();
    }

    pub fn set_tool(&self, tool: Tool) {
        self.state.borrow_mut().tool = Some(tool);
        self.area.set_cursor_from_name(if tool == Tool::Text {
            Some("text")
        } else {
            Some("crosshair")
        });
    }

    pub fn add_text(&self, position: Point, value: String) {
        if value.trim().is_empty() {
            return;
        }
        self.state.borrow_mut().annotations.push(Annotation {
            kind: AnnotationKind::Text { position, value },
            color: Color::DEFAULT,
        });
        self.area.queue_draw();
    }

    pub fn connect_text_request<F: Fn(Point) + 'static>(&self, callback: F) {
        let click = gtk::GestureClick::new();
        click.set_button(1);
        self.area.add_controller(click.clone());

        let state = self.state.clone();
        let area = self.area.clone();
        click.connect_pressed(move |_, _, x, y| {
            let state = state.borrow();
            if state.tool != Some(Tool::Text) {
                return;
            }
            let Some(image) = state.image.as_ref() else {
                return;
            };
            let Some(transform) =
                ImageTransform::fit(image.width(), image.height(), area.width(), area.height())
            else {
                return;
            };
            if let Some(position) = transform.widget_to_image(Point { x, y }) {
                callback(position);
            }
        });
    }
}

fn update_drag(state: &mut CanvasState, width: i32, height: i32, offset_x: f64, offset_y: f64) {
    let Some(image) = state.image.as_ref() else {
        return;
    };
    let Some(transform) = ImageTransform::fit(image.width(), image.height(), width, height) else {
        return;
    };
    let Some(active) = state.active.as_mut() else {
        return;
    };

    active.end = Point {
        x: (active.start.x + offset_x / transform.scale).clamp(0.0, image.width() as f64),
        y: (active.start.y + offset_y / transform.scale).clamp(0.0, image.height() as f64),
    };
    if active.tool == Tool::Pen {
        let previous = active.points.last().copied().unwrap_or(active.start);
        let dx = active.end.x - previous.x;
        let dy = active.end.y - previous.y;
        if dx * dx + dy * dy >= 1.0 {
            active.points.push(active.end);
        }
    }
}

fn finish_drag(state: &mut CanvasState) {
    let Some(active) = state.active.take() else {
        return;
    };
    let Some(image) = state.image.as_ref() else {
        return;
    };
    let bounds = Bounds::from_points(active.start, active.end);
    if active.tool != Tool::Pen && (bounds.width < 1.0 || bounds.height < 1.0) {
        return;
    }

    let kind = match active.tool {
        Tool::Pen => AnnotationKind::Pen(active.points),
        Tool::Arrow => AnnotationKind::Arrow {
            start: active.start,
            end: active.end,
        },
        Tool::Line => AnnotationKind::Line {
            start: active.start,
            end: active.end,
        },
        Tool::Rectangle => AnnotationKind::Rectangle(bounds),
        Tool::Ellipse => AnnotationKind::Ellipse(bounds),
        Tool::Pixelate => {
            let Some(mosaic) = create_mosaic(image, bounds) else {
                return;
            };
            AnnotationKind::Pixelate { bounds, mosaic }
        }
        Tool::Text => return,
    };
    state.annotations.push(Annotation {
        kind,
        color: Color::DEFAULT,
    });
}

fn create_mosaic(image: &Pixbuf, bounds: Bounds) -> Option<Pixbuf> {
    let x = bounds.x.floor().max(0.0) as i32;
    let y = bounds.y.floor().max(0.0) as i32;
    let right = (bounds.x + bounds.width).ceil().min(image.width() as f64) as i32;
    let bottom = (bounds.y + bounds.height).ceil().min(image.height() as f64) as i32;
    let width = right - x;
    let height = bottom - y;
    if width <= 0 || height <= 0 {
        return None;
    }

    let crop = image.new_subpixbuf(x, y, width, height);
    let cells_w = (width / 12).max(1);
    let cells_h = (height / 12).max(1);
    crop.scale_simple(cells_w, cells_h, InterpType::Bilinear)
}

fn draw_canvas(state: &CanvasState, context: &gtk::cairo::Context, width: i32, height: i32) {
    context.set_source_rgb(0.13, 0.14, 0.15);
    let _ = context.paint();

    let Some(image) = state.image.as_ref() else {
        context.set_source_rgb(0.72, 0.73, 0.75);
        context.select_font_face(
            "Sans",
            gtk::cairo::FontSlant::Normal,
            gtk::cairo::FontWeight::Normal,
        );
        context.set_font_size(15.0);
        context.move_to(24.0, height as f64 / 2.0);
        let _ = context.show_text("Open or paste an image to start annotating");
        return;
    };

    let Some(transform) = ImageTransform::fit(image.width(), image.height(), width, height) else {
        return;
    };
    let _ = context.save();
    context.translate(transform.offset_x, transform.offset_y);
    context.scale(transform.scale, transform.scale);
    context.set_source_pixbuf(image, 0.0, 0.0);
    let _ = context.paint();

    for annotation in &state.annotations {
        draw_annotation(context, annotation, transform.scale);
    }
    if let Some(active) = state.active.as_ref() {
        draw_active(context, active, transform.scale);
    }
    let _ = context.restore();
}

fn draw_annotation(context: &gtk::cairo::Context, annotation: &Annotation, scale: f64) {
    annotation.color.apply(context);
    context.set_line_width(3.0 / scale);
    context.set_line_cap(gtk::cairo::LineCap::Round);
    context.set_line_join(gtk::cairo::LineJoin::Round);

    match &annotation.kind {
        AnnotationKind::Pen(points) => draw_path(context, points),
        AnnotationKind::Arrow { start, end } => draw_arrow(context, *start, *end, scale),
        AnnotationKind::Line { start, end } => {
            context.move_to(start.x, start.y);
            context.line_to(end.x, end.y);
            let _ = context.stroke();
        }
        AnnotationKind::Rectangle(bounds) => {
            context.rectangle(bounds.x, bounds.y, bounds.width, bounds.height);
            let _ = context.stroke();
        }
        AnnotationKind::Ellipse(bounds) => draw_ellipse(context, *bounds),
        AnnotationKind::Text { position, value } => draw_text(context, *position, value, scale),
        AnnotationKind::Pixelate { bounds, mosaic } => {
            draw_mosaic(context, *bounds, mosaic);
        }
    }
}

fn draw_active(context: &gtk::cairo::Context, active: &ActiveAnnotation, scale: f64) {
    Color::DEFAULT.apply(context);
    context.set_line_width(3.0 / scale);
    context.set_line_cap(gtk::cairo::LineCap::Round);
    context.set_line_join(gtk::cairo::LineJoin::Round);
    match active.tool {
        Tool::Pen => draw_path(context, &active.points),
        Tool::Arrow => draw_arrow(context, active.start, active.end, scale),
        Tool::Line => {
            context.move_to(active.start.x, active.start.y);
            context.line_to(active.end.x, active.end.y);
            let _ = context.stroke();
        }
        Tool::Rectangle | Tool::Pixelate => {
            let bounds = Bounds::from_points(active.start, active.end);
            context.set_dash(&[8.0 / scale, 5.0 / scale], 0.0);
            context.rectangle(bounds.x, bounds.y, bounds.width, bounds.height);
            let _ = context.stroke();
            context.set_dash(&[], 0.0);
        }
        Tool::Ellipse => draw_ellipse(context, Bounds::from_points(active.start, active.end)),
        Tool::Text => {}
    }
}

fn draw_path(context: &gtk::cairo::Context, points: &[Point]) {
    let Some(first) = points.first() else {
        return;
    };
    context.move_to(first.x, first.y);
    for point in points.iter().skip(1) {
        context.line_to(point.x, point.y);
    }
    if points.len() == 1 {
        context.arc(first.x, first.y, 1.5, 0.0, std::f64::consts::TAU);
        let _ = context.fill();
    } else {
        let _ = context.stroke();
    }
}

fn draw_arrow(context: &gtk::cairo::Context, start: Point, end: Point, scale: f64) {
    context.move_to(start.x, start.y);
    context.line_to(end.x, end.y);
    let _ = context.stroke();

    let angle = (end.y - start.y).atan2(end.x - start.x);
    let head_length = 14.0 / scale;
    let spread = 0.55;
    context.move_to(end.x, end.y);
    context.line_to(
        end.x - head_length * (angle - spread).cos(),
        end.y - head_length * (angle - spread).sin(),
    );
    context.line_to(
        end.x - head_length * (angle + spread).cos(),
        end.y - head_length * (angle + spread).sin(),
    );
    context.close_path();
    let _ = context.fill();
}

fn draw_ellipse(context: &gtk::cairo::Context, bounds: Bounds) {
    if bounds.width < 1.0 || bounds.height < 1.0 {
        return;
    }
    let _ = context.save();
    context.translate(
        bounds.x + bounds.width / 2.0,
        bounds.y + bounds.height / 2.0,
    );
    context.scale(bounds.width / 2.0, bounds.height / 2.0);
    context.arc(0.0, 0.0, 1.0, 0.0, std::f64::consts::TAU);
    let _ = context.restore();
    let _ = context.stroke();
}

fn draw_text(context: &gtk::cairo::Context, position: Point, value: &str, scale: f64) {
    context.select_font_face(
        "Sans",
        gtk::cairo::FontSlant::Normal,
        gtk::cairo::FontWeight::Bold,
    );
    context.set_font_size(24.0 / scale);
    for (index, line) in value.lines().enumerate() {
        context.move_to(position.x, position.y + index as f64 * 30.0 / scale);
        let _ = context.show_text(line);
    }
}

fn draw_mosaic(context: &gtk::cairo::Context, bounds: Bounds, mosaic: &Pixbuf) {
    if bounds.width < 1.0 || bounds.height < 1.0 {
        return;
    }
    let _ = context.save();
    context.rectangle(bounds.x, bounds.y, bounds.width, bounds.height);
    context.clip();
    context.translate(bounds.x, bounds.y);
    context.scale(
        bounds.width / mosaic.width() as f64,
        bounds.height / mosaic.height() as f64,
    );
    context.set_source_pixbuf(mosaic, 0.0, 0.0);
    context.source().set_filter(gtk::cairo::Filter::Nearest);
    let _ = context.paint();
    let _ = context.restore();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_transform_fits_and_centers_image() {
        let transform = ImageTransform::fit(1000, 500, 600, 500).unwrap();

        assert_eq!(transform.scale, 0.552);
        assert_eq!(transform.offset_x, 24.0);
        assert_eq!(transform.offset_y, 112.0);
    }

    #[test]
    fn image_transform_maps_widget_coordinates_to_image_space() {
        let transform = ImageTransform::fit(1000, 500, 600, 500).unwrap();
        let widget_point = transform.image_to_widget(Point { x: 250.0, y: 125.0 });

        let mapped = transform.widget_to_image(widget_point).unwrap();
        assert!((mapped.x - 250.0).abs() < 1e-9);
        assert!((mapped.y - 125.0).abs() < 1e-9);
        assert_eq!(transform.widget_to_image(Point { x: 12.0, y: 30.0 }), None);
    }

    #[test]
    fn bounds_normalize_drag_direction_and_hit_test() {
        let bounds = Bounds::from_points(Point { x: 80.0, y: 60.0 }, Point { x: 20.0, y: 10.0 });

        assert_eq!(
            bounds,
            Bounds {
                x: 20.0,
                y: 10.0,
                width: 60.0,
                height: 50.0
            }
        );
        assert!(bounds.contains(Point { x: 30.0, y: 20.0 }));
        assert!(!bounds.contains(Point { x: 90.0, y: 20.0 }));
    }

    #[test]
    fn pixelation_reduces_the_selected_region_to_coarse_blocks() {
        let image = Pixbuf::new(gdk_pixbuf::Colorspace::Rgb, true, 8, 120, 60).unwrap();
        let mosaic = create_mosaic(
            &image,
            Bounds {
                x: 12.0,
                y: 12.0,
                width: 36.0,
                height: 24.0,
            },
        )
        .unwrap();

        assert_eq!((mosaic.width(), mosaic.height()), (3, 2));
    }
}
