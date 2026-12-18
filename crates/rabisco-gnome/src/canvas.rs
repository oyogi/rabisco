//! the paper: a widget you draw on with pen, brush and eraser.
//!
//! strokes are stored in normalised coordinates, so the drawing survives
//! resizes and renders at any resolution. ink is stored as black whatever the
//! paper looks like, so searches always see dark lines.

use std::cell::{Cell, RefCell};
use std::sync::OnceLock;

use gtk::glib::subclass::Signal;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk, prelude::*};
use rabisco_core::{RgbaImage, Sketch, Stroke};

pub const INK: [u8; 3] = [0, 0, 0];
/// how ink looks on light paper (dark, slightly warm) and on dark paper.
const PENCIL: (f32, f32, f32) = (0.141, 0.122, 0.192);
const CHALK: (f32, f32, f32) = (0.96, 0.96, 0.95);
const PEN_WIDTH: f32 = 0.006;
const BRUSH_WIDTH: f32 = 0.05;
const ERASER_RADIUS: f32 = 14.0;
const CORNER: f32 = 14.0;

/// Owned strokes and dimensions, safe to rasterise on the search worker.
pub struct Drawing {
    sketch: Sketch,
    width: u32,
    height: u32,
}

impl Drawing {
    pub fn render(self) -> RgbaImage {
        self.sketch.render(self.width, self.height, 2.0)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Pen,
    Brush,
    Eraser,
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct SketchCanvas {
        pub strokes: RefCell<Vec<Stroke>>,
        pub current: RefCell<Option<Stroke>>,
        pub history: RefCell<Vec<Vec<Stroke>>>,
        pub future: RefCell<Vec<Vec<Stroke>>>,
        pub before_erase: RefCell<Option<Vec<Stroke>>>,
        pub tool: Cell<Tool>,
        pub color: Cell<[u8; 3]>,
        pub settings: RefCell<Option<gtk::gio::Settings>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for SketchCanvas {
        const NAME: &'static str = "RabiscoSketchCanvas";
        type Type = super::SketchCanvas;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_css_name("sketchcanvas");
            klass.set_accessible_role(gtk::AccessibleRole::Img);
        }
    }

    impl ObjectImpl for SketchCanvas {
        fn signals() -> &'static [Signal] {
            static SIGNALS: OnceLock<Vec<Signal>> = OnceLock::new();
            SIGNALS.get_or_init(|| vec![Signal::builder("changed").build()])
        }

        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.set_hexpand(true);
            obj.set_vexpand(true);
            obj.set_focusable(true);
            obj.set_cursor_from_name(Some("crosshair"));
            obj.update_property(&[gtk::accessible::Property::Label(&gettextrs::gettext("Drawing paper"))]);

            let drag = gtk::GestureDrag::new();
            drag.connect_drag_begin(glib::clone!(
                #[weak]
                obj,
                move |_, x, y| obj.imp().begin(x as f32, y as f32)
            ));
            drag.connect_drag_update(glib::clone!(
                #[weak]
                obj,
                move |g, dx, dy| {
                    if let Some((x, y)) = g.start_point() {
                        obj.imp().extend((x + dx) as f32, (y + dy) as f32);
                    }
                }
            ));
            drag.connect_drag_end(glib::clone!(
                #[weak]
                obj,
                move |_, _, _| obj.imp().finish()
            ));
            obj.add_controller(drag);

            adw::StyleManager::default().connect_dark_notify(glib::clone!(
                #[weak]
                obj,
                move |_| obj.queue_draw()
            ));
            if let Some(settings) = crate::config::settings() {
                settings.connect_changed(
                    Some("paper"),
                    glib::clone!(
                        #[weak]
                        obj,
                        move |_, _| obj.queue_draw()
                    ),
                );
                self.settings.replace(Some(settings));
            }
        }
    }

    impl WidgetImpl for SketchCanvas {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let obj = self.obj();
            let (w, h) = (obj.width() as f32, obj.height() as f32);
            if w < 1.0 || h < 1.0 {
                return;
            }
            let style_dark = adw::StyleManager::default().is_dark();
            let dark = match self.settings.borrow().as_ref().map(|s| s.string("paper")).as_deref() {
                Some("dark") => true,
                Some("light") => false,
                _ => style_dark,
            };
            // on dark paper ink is chalk. light paper is dimmer in dark mode, so it does not glare
            let (r, g, b) = if dark { CHALK } else { PENCIL };
            let ink = |alpha: f32| gdk::RGBA::new(r, g, b, alpha);
            let paper = match (dark, style_dark) {
                (true, _) => gdk::RGBA::new(0.16, 0.16, 0.18, 1.0),
                (false, true) => gdk::RGBA::new(0.85, 0.845, 0.83, 1.0),
                (false, false) => gdk::RGBA::new(1.0, 1.0, 0.992, 1.0),
            };
            let rect = graphene::Rect::new(0.0, 0.0, w, h);
            let rounded = gsk::RoundedRect::from_rect(rect, CORNER);

            snapshot.append_outset_shadow(&rounded, &gdk::RGBA::new(0.0, 0.0, 0.0, 0.10), 0.0, 1.0, 0.0, 4.0);
            snapshot.push_rounded_clip(&rounded);
            snapshot.append_color(&paper, &rect);

            let dot = ink(if dark { 0.10 } else { 0.09 });
            let step = 24.0;
            let mut y = step;
            while y < h {
                let mut x = step;
                while x < w {
                    snapshot.append_color(&dot, &graphene::Rect::new(x - 1.0, y - 1.0, 2.0, 2.0));
                    x += step;
                }
                y += step;
            }

            let strokes = self.strokes.borrow();
            let current = self.current.borrow();
            for stroke in strokes.iter().chain(current.iter()) {
                let Some(path) = path(stroke, w, h) else { continue };
                let width = (stroke.width * w).max(1.5);
                let line = |width: f32| {
                    let line = gsk::Stroke::new(width);
                    line.set_line_cap(gsk::LineCap::Round);
                    line.set_line_join(gsk::LineJoin::Round);
                    line
                };
                let color = if stroke.color == INK {
                    ink(1.0)
                } else {
                    let [r, g, b] = stroke.color.map(|c| f32::from(c) / 255.0);
                    gdk::RGBA::new(r, g, b, 1.0)
                };
                if !dark && stroke.color.iter().all(|&c| c > 230) {
                    // white paint needs an edge to show on white paper
                    snapshot.append_stroke(&path, &line(width + 2.0), &ink(0.25));
                }
                snapshot.append_stroke(&path, &line(width), &color);
            }
            snapshot.pop();

            let edge = ink(0.12);
            snapshot.append_border(&rounded, &[1.0; 4], &[edge; 4]);
        }
    }

    impl SketchCanvas {
        fn normalised(&self, x: f32, y: f32) -> [f32; 2] {
            let obj = self.obj();
            [(x / obj.width().max(1) as f32).clamp(0.0, 1.0), (y / obj.height().max(1) as f32).clamp(0.0, 1.0)]
        }

        fn begin(&self, x: f32, y: f32) {
            self.obj().grab_focus();
            match self.tool.get() {
                Tool::Eraser => {
                    self.before_erase.replace(Some(self.strokes.borrow().clone()));
                    self.erase(x, y);
                }
                tool => {
                    let width = if tool == Tool::Brush { BRUSH_WIDTH } else { PEN_WIDTH };
                    let stroke = Stroke { color: self.color.get(), width, points: vec![self.normalised(x, y)] };
                    self.current.replace(Some(stroke));
                }
            }
            self.obj().queue_draw();
        }

        fn extend(&self, x: f32, y: f32) {
            if self.tool.get() == Tool::Eraser {
                self.erase(x, y);
            } else if let Some(stroke) = self.current.borrow_mut().as_mut() {
                let p = self.normalised(x, y);
                // skip sub-pixel jitter.
                let last = stroke.points.last().copied().unwrap_or(p);
                if (p[0] - last[0]).hypot(p[1] - last[1]) * self.obj().width() as f32 >= 1.5 {
                    stroke.points.push(p);
                }
            }
            self.obj().queue_draw();
        }

        fn finish(&self) {
            if self.tool.get() == Tool::Eraser {
                if let Some(before) = self.before_erase.take()
                    && before.len() != self.strokes.borrow().len()
                {
                    self.history.borrow_mut().push(before);
                    self.future.borrow_mut().clear();
                    self.obj().emit_by_name::<()>("changed", &[]);
                }
                return;
            }
            let Some(stroke) = self.current.take() else { return };
            let before = self.strokes.borrow().clone();
            self.history.borrow_mut().push(before);
            self.future.borrow_mut().clear();
            self.strokes.borrow_mut().push(stroke);
            self.obj().queue_draw();
            self.obj().emit_by_name::<()>("changed", &[]);
        }

        /// removes every stroke passing near `(x, y)`.
        fn erase(&self, x: f32, y: f32) {
            let obj = self.obj();
            let (w, h) = (obj.width() as f32, obj.height() as f32);
            self.strokes.borrow_mut().retain(|s| {
                let reach = ERASER_RADIUS + s.width * w / 2.0;
                let near = |a: [f32; 2], b: [f32; 2]| {
                    distance_to_segment((x, y), (a[0] * w, a[1] * h), (b[0] * w, b[1] * h)) < reach
                };
                match s.points.as_slice() {
                    [p] => !near(*p, *p),
                    points => !points.windows(2).any(|seg| near(seg[0], seg[1])),
                }
            });
        }
    }

    /// the same quadratic smoothing the search renderer uses.
    fn path(stroke: &Stroke, w: f32, h: f32) -> Option<gsk::Path> {
        let p = |q: [f32; 2]| (q[0] * w, q[1] * h);
        let builder = gsk::PathBuilder::new();
        match stroke.points.as_slice() {
            [] => return None,
            [only] => {
                let (x, y) = p(*only);
                builder.move_to(x, y);
                builder.line_to(x + 0.01, y);
            }
            points => {
                let (x, y) = p(points[0]);
                builder.move_to(x, y);
                for pair in points[1..].windows(2) {
                    let ((cx, cy), (nx, ny)) = (p(pair[0]), p(pair[1]));
                    builder.quad_to(cx, cy, f32::midpoint(cx, nx), f32::midpoint(cy, ny));
                }
                let (x, y) = p(points[points.len() - 1]);
                builder.line_to(x, y);
            }
        }
        Some(builder.to_path())
    }

    fn distance_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx * dx + dy * dy;
        let t = if len == 0.0 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len).clamp(0.0, 1.0) };
        (p.0 - (a.0 + t * dx)).hypot(p.1 - (a.1 + t * dy))
    }
}

glib::wrapper! {
    pub struct SketchCanvas(ObjectSubclass<imp::SketchCanvas>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Default for SketchCanvas {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl SketchCanvas {
    pub fn set_tool(&self, tool: Tool) {
        self.imp().tool.set(tool);
    }

    pub fn set_color(&self, color: [u8; 3]) {
        self.imp().color.set(color);
    }

    pub fn is_blank(&self) -> bool {
        self.imp().strokes.borrow().is_empty()
    }

    pub fn can_undo(&self) -> bool {
        !self.imp().history.borrow().is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.imp().future.borrow().is_empty()
    }

    fn restore(&self, from_history: bool) {
        let imp = self.imp();
        let (from, to) = if from_history { (&imp.history, &imp.future) } else { (&imp.future, &imp.history) };
        let Some(state) = from.borrow_mut().pop() else { return };
        let now = imp.strokes.replace(state);
        to.borrow_mut().push(now);
        self.queue_draw();
        self.emit_by_name::<()>("changed", &[]);
    }

    pub fn undo(&self) {
        self.restore(true);
    }

    pub fn redo(&self) {
        self.restore(false);
    }

    pub fn clear(&self) {
        if self.is_blank() {
            return;
        }
        let imp = self.imp();
        let before = imp.strokes.take();
        imp.history.borrow_mut().push(before);
        imp.future.borrow_mut().clear();
        self.queue_draw();
        self.emit_by_name::<()>("changed", &[]);
    }

    /// replaces the drawing, keeping the old one in the undo history.
    pub fn load(&self, strokes: Vec<Stroke>) {
        let imp = self.imp();
        let before = imp.strokes.replace(strokes);
        imp.history.borrow_mut().push(before);
        imp.future.borrow_mut().clear();
        self.queue_draw();
        self.emit_by_name::<()>("changed", &[]);
    }

    /// Capture the drawing without painting it on the GTK thread.
    pub fn drawing(&self) -> Option<Drawing> {
        if self.is_blank() {
            return None;
        }
        let (w, h) = (self.width().max(1) as f32, self.height().max(1) as f32);
        let scale = 512.0 / w.max(h);
        let sketch = Sketch { aspect: w / h, strokes: self.imp().strokes.borrow().clone() };
        let pixels = |side: f32| (side * scale).round().max(1.0) as u32;
        Some(Drawing { sketch, width: pixels(w), height: pixels(h) })
    }

    pub fn connect_changed<F: Fn(&Self) + 'static>(&self, f: F) -> glib::SignalHandlerId {
        self.connect_closure("changed", false, glib::closure_local!(move |canvas: &Self| f(canvas)))
    }
}
