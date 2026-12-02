use anyhow::{Context, Result};
use gdk_pixbuf::{InterpType, Pixbuf};
use gtk::gdk::prelude::GdkCairoContextExt;
use gtk::prelude::*;
use image::{ImageBuffer, Rgba};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Tool {
    Select,
    Pen,
    Arrow,
    Line,
    Rectangle,
    Ellipse,
    Text,
    Number,
    Pixelate,
    Blur,
    Highlight,
}

pub enum TextRequest {
    Add(Point),
    Edit(usize, String),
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

#[derive(Clone, Copy, Debug, PartialEq)]
struct Color(f64, f64, f64, f64);

impl Color {
    const DEFAULT: Self = Self(0.92, 0.18, 0.14, 1.0);

    fn apply(self, context: &gtk::cairo::Context) {
        context.set_source_rgba(self.0, self.1, self.2, self.3);
    }
}

impl Default for Color {
    fn default() -> Self {
        Self::DEFAULT
    }
}

#[derive(Clone)]
enum AnnotationKind {
    Pen(Vec<Point>),
    Arrow {
        start: Point,
        end: Point,
    },
    Line {
        start: Point,
        end: Point,
    },
    Rectangle(Bounds),
    Ellipse(Bounds),
    Text {
        position: Point,
        value: String,
        size: f64,
    },
    Image {
        bounds: Bounds,
        image: Pixbuf,
    },
    Pixelate {
        bounds: Bounds,
        mosaic: Pixbuf,
    },
    Blur {
        bounds: Bounds,
        blurred: Pixbuf,
    },
    Highlight(Bounds),
}

#[derive(Clone)]
struct Annotation {
    kind: AnnotationKind,
    color: Color,
}

#[derive(Clone)]
struct DocumentSnapshot {
    annotations: Vec<Annotation>,
    selected: Option<usize>,
    next_number: u32,
    revision: u64,
}

impl DocumentSnapshot {
    fn capture(state: &CanvasState) -> Self {
        Self {
            annotations: state.annotations.clone(),
            selected: state.selected,
            next_number: state.next_number,
            revision: state.revision,
        }
    }

    fn restore(self, state: &mut CanvasState) {
        state.annotations = self.annotations;
        state.selected = self.selected;
        state.next_number = self.next_number;
        state.revision = self.revision;
        state.dirty = state.revision != state.saved_revision;
        state.active = None;
        state.moving = None;
        state.resizing = None;
    }
}

type StateChanged = Rc<RefCell<Option<Box<dyn Fn(bool, bool, bool, bool)>>>>;

fn notify_state_observer(observer: &StateChanged, state: &Rc<RefCell<CanvasState>>) {
    let state = state.borrow();
    let state_values = (
        state.dirty,
        !state.undo_stack.is_empty(),
        !state.redo_stack.is_empty(),
        state.image.is_some(),
    );
    drop(state);
    if let Some(callback) = observer.borrow().as_ref() {
        callback(
            state_values.0,
            state_values.1,
            state_values.2,
            state_values.3,
        );
    }
}

struct ActiveAnnotation {
    tool: Tool,
    start: Point,
    end: Point,
    points: Vec<Point>,
    color: Color,
    before: DocumentSnapshot,
}

struct MovingAnnotation {
    index: usize,
    original: Annotation,
    before: DocumentSnapshot,
    changed: bool,
}

#[derive(Clone, Copy)]
enum ResizeHandle {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl ResizeHandle {
    fn cursor_name(self) -> &'static str {
        match self {
            Self::TopLeft | Self::BottomRight => "nwse-resize",
            Self::TopRight | Self::BottomLeft => "nesw-resize",
        }
    }
}

struct ResizingAnnotation {
    index: usize,
    original: Annotation,
    pointer_start: Point,
    anchor: Point,
    handle: ResizeHandle,
    before: DocumentSnapshot,
    changed: bool,
}

#[derive(Default)]
struct CanvasState {
    image: Option<Pixbuf>,
    image_generation: u64,
    annotations: Vec<Annotation>,
    undo_stack: Vec<DocumentSnapshot>,
    redo_stack: Vec<DocumentSnapshot>,
    dirty: bool,
    revision: u64,
    saved_revision: u64,
    next_revision: u64,
    active: Option<ActiveAnnotation>,
    selected: Option<usize>,
    moving: Option<MovingAnnotation>,
    resizing: Option<ResizingAnnotation>,
    last_pointer: Option<Point>,
    tool: Option<Tool>,
    color: Color,
    next_number: u32,
    blur_sigma: f32,
    highlight_opacity: f64,
}

impl CanvasState {
    fn reset_image(&mut self, image: Option<Pixbuf>) {
        self.image = image;
        self.image_generation = self.image_generation.wrapping_add(1);
        self.annotations.clear();
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.dirty = false;
        self.revision = 0;
        self.saved_revision = 0;
        self.next_revision = 1;
        self.active = None;
        self.selected = None;
        self.moving = None;
        self.resizing = None;
        self.next_number = 1;
    }
}

#[derive(Clone)]
pub struct AnnotationCanvas {
    area: gtk::DrawingArea,
    state: Rc<RefCell<CanvasState>>,
    state_changed: StateChanged,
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
            tool: Some(Tool::Select),
            color: Color::DEFAULT,
            next_number: 1,
            blur_sigma: 10.0,
            highlight_opacity: 0.35,
            next_revision: 1,
            ..CanvasState::default()
        }));
        let state_changed = Rc::new(RefCell::new(None));

        let draw_state = state.clone();
        area.set_draw_func(move |_, context, width, height| {
            draw_canvas(&draw_state.borrow(), context, width, height);
        });

        let motion = gtk::EventControllerMotion::new();
        area.add_controller(motion.clone());
        let motion_state = state.clone();
        let motion_area = area.clone();
        motion.connect_motion(move |_, x, y| {
            let point = Point { x, y };
            let mut state = motion_state.borrow_mut();
            state.last_pointer = Some(point);
            set_cursor_for_position(&motion_area, &state, point);
        });
        let leave_area = area.clone();
        motion.connect_leave(move |_| {
            leave_area.set_cursor_from_name(Some("default"));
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
            if matches!(tool, Tool::Text | Tool::Number) {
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
            let widget_point = Point { x, y };
            state.last_pointer = Some(widget_point);
            if tool == Tool::Select {
                let Some(point) = transform.widget_to_image(widget_point) else {
                    state.selected = None;
                    state.moving = None;
                    begin_area.queue_draw();
                    return;
                };
                let selected = selected_or_hit_test(
                    &state.annotations,
                    state.selected,
                    point,
                    8.0 / transform.scale,
                );
                state.selected = selected;
                state.moving = None;
                state.resizing = None;
                if let Some(index) = selected {
                    let original = state.annotations[index].clone();
                    let before = DocumentSnapshot::capture(&state);
                    if let Some(handle) = resize_handle(&original, point, 10.0 / transform.scale) {
                        begin_area.set_cursor_from_name(Some(handle.cursor_name()));
                        state.resizing = Some(ResizingAnnotation {
                            index,
                            original,
                            pointer_start: point,
                            anchor: opposite_corner(
                                annotation_bounds(&state.annotations[index]),
                                handle,
                            ),
                            handle,
                            before,
                            changed: false,
                        });
                    } else {
                        begin_area.set_cursor_from_name(Some("grabbing"));
                        state.moving = Some(MovingAnnotation {
                            index,
                            original,
                            before,
                            changed: false,
                        });
                    }
                } else {
                    begin_area.set_cursor_from_name(Some("default"));
                }
                begin_area.queue_draw();
                return;
            }
            if let Some(start) = transform.widget_to_image(widget_point) {
                let before = DocumentSnapshot::capture(&state);
                let color = if tool == Tool::Highlight {
                    with_opacity(state.color, state.highlight_opacity)
                } else {
                    state.color
                };
                state.active = Some(ActiveAnnotation {
                    tool,
                    start,
                    end: start,
                    points: vec![start],
                    color,
                    before,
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
        let end_state_changed = state_changed.clone();
        let end_area = area.clone();
        drag.connect_drag_end(move |_, offset_x, offset_y| {
            update_drag(
                &mut end_state.borrow_mut(),
                end_area.width(),
                end_area.height(),
                offset_x,
                offset_y,
            );
            let mut state = end_state.borrow_mut();
            let changed = finish_drag(&mut state);
            if let Some(point) = state.last_pointer {
                set_cursor_for_position(&end_area, &state, point);
            } else {
                end_area
                    .set_cursor_from_name(Some(tool_cursor(state.tool.unwrap_or(Tool::Select))));
            }
            end_area.queue_draw();
            drop(state);
            if changed {
                notify_state_observer(&end_state_changed, &end_state);
            }
        });

        Self {
            area,
            state,
            state_changed,
        }
    }

    pub fn widget(&self) -> &gtk::DrawingArea {
        &self.area
    }

    pub fn is_dirty(&self) -> bool {
        self.state.borrow().dirty
    }

    pub fn image_generation(&self) -> u64 {
        self.state.borrow().image_generation
    }

    pub fn undo(&self) -> bool {
        let changed = undo_state(&mut self.state.borrow_mut());
        if changed {
            self.area.queue_draw();
            self.notify_state_changed();
        }
        changed
    }

    pub fn redo(&self) -> bool {
        let changed = redo_state(&mut self.state.borrow_mut());
        if changed {
            self.area.queue_draw();
            self.notify_state_changed();
        }
        changed
    }

    pub fn mark_saved(&self) {
        {
            let mut state = self.state.borrow_mut();
            state.saved_revision = state.revision;
            state.dirty = false;
        }
        self.notify_state_changed();
    }

    pub fn connect_state_changed<F: Fn(bool, bool, bool, bool) + 'static>(&self, callback: F) {
        *self.state_changed.borrow_mut() = Some(Box::new(callback));
        self.notify_state_changed();
    }

    fn notify_state_changed(&self) {
        notify_state_observer(&self.state_changed, &self.state);
    }

    pub fn set_image(&self, image: Pixbuf) {
        self.reset_image(Some(image));
    }

    pub fn clear_image(&self) {
        self.reset_image(None);
    }

    fn reset_image(&self, image: Option<Pixbuf>) {
        self.state.borrow_mut().reset_image(image);
        self.area.queue_draw();
        self.notify_state_changed();
    }

    pub fn set_tool(&self, tool: Tool) {
        let mut state = self.state.borrow_mut();
        state.tool = Some(tool);
        let cursor = state
            .last_pointer
            .map(|point| cursor_for_position(&state, self.area.width(), self.area.height(), point))
            .unwrap_or_else(|| tool_cursor(tool));
        self.area.set_cursor_from_name(Some(cursor));
    }

    pub fn set_blur_sigma(&self, sigma: f32) {
        self.state.borrow_mut().blur_sigma = sigma.clamp(1.0, 40.0);
    }

    pub fn set_highlight_opacity(&self, opacity: f64) {
        self.state.borrow_mut().highlight_opacity = opacity.clamp(0.05, 0.9);
    }

    pub fn add_text(&self, position: Point, value: String) {
        if value.trim().is_empty() {
            return;
        }
        let mut state = self.state.borrow_mut();
        let before = DocumentSnapshot::capture(&state);
        let color = state.color;
        state.annotations.push(Annotation {
            kind: AnnotationKind::Text {
                position,
                value,
                size: 24.0,
            },
            color,
        });
        state.selected = Some(state.annotations.len() - 1);
        commit_snapshot(&mut state, before);
        drop(state);
        self.area.queue_draw();
        self.notify_state_changed();
    }

    pub fn replace_text(&self, index: usize, value: String) {
        let mut state = self.state.borrow_mut();
        let before = DocumentSnapshot::capture(&state);
        let changed = match state.annotations.get_mut(index) {
            Some(Annotation {
                kind: AnnotationKind::Text { value: text, .. },
                ..
            }) if !value.trim().is_empty() && *text != value => {
                *text = value;
                true
            }
            _ => false,
        };
        if changed {
            commit_snapshot(&mut state, before);
        }
        drop(state);
        self.area.queue_draw();
        if changed {
            self.notify_state_changed();
        }
    }

    pub fn add_image_overlay(&self, image: Pixbuf) -> bool {
        let mut state = self.state.borrow_mut();
        let Some(background) = state.image.as_ref() else {
            return false;
        };
        let fit = (background.width() as f64 * 0.4 / image.width() as f64)
            .min(background.height() as f64 * 0.4 / image.height() as f64)
            .min(1.0);
        let width = (image.width() as f64 * fit).round().max(1.0) as i32;
        let height = (image.height() as f64 * fit).round().max(1.0) as i32;
        let Some(image) = image.scale_simple(width, height, InterpType::Bilinear) else {
            return false;
        };
        let before = DocumentSnapshot::capture(&state);
        let bounds = Bounds {
            x: (background.width() - width) as f64 / 2.0,
            y: (background.height() - height) as f64 / 2.0,
            width: width as f64,
            height: height as f64,
        };
        let color = state.color;
        state.annotations.push(Annotation {
            kind: AnnotationKind::Image { bounds, image },
            color,
        });
        state.selected = Some(state.annotations.len() - 1);
        commit_snapshot(&mut state, before);
        drop(state);
        self.area.queue_draw();
        self.notify_state_changed();
        true
    }

    pub fn has_image(&self) -> bool {
        self.state.borrow().image.is_some()
    }

    pub fn render_export(&self) -> Result<Pixbuf> {
        let rendered = self.render_export_pixels()?;
        let bytes = gtk::glib::Bytes::from_owned(rendered.rgba);
        Ok(Pixbuf::from_bytes(
            &bytes,
            gdk_pixbuf::Colorspace::Rgb,
            true,
            8,
            rendered.width as i32,
            rendered.height as i32,
            (rendered.width * 4) as i32,
        ))
    }

    pub fn render_export_pixels(&self) -> Result<RenderedImage> {
        let state = self.state.borrow();
        let image = state.image.as_ref().context("No image is open")?;
        render_image(image, &state.annotations)
    }

    pub fn set_color(&self, color: gtk::gdk::RGBA) {
        let color = Color(
            color.red() as f64,
            color.green() as f64,
            color.blue() as f64,
            color.alpha() as f64,
        );
        let mut state = self.state.borrow_mut();
        let before = DocumentSnapshot::capture(&state);
        let changed = recolor_selected(&mut state, color);
        if changed {
            commit_snapshot(&mut state, before);
        }
        drop(state);
        self.area.queue_draw();
        if changed {
            self.notify_state_changed();
        }
    }

    pub fn delete_selected(&self) -> bool {
        let mut state = self.state.borrow_mut();
        let before = DocumentSnapshot::capture(&state);
        let deleted = remove_selected(&mut state);
        if deleted {
            commit_snapshot(&mut state, before);
        }
        drop(state);
        self.area.queue_draw();
        if deleted {
            self.notify_state_changed();
        }
        deleted
    }

    pub fn connect_text_request<F: Fn(TextRequest) + 'static>(&self, callback: F) {
        let click = gtk::GestureClick::new();
        click.set_button(1);
        self.area.add_controller(click.clone());

        let state_ref = self.state.clone();
        let state_changed = self.state_changed.clone();
        let area = self.area.clone();
        click.connect_pressed(move |_, press_count, x, y| {
            let mut state = state_ref.borrow_mut();
            let Some((image_width, image_height)) = state
                .image
                .as_ref()
                .map(|image| (image.width(), image.height()))
            else {
                return;
            };
            let Some(transform) =
                ImageTransform::fit(image_width, image_height, area.width(), area.height())
            else {
                return;
            };
            let Some(position) = transform.widget_to_image(Point { x, y }) else {
                if state.tool == Some(Tool::Select) {
                    state.selected = None;
                    state.moving = None;
                    state.resizing = None;
                    area.queue_draw();
                }
                return;
            };
            if state.tool == Some(Tool::Select) {
                state.selected = selected_or_hit_test(
                    &state.annotations,
                    state.selected,
                    position,
                    8.0 / transform.scale,
                );
                area.queue_draw();
                if press_count >= 2 {
                    if let Some(index) = state.selected {
                        if let Some(annotation) = state.annotations.get(index) {
                            if annotation_contains(annotation, position, 4.0 / transform.scale) {
                                if let AnnotationKind::Text { value, .. } = &annotation.kind {
                                    callback(TextRequest::Edit(index, value.clone()));
                                }
                            }
                        }
                    }
                }
            } else if state.tool == Some(Tool::Number) {
                append_number(&mut state, position);
                drop(state);
                area.queue_draw();
                notify_state_observer(&state_changed, &state_ref);
            } else if state.tool == Some(Tool::Text) {
                callback(TextRequest::Add(position));
            }
        });
    }
}

fn update_drag(state: &mut CanvasState, width: i32, height: i32, offset_x: f64, offset_y: f64) {
    let Some((image_width, image_height)) = state
        .image
        .as_ref()
        .map(|image| (image.width(), image.height()))
    else {
        return;
    };
    let Some(transform) = ImageTransform::fit(image_width, image_height, width, height) else {
        return;
    };
    let delta = Point {
        x: offset_x / transform.scale,
        y: offset_y / transform.scale,
    };
    if let Some((index, original, anchor, pointer_start)) = state.resizing.as_mut().map(|resize| {
        resize.changed |= delta.x.abs() > f64::EPSILON || delta.y.abs() > f64::EPSILON;
        (
            resize.index,
            resize.original.clone(),
            resize.anchor,
            resize.pointer_start,
        )
    }) {
        let current = Point {
            x: pointer_start.x + delta.x,
            y: pointer_start.y + delta.y,
        };
        state.annotations[index] = resized_annotation(&original, anchor, current);
        return;
    }
    if let Some(moving) = state.moving.as_mut() {
        moving.changed |= delta.x.abs() > f64::EPSILON || delta.y.abs() > f64::EPSILON;
        let delta = Point {
            x: delta.x,
            y: delta.y,
        };
        let annotation = translated_annotation(&moving.original, delta);
        state.annotations[moving.index] = annotation;
        return;
    }
    let Some(active) = state.active.as_mut() else {
        return;
    };

    active.end = Point {
        x: (active.start.x + delta.x).clamp(0.0, image_width as f64),
        y: (active.start.y + delta.y).clamp(0.0, image_height as f64),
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

fn finish_drag(state: &mut CanvasState) -> bool {
    if let Some(resizing) = state.resizing.take() {
        if resizing.changed {
            commit_snapshot(state, resizing.before);
        }
        return resizing.changed;
    }
    if let Some(moving) = state.moving.take() {
        if moving.changed {
            commit_snapshot(state, moving.before);
        }
        return moving.changed;
    }
    let Some(active) = state.active.take() else {
        return false;
    };
    let Some(image) = state.image.as_ref() else {
        return false;
    };
    let bounds = Bounds::from_points(active.start, active.end);
    if active.tool != Tool::Pen && (bounds.width < 1.0 || bounds.height < 1.0) {
        return false;
    }

    let ActiveAnnotation {
        tool,
        start,
        end,
        points,
        color,
        before,
    } = active;
    let blur_sigma = state.blur_sigma;
    let kind = match tool {
        Tool::Pen => AnnotationKind::Pen(points),
        Tool::Arrow => AnnotationKind::Arrow { start, end },
        Tool::Line => AnnotationKind::Line { start, end },
        Tool::Rectangle => AnnotationKind::Rectangle(bounds),
        Tool::Ellipse => AnnotationKind::Ellipse(bounds),
        Tool::Pixelate => {
            let Some(mosaic) = create_mosaic(image, bounds) else {
                return false;
            };
            AnnotationKind::Pixelate { bounds, mosaic }
        }
        Tool::Blur => {
            let Some(blurred) = create_blurred_region(image, bounds, blur_sigma) else {
                return false;
            };
            AnnotationKind::Blur { bounds, blurred }
        }
        Tool::Highlight => AnnotationKind::Highlight(bounds),
        Tool::Text | Tool::Select | Tool::Number => return false,
    };
    state.annotations.push(Annotation { kind, color });
    state.selected = Some(state.annotations.len() - 1);
    commit_snapshot(state, before);
    true
}

fn hit_test(annotations: &[Annotation], point: Point, tolerance: f64) -> Option<usize> {
    annotations
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, annotation)| {
            annotation_contains(annotation, point, tolerance).then_some(index)
        })
}

fn remove_selected(state: &mut CanvasState) -> bool {
    let Some(index) = state
        .selected
        .filter(|index| *index < state.annotations.len())
    else {
        state.selected = None;
        return false;
    };
    state.annotations.remove(index);
    state.selected = None;
    state.moving = None;
    state.resizing = None;
    true
}

const MAX_UNDO_STEPS: usize = 100;

fn commit_snapshot(state: &mut CanvasState, before: DocumentSnapshot) {
    state.undo_stack.push(before);
    if state.undo_stack.len() > MAX_UNDO_STEPS {
        state.undo_stack.remove(0);
    }
    state.redo_stack.clear();
    state.revision = state.next_revision.max(state.revision + 1);
    state.next_revision = state.revision + 1;
    state.dirty = true;
}

fn undo_state(state: &mut CanvasState) -> bool {
    let Some(previous) = state.undo_stack.pop() else {
        return false;
    };
    state.redo_stack.push(DocumentSnapshot::capture(state));
    previous.restore(state);
    true
}

fn redo_state(state: &mut CanvasState) -> bool {
    let Some(next) = state.redo_stack.pop() else {
        return false;
    };
    state.undo_stack.push(DocumentSnapshot::capture(state));
    next.restore(state);
    true
}

fn selected_or_hit_test(
    annotations: &[Annotation],
    selected: Option<usize>,
    point: Point,
    tolerance: f64,
) -> Option<usize> {
    if let Some(index) = selected {
        if annotations.get(index).is_some_and(|annotation| {
            expanded(annotation_bounds(annotation), tolerance).contains(point)
        }) {
            return Some(index);
        }
    }
    hit_test(annotations, point, tolerance)
}

fn tool_cursor(tool: Tool) -> &'static str {
    match tool {
        Tool::Select => "default",
        Tool::Text => "text",
        Tool::Pen
        | Tool::Arrow
        | Tool::Line
        | Tool::Rectangle
        | Tool::Ellipse
        | Tool::Number
        | Tool::Pixelate
        | Tool::Blur
        | Tool::Highlight => "crosshair",
    }
}

fn cursor_for_position(
    state: &CanvasState,
    width: i32,
    height: i32,
    widget_point: Point,
) -> &'static str {
    if let Some(resizing) = state.resizing.as_ref() {
        return resizing.handle.cursor_name();
    }
    if state.moving.is_some() {
        return "grabbing";
    }

    let tool = state.tool.unwrap_or(Tool::Select);
    if state.active.is_some() || tool != Tool::Select {
        return tool_cursor(tool);
    }
    let Some(image) = state.image.as_ref() else {
        return "default";
    };
    let Some(transform) = ImageTransform::fit(image.width(), image.height(), width, height) else {
        return "default";
    };
    let Some(point) = transform.widget_to_image(widget_point) else {
        return "default";
    };

    if let Some(index) = state.selected {
        if let Some(annotation) = state.annotations.get(index) {
            if let Some(handle) = resize_handle(annotation, point, 10.0 / transform.scale) {
                return handle.cursor_name();
            }
            if annotation_contains(annotation, point, 8.0 / transform.scale) {
                return "move";
            }
        }
    }
    if hit_test(&state.annotations, point, 8.0 / transform.scale).is_some() {
        "grab"
    } else {
        "default"
    }
}

fn set_cursor_for_position(area: &gtk::DrawingArea, state: &CanvasState, point: Point) {
    let cursor = cursor_for_position(state, area.width(), area.height(), point);
    area.set_cursor_from_name(Some(cursor));
}

fn append_number(state: &mut CanvasState, position: Point) {
    let before = DocumentSnapshot::capture(state);
    let value = state.next_number.to_string();
    state.next_number += 1;
    let color = state.color;
    state.annotations.push(Annotation {
        kind: AnnotationKind::Text {
            position,
            value,
            size: 24.0,
        },
        color,
    });
    state.selected = Some(state.annotations.len() - 1);
    commit_snapshot(state, before);
}

fn recolor_selected(state: &mut CanvasState, color: Color) -> bool {
    state.color = color;
    if let Some(index) = state.selected {
        if let Some(annotation) = state.annotations.get_mut(index) {
            if annotation.color == color {
                return false;
            }
            annotation.color = color;
            return true;
        }
    }
    false
}

fn with_opacity(color: Color, opacity: f64) -> Color {
    Color(color.0, color.1, color.2, opacity.clamp(0.0, 1.0))
}

fn annotation_contains(annotation: &Annotation, point: Point, tolerance: f64) -> bool {
    match &annotation.kind {
        AnnotationKind::Pen(points) => {
            points
                .windows(2)
                .any(|segment| distance_to_segment(point, segment[0], segment[1]) <= tolerance)
                || points
                    .first()
                    .is_some_and(|first| distance_to_segment(point, *first, *first) <= tolerance)
        }
        AnnotationKind::Arrow { start, end } | AnnotationKind::Line { start, end } => {
            distance_to_segment(point, *start, *end) <= tolerance
        }
        AnnotationKind::Rectangle(bounds)
        | AnnotationKind::Pixelate { bounds, .. }
        | AnnotationKind::Blur { bounds, .. }
        | AnnotationKind::Highlight(bounds) => expanded(*bounds, tolerance).contains(point),
        AnnotationKind::Ellipse(bounds) => expanded(*bounds, tolerance).contains(point),
        AnnotationKind::Text { .. } => annotation_bounds(annotation).contains(point),
        AnnotationKind::Image { bounds, .. } => bounds.contains(point),
    }
}

fn distance_to_segment(point: Point, start: Point, end: Point) -> f64 {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let length_squared = dx * dx + dy * dy;
    if length_squared == 0.0 {
        return ((point.x - start.x).powi(2) + (point.y - start.y).powi(2)).sqrt();
    }
    let projection =
        (((point.x - start.x) * dx + (point.y - start.y) * dy) / length_squared).clamp(0.0, 1.0);
    let nearest = Point {
        x: start.x + projection * dx,
        y: start.y + projection * dy,
    };
    ((point.x - nearest.x).powi(2) + (point.y - nearest.y).powi(2)).sqrt()
}

fn expanded(bounds: Bounds, amount: f64) -> Bounds {
    Bounds {
        x: bounds.x - amount,
        y: bounds.y - amount,
        width: bounds.width + amount * 2.0,
        height: bounds.height + amount * 2.0,
    }
}

fn resize_handle(annotation: &Annotation, point: Point, tolerance: f64) -> Option<ResizeHandle> {
    let bounds = expanded(annotation_bounds(annotation), 4.0);
    [
        (
            ResizeHandle::TopLeft,
            Point {
                x: bounds.x,
                y: bounds.y,
            },
        ),
        (
            ResizeHandle::TopRight,
            Point {
                x: bounds.x + bounds.width,
                y: bounds.y,
            },
        ),
        (
            ResizeHandle::BottomLeft,
            Point {
                x: bounds.x,
                y: bounds.y + bounds.height,
            },
        ),
        (
            ResizeHandle::BottomRight,
            Point {
                x: bounds.x + bounds.width,
                y: bounds.y + bounds.height,
            },
        ),
    ]
    .into_iter()
    .find_map(|(handle, position)| {
        (distance_to_segment(point, position, position) <= tolerance).then_some(handle)
    })
}

fn opposite_corner(bounds: Bounds, handle: ResizeHandle) -> Point {
    match handle {
        ResizeHandle::TopLeft => Point {
            x: bounds.x + bounds.width,
            y: bounds.y + bounds.height,
        },
        ResizeHandle::TopRight => Point {
            x: bounds.x,
            y: bounds.y + bounds.height,
        },
        ResizeHandle::BottomLeft => Point {
            x: bounds.x + bounds.width,
            y: bounds.y,
        },
        ResizeHandle::BottomRight => Point {
            x: bounds.x,
            y: bounds.y,
        },
    }
}

fn resized_annotation(annotation: &Annotation, anchor: Point, dragged: Point) -> Annotation {
    let original_bounds = annotation_bounds(annotation);
    let resized_bounds = Bounds::from_points(anchor, dragged);
    let map = |point: Point| {
        let relative_x = (point.x - original_bounds.x) / original_bounds.width.max(1.0);
        let relative_y = (point.y - original_bounds.y) / original_bounds.height.max(1.0);
        Point {
            x: resized_bounds.x + relative_x * resized_bounds.width,
            y: resized_bounds.y + relative_y * resized_bounds.height,
        }
    };
    let kind = match &annotation.kind {
        AnnotationKind::Pen(points) => {
            AnnotationKind::Pen(points.iter().copied().map(map).collect())
        }
        AnnotationKind::Arrow { start, end } => AnnotationKind::Arrow {
            start: map(*start),
            end: map(*end),
        },
        AnnotationKind::Line { start, end } => AnnotationKind::Line {
            start: map(*start),
            end: map(*end),
        },
        AnnotationKind::Rectangle(_) => AnnotationKind::Rectangle(resized_bounds),
        AnnotationKind::Ellipse(_) => AnnotationKind::Ellipse(resized_bounds),
        AnnotationKind::Text {
            position,
            value,
            size,
        } => {
            let scale_x = resized_bounds.width / original_bounds.width.max(1.0);
            let scale_y = resized_bounds.height / original_bounds.height.max(1.0);
            AnnotationKind::Text {
                position: map(*position),
                value: value.clone(),
                size: (size * (scale_x + scale_y) / 2.0).max(4.0),
            }
        }
        AnnotationKind::Image { image, .. } => AnnotationKind::Image {
            bounds: resized_bounds,
            image: image.clone(),
        },
        AnnotationKind::Pixelate { mosaic, .. } => AnnotationKind::Pixelate {
            bounds: resized_bounds,
            mosaic: mosaic.clone(),
        },
        AnnotationKind::Blur { blurred, .. } => AnnotationKind::Blur {
            bounds: resized_bounds,
            blurred: blurred.clone(),
        },
        AnnotationKind::Highlight(_) => AnnotationKind::Highlight(resized_bounds),
    };
    Annotation {
        kind,
        color: annotation.color,
    }
}

fn translated_annotation(annotation: &Annotation, delta: Point) -> Annotation {
    let translate = |point: Point| Point {
        x: point.x + delta.x,
        y: point.y + delta.y,
    };
    let move_bounds = |bounds: Bounds| Bounds {
        x: bounds.x + delta.x,
        y: bounds.y + delta.y,
        ..bounds
    };
    let kind = match &annotation.kind {
        AnnotationKind::Pen(points) => {
            AnnotationKind::Pen(points.iter().copied().map(translate).collect())
        }
        AnnotationKind::Arrow { start, end } => AnnotationKind::Arrow {
            start: translate(*start),
            end: translate(*end),
        },
        AnnotationKind::Line { start, end } => AnnotationKind::Line {
            start: translate(*start),
            end: translate(*end),
        },
        AnnotationKind::Rectangle(bounds) => AnnotationKind::Rectangle(move_bounds(*bounds)),
        AnnotationKind::Ellipse(bounds) => AnnotationKind::Ellipse(move_bounds(*bounds)),
        AnnotationKind::Text {
            position,
            value,
            size,
        } => AnnotationKind::Text {
            position: translate(*position),
            value: value.clone(),
            size: *size,
        },
        AnnotationKind::Image { bounds, image } => AnnotationKind::Image {
            bounds: move_bounds(*bounds),
            image: image.clone(),
        },
        AnnotationKind::Pixelate { bounds, mosaic } => AnnotationKind::Pixelate {
            bounds: move_bounds(*bounds),
            mosaic: mosaic.clone(),
        },
        AnnotationKind::Blur { bounds, blurred } => AnnotationKind::Blur {
            bounds: move_bounds(*bounds),
            blurred: blurred.clone(),
        },
        AnnotationKind::Highlight(bounds) => AnnotationKind::Highlight(move_bounds(*bounds)),
    };
    Annotation {
        kind,
        color: annotation.color,
    }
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

fn create_blurred_region(image: &Pixbuf, bounds: Bounds, sigma: f32) -> Option<Pixbuf> {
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
    let channels = crop.n_channels() as usize;
    let rowstride = crop.rowstride() as usize;
    let pixels = crop.read_pixel_bytes();
    let pixels = pixels.as_ref();
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    for row in 0..height as usize {
        for column in 0..width as usize {
            let offset = row * rowstride + column * channels;
            let alpha = if channels == 4 {
                pixels[offset + 3]
            } else {
                255
            };
            rgba.extend_from_slice(&[
                pixels[offset],
                pixels[offset + 1],
                pixels[offset + 2],
                alpha,
            ]);
        }
    }
    let rgba = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(width as u32, height as u32, rgba)?;
    let blurred = image::imageops::blur(&rgba, sigma.max(0.1));
    let bytes = gtk::glib::Bytes::from_owned(blurred.into_raw());
    Some(Pixbuf::from_bytes(
        &bytes,
        gdk_pixbuf::Colorspace::Rgb,
        true,
        8,
        width,
        height,
        width * 4,
    ))
}

pub struct RenderedImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn render_image(image: &Pixbuf, annotations: &[Annotation]) -> Result<RenderedImage> {
    let surface = gtk::cairo::ImageSurface::create(
        gtk::cairo::Format::ARgb32,
        image.width(),
        image.height(),
    )?;
    let context = gtk::cairo::Context::new(&surface)?;
    context.set_source_pixbuf(image, 0.0, 0.0);
    context.paint()?;
    for annotation in annotations {
        draw_annotation(&context, annotation, 1.0);
    }
    drop(context);

    let width = image.width() as usize;
    let height = image.height() as usize;
    let stride = surface.stride() as usize;
    let mut rgba = Vec::with_capacity(width * height * 4);
    surface.with_data(|data| {
        for y in 0..height {
            for x in 0..width {
                let offset = y * stride + x * 4;
                #[cfg(target_endian = "little")]
                let (red, green, blue, alpha) = (
                    data[offset + 2],
                    data[offset + 1],
                    data[offset],
                    data[offset + 3],
                );
                #[cfg(target_endian = "big")]
                let (red, green, blue, alpha) = (
                    data[offset + 1],
                    data[offset + 2],
                    data[offset + 3],
                    data[offset],
                );
                rgba.extend_from_slice(&[
                    unpremultiply(red, alpha),
                    unpremultiply(green, alpha),
                    unpremultiply(blue, alpha),
                    alpha,
                ]);
            }
        }
    })?;

    Ok(RenderedImage {
        width: width as u32,
        height: height as u32,
        rgba,
    })
}

fn unpremultiply(color: u8, alpha: u8) -> u8 {
    if alpha == 0 {
        0
    } else {
        ((color as u16 * 255 + alpha as u16 / 2) / alpha as u16).min(255) as u8
    }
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

    for (index, annotation) in state.annotations.iter().enumerate() {
        draw_annotation(context, annotation, transform.scale);
        if state.selected == Some(index) {
            draw_selection(context, annotation, transform.scale);
        }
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
        AnnotationKind::Text {
            position,
            value,
            size,
        } => draw_text(context, *position, value, *size, scale),
        AnnotationKind::Image { bounds, image } => {
            draw_pixbuf_in_bounds(context, *bounds, image);
        }
        AnnotationKind::Pixelate { bounds, mosaic } => {
            draw_mosaic(context, *bounds, mosaic);
        }
        AnnotationKind::Blur { bounds, blurred } => {
            draw_pixbuf_in_bounds(context, *bounds, blurred);
        }
        AnnotationKind::Highlight(bounds) => {
            let _ = context.save();
            context.rectangle(bounds.x, bounds.y, bounds.width, bounds.height);
            let _ = context.fill();
            let _ = context.restore();
        }
    }
}

fn draw_active(context: &gtk::cairo::Context, active: &ActiveAnnotation, scale: f64) {
    active.color.apply(context);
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
        Tool::Rectangle | Tool::Pixelate | Tool::Blur => {
            let bounds = Bounds::from_points(active.start, active.end);
            context.set_dash(&[8.0 / scale, 5.0 / scale], 0.0);
            context.rectangle(bounds.x, bounds.y, bounds.width, bounds.height);
            let _ = context.stroke();
            context.set_dash(&[], 0.0);
        }
        Tool::Highlight => {
            let bounds = Bounds::from_points(active.start, active.end);
            let _ = context.save();
            context.rectangle(bounds.x, bounds.y, bounds.width, bounds.height);
            let _ = context.fill_preserve();
            context.set_source_rgba(1.0, 1.0, 1.0, 0.8);
            context.set_line_width(1.5 / scale);
            let _ = context.stroke();
            let _ = context.restore();
        }
        Tool::Ellipse => draw_ellipse(context, Bounds::from_points(active.start, active.end)),
        Tool::Text | Tool::Select | Tool::Number => {}
    }
}

fn draw_pixbuf_in_bounds(context: &gtk::cairo::Context, bounds: Bounds, pixbuf: &Pixbuf) {
    let _ = context.save();
    context.translate(bounds.x, bounds.y);
    context.scale(
        bounds.width / pixbuf.width() as f64,
        bounds.height / pixbuf.height() as f64,
    );
    context.set_source_pixbuf(pixbuf, 0.0, 0.0);
    let _ = context.paint();
    let _ = context.restore();
}

fn annotation_bounds(annotation: &Annotation) -> Bounds {
    match &annotation.kind {
        AnnotationKind::Pen(points) => {
            let Some(first) = points.first() else {
                return Bounds {
                    x: 0.0,
                    y: 0.0,
                    width: 0.0,
                    height: 0.0,
                };
            };
            let (min_x, max_x, min_y, max_y) = points.iter().fold(
                (first.x, first.x, first.y, first.y),
                |(min_x, max_x, min_y, max_y), point| {
                    (
                        min_x.min(point.x),
                        max_x.max(point.x),
                        min_y.min(point.y),
                        max_y.max(point.y),
                    )
                },
            );
            Bounds {
                x: min_x,
                y: min_y,
                width: max_x - min_x,
                height: max_y - min_y,
            }
        }
        AnnotationKind::Arrow { start, end } | AnnotationKind::Line { start, end } => {
            Bounds::from_points(*start, *end)
        }
        AnnotationKind::Rectangle(bounds)
        | AnnotationKind::Ellipse(bounds)
        | AnnotationKind::Image { bounds, .. }
        | AnnotationKind::Pixelate { bounds, .. }
        | AnnotationKind::Blur { bounds, .. }
        | AnnotationKind::Highlight(bounds) => *bounds,
        AnnotationKind::Text {
            position,
            value,
            size,
        } => Bounds {
            x: position.x,
            y: position.y - size,
            width: (value.lines().map(str::len).max().unwrap_or(1) as f64 * size * 0.65).max(12.0),
            height: value.lines().count().max(1) as f64 * size * 1.25,
        },
    }
}

fn draw_selection(context: &gtk::cairo::Context, annotation: &Annotation, scale: f64) {
    let bounds = expanded(annotation_bounds(annotation), 4.0 / scale);
    context.set_source_rgba(0.20, 0.55, 0.95, 0.95);
    context.set_line_width(1.5 / scale);
    context.set_dash(&[5.0 / scale, 4.0 / scale], 0.0);
    context.rectangle(bounds.x, bounds.y, bounds.width, bounds.height);
    let _ = context.stroke();
    context.set_dash(&[], 0.0);

    let handle_size = 6.0 / scale;
    context.set_source_rgb(1.0, 1.0, 1.0);
    for (x, y) in [
        (bounds.x, bounds.y),
        (bounds.x + bounds.width, bounds.y),
        (bounds.x, bounds.y + bounds.height),
        (bounds.x + bounds.width, bounds.y + bounds.height),
    ] {
        context.rectangle(
            x - handle_size / 2.0,
            y - handle_size / 2.0,
            handle_size,
            handle_size,
        );
        let _ = context.fill();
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

fn draw_text(context: &gtk::cairo::Context, position: Point, value: &str, size: f64, scale: f64) {
    context.select_font_face(
        "Sans",
        gtk::cairo::FontSlant::Normal,
        gtk::cairo::FontWeight::Bold,
    );
    context.set_font_size(size / scale);
    for (index, line) in value.lines().enumerate() {
        context.move_to(position.x, position.y + index as f64 * size * 1.25 / scale);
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

    #[test]
    fn hit_testing_selects_the_topmost_object() {
        let annotation = |x| Annotation {
            kind: AnnotationKind::Rectangle(Bounds {
                x,
                y: 10.0,
                width: 40.0,
                height: 30.0,
            }),
            color: Color::DEFAULT,
        };

        assert_eq!(
            hit_test(
                &[annotation(10.0), annotation(20.0)],
                Point { x: 25.0, y: 20.0 },
                3.0
            ),
            Some(1)
        );
        assert_eq!(
            hit_test(&[annotation(10.0)], Point { x: 100.0, y: 80.0 }, 3.0),
            None
        );
    }

    #[test]
    fn moving_annotation_translates_rectangle_without_changing_its_size() {
        let annotation = Annotation {
            kind: AnnotationKind::Rectangle(Bounds {
                x: 10.0,
                y: 20.0,
                width: 40.0,
                height: 30.0,
            }),
            color: Color::DEFAULT,
        };

        let moved = translated_annotation(&annotation, Point { x: 5.0, y: -3.0 });
        let AnnotationKind::Rectangle(bounds) = moved.kind else {
            panic!("rectangle kind should be preserved");
        };

        assert_eq!(
            bounds,
            Bounds {
                x: 15.0,
                y: 17.0,
                width: 40.0,
                height: 30.0
            }
        );
    }

    #[test]
    fn resize_handle_drag_resizes_rectangle_around_opposite_corner() {
        let annotation = Annotation {
            kind: AnnotationKind::Rectangle(Bounds {
                x: 10.0,
                y: 20.0,
                width: 40.0,
                height: 30.0,
            }),
            color: Color::DEFAULT,
        };
        let handle_point = Point { x: 6.0, y: 16.0 };
        let handle = resize_handle(&annotation, handle_point, 4.0).unwrap();
        assert!(matches!(handle, ResizeHandle::TopLeft));

        let resized = resized_annotation(
            &annotation,
            opposite_corner(annotation_bounds(&annotation), handle),
            Point { x: 0.0, y: 0.0 },
        );
        let AnnotationKind::Rectangle(bounds) = resized.kind else {
            panic!("rectangle kind should be preserved");
        };

        assert_eq!(
            bounds,
            Bounds {
                x: 0.0,
                y: 0.0,
                width: 50.0,
                height: 50.0
            }
        );
        assert_eq!(
            (bounds.x + bounds.width, bounds.y + bounds.height),
            (50.0, 50.0)
        );
    }

    #[test]
    fn resizing_text_changes_its_font_size() {
        let annotation = Annotation {
            kind: AnnotationKind::Text {
                position: Point { x: 20.0, y: 30.0 },
                value: "Label".into(),
                size: 20.0,
            },
            color: Color::DEFAULT,
        };
        let original_bounds = annotation_bounds(&annotation);
        let resized = resized_annotation(
            &annotation,
            Point {
                x: original_bounds.x,
                y: original_bounds.y,
            },
            Point {
                x: original_bounds.x + original_bounds.width * 2.0,
                y: original_bounds.y + original_bounds.height * 2.0,
            },
        );

        let AnnotationKind::Text { size, .. } = resized.kind else {
            panic!("text kind should be preserved");
        };
        assert_eq!(size, 40.0);
    }

    #[test]
    fn cursor_mapping_tracks_tool_object_and_resize_handle() {
        assert_eq!(tool_cursor(Tool::Text), "text");
        assert_eq!(tool_cursor(Tool::Pen), "crosshair");

        let image = Pixbuf::new(gdk_pixbuf::Colorspace::Rgb, true, 8, 100, 100).unwrap();
        let annotation = Annotation {
            kind: AnnotationKind::Rectangle(Bounds {
                x: 10.0,
                y: 10.0,
                width: 40.0,
                height: 30.0,
            }),
            color: Color::DEFAULT,
        };
        let transform = ImageTransform::fit(100, 100, 300, 300).unwrap();
        let mut state = CanvasState {
            image: Some(image),
            annotations: vec![annotation],
            selected: Some(0),
            tool: Some(Tool::Select),
            ..CanvasState::default()
        };

        assert_eq!(
            cursor_for_position(
                &state,
                300,
                300,
                transform.image_to_widget(Point { x: 20.0, y: 20.0 })
            ),
            "move"
        );
        assert_eq!(
            cursor_for_position(
                &state,
                300,
                300,
                transform.image_to_widget(Point { x: 6.0, y: 6.0 })
            ),
            "nwse-resize"
        );
        state.selected = None;
        assert_eq!(
            cursor_for_position(
                &state,
                300,
                300,
                transform.image_to_widget(Point { x: 20.0, y: 20.0 })
            ),
            "grab"
        );
    }

    #[test]
    fn selected_bounds_retain_selection_away_from_rendered_pixels() {
        let line = Annotation {
            kind: AnnotationKind::Line {
                start: Point { x: 0.0, y: 0.0 },
                end: Point { x: 100.0, y: 100.0 },
            },
            color: Color::DEFAULT,
        };
        let point_inside_bounds_but_off_line = Point { x: 10.0, y: 90.0 };

        assert_eq!(
            hit_test(
                std::slice::from_ref(&line),
                point_inside_bounds_but_off_line,
                3.0
            ),
            None
        );
        assert_eq!(
            selected_or_hit_test(
                std::slice::from_ref(&line),
                Some(0),
                point_inside_bounds_but_off_line,
                3.0
            ),
            Some(0)
        );
        assert_eq!(
            selected_or_hit_test(&[line], None, point_inside_bounds_but_off_line, 3.0),
            None
        );
    }

    #[test]
    fn delete_removes_only_the_selected_annotation() {
        let make_annotation = |x| Annotation {
            kind: AnnotationKind::Rectangle(Bounds {
                x,
                y: 10.0,
                width: 20.0,
                height: 20.0,
            }),
            color: Color::DEFAULT,
        };
        let mut state = CanvasState {
            annotations: vec![make_annotation(0.0), make_annotation(30.0)],
            selected: Some(0),
            ..CanvasState::default()
        };

        assert!(remove_selected(&mut state));
        assert_eq!(state.annotations.len(), 1);
        assert_eq!(annotation_bounds(&state.annotations[0]).x, 30.0);
        assert_eq!(state.selected, None);
        assert!(!remove_selected(&mut state));
        assert_eq!(state.annotations.len(), 1);
    }

    #[test]
    fn numbering_starts_at_one_and_increments_on_each_placement() {
        let mut state = CanvasState {
            next_number: 1,
            ..CanvasState::default()
        };
        append_number(&mut state, Point { x: 4.0, y: 8.0 });
        append_number(&mut state, Point { x: 20.0, y: 30.0 });

        let values = state
            .annotations
            .iter()
            .map(|annotation| match &annotation.kind {
                AnnotationKind::Text { value, .. } => value.as_str(),
                _ => panic!("number tool should create text annotations"),
            })
            .collect::<Vec<_>>();
        assert_eq!(values, vec!["1", "2"]);
    }

    #[test]
    fn recoloring_updates_only_the_selected_annotation() {
        let mut state = CanvasState {
            selected: Some(0),
            ..CanvasState::default()
        };
        state.annotations = vec![
            Annotation {
                kind: AnnotationKind::Text {
                    position: Point { x: 0.0, y: 0.0 },
                    value: "selected".into(),
                    size: 24.0,
                },
                color: Color::DEFAULT,
            },
            Annotation {
                kind: AnnotationKind::Text {
                    position: Point { x: 0.0, y: 0.0 },
                    value: "other".into(),
                    size: 24.0,
                },
                color: Color::DEFAULT,
            },
        ];
        let new_color = Color(0.1, 0.2, 0.3, 1.0);

        recolor_selected(&mut state, new_color);

        assert_eq!(state.annotations[0].color, new_color);
        assert_eq!(state.annotations[1].color, Color::DEFAULT);
        assert_eq!(state.color, new_color);
    }

    #[test]
    fn resetting_image_clears_document_history_and_invalidates_loads() {
        let mut state = CanvasState {
            next_number: 1,
            tool: Some(Tool::Pen),
            ..CanvasState::default()
        };
        state.reset_image(Pixbuf::new(gdk_pixbuf::Colorspace::Rgb, true, 8, 2, 2));
        let generation = state.image_generation;
        append_number(&mut state, Point { x: 10.0, y: 20.0 });
        append_number(&mut state, Point { x: 30.0, y: 40.0 });
        assert!(undo_state(&mut state));

        state.reset_image(None);

        assert!(state.image.is_none());
        assert!(state.annotations.is_empty());
        assert!(state.undo_stack.is_empty());
        assert!(state.redo_stack.is_empty());
        assert!(!state.dirty);
        assert!(state.selected.is_none());
        assert_eq!(state.next_number, 1);
        assert_ne!(state.image_generation, generation);
        assert!(matches!(state.tool, Some(Tool::Pen)));
    }

    #[test]
    fn undo_and_redo_restore_annotations_and_dirty_state() {
        let mut state = CanvasState {
            next_number: 1,
            ..CanvasState::default()
        };

        append_number(&mut state, Point { x: 10.0, y: 20.0 });
        assert!(state.dirty);
        assert_eq!(state.annotations.len(), 1);

        assert!(undo_state(&mut state));
        assert!(!state.dirty);
        assert!(state.annotations.is_empty());

        assert!(redo_state(&mut state));
        assert!(state.dirty);
        assert_eq!(state.annotations.len(), 1);
    }

    #[test]
    fn a_new_edit_after_undo_clears_the_redo_branch() {
        let mut state = CanvasState {
            next_number: 1,
            ..CanvasState::default()
        };

        append_number(&mut state, Point { x: 10.0, y: 20.0 });
        assert!(undo_state(&mut state));
        assert!(!state.redo_stack.is_empty());

        append_number(&mut state, Point { x: 30.0, y: 40.0 });

        assert!(state.redo_stack.is_empty());
        assert_eq!(state.annotations.len(), 1);
        let AnnotationKind::Text { value, .. } = &state.annotations[0].kind else {
            panic!("number tool should create text annotations");
        };
        assert_eq!(value, "1");
    }

    #[test]
    fn undoing_away_from_a_saved_revision_marks_dirty_and_redo_cleans_it() {
        let mut state = CanvasState {
            next_number: 1,
            ..CanvasState::default()
        };
        append_number(&mut state, Point { x: 10.0, y: 20.0 });
        state.saved_revision = state.revision;
        state.dirty = false;

        assert!(undo_state(&mut state));
        assert!(state.dirty);
        assert!(redo_state(&mut state));
        assert!(!state.dirty);
    }

    #[test]
    fn export_rendering_keeps_original_image_dimensions() {
        let image = Pixbuf::new(gdk_pixbuf::Colorspace::Rgb, true, 8, 24, 12).unwrap();
        image.fill(0xff0000ff);
        let rendered = render_image(&image, &[]).unwrap();

        assert_eq!((rendered.width, rendered.height), (24, 12));
        assert_eq!(&rendered.rgba[..4], &[255, 0, 0, 255]);
    }

    #[test]
    fn blur_processes_only_the_selected_region_at_full_dimensions() {
        let width = 9;
        let height = 9;
        let mut pixels = vec![255; width * height * 4];
        let center = (4 * width + 4) * 4;
        pixels[center..center + 4].copy_from_slice(&[0, 0, 0, 255]);
        let bytes = gtk::glib::Bytes::from_owned(pixels);
        let image = Pixbuf::from_bytes(
            &bytes,
            gdk_pixbuf::Colorspace::Rgb,
            true,
            8,
            width as i32,
            height as i32,
            width as i32 * 4,
        );

        let blurred = create_blurred_region(
            &image,
            Bounds {
                x: 0.0,
                y: 0.0,
                width: width as f64,
                height: height as f64,
            },
            1.5,
        )
        .unwrap();
        let result = blurred.read_pixel_bytes();
        let result = result.as_ref();

        assert_eq!(
            (blurred.width(), blurred.height()),
            (width as i32, height as i32)
        );
        assert!(result[center] > 0);
        assert!(result[center] < 255);
        assert!(result[(4 * width + 3) * 4] > 0);
    }

    #[test]
    fn highlight_opacity_is_clamped_and_applied_to_color() {
        assert_eq!(
            with_opacity(Color(0.2, 0.4, 0.6, 1.0), 0.35),
            Color(0.2, 0.4, 0.6, 0.35)
        );
        assert_eq!(with_opacity(Color::DEFAULT, 1.5).3, 1.0);
    }
}
