//! reproducible screenshots, built with `--features screenshots`.
//!
//! `RABISCO_DEMO_SKETCH` (a sketch json) is drawn on the paper or
//! `RABISCO_DEMO_EXAMPLE` (a picture) starts a "more like this" search,
//! `RABISCO_DEMO_TEXT` is typed as the description, `RABISCO_DEMO_WELCOME`
//! opens the tour on top, `RABISCO_DEMO_SCHEME`
//! (`light` or `dark`) picks the style, and once results have loaded the
//! window is written to `RABISCO_SCREENSHOT` at twice its size.

use std::path::{Path, PathBuf};
use std::time::Duration;

use adw::prelude::*;
use gtk::{glib, graphene, gsk};

use crate::window::Window;

pub fn start(window: &Window) {
    let sketch = std::env::var_os("RABISCO_DEMO_SKETCH");
    let example = std::env::var_os("RABISCO_DEMO_EXAMPLE").map(PathBuf::from);
    if sketch.is_none() && example.is_none() {
        return;
    }
    let scheme = match std::env::var("RABISCO_DEMO_SCHEME").as_deref() {
        Ok("dark") => adw::ColorScheme::ForceDark,
        Ok("light") => adw::ColorScheme::ForceLight,
        _ => adw::ColorScheme::Default,
    };
    adw::StyleManager::default().set_color_scheme(scheme);
    window.set_default_size(1000, 700);
    if let Some(sketch) = sketch {
        let sketch =
            serde_json::from_slice(&std::fs::read(sketch).expect("readable demo sketch")).expect("valid sketch");
        window.load_sketch(sketch);
    }
    if let Some(example) = example {
        window.set_example(example);
    }
    if let Ok(text) = std::env::var("RABISCO_DEMO_TEXT") {
        window.set_description(&text);
    }
    if std::env::var_os("RABISCO_DEMO_WELCOME").is_some() {
        crate::welcome::Welcome::default().present(Some(window));
    }
    let Some(out) = std::env::var_os("RABISCO_SCREENSHOT").map(PathBuf::from) else { return };
    glib::timeout_add_local_once(
        Duration::from_secs(10),
        glib::clone!(
            #[weak]
            window,
            move || {
                capture(&window, &out);
                if let Some(app) = window.application() {
                    app.quit();
                }
            }
        ),
    );
}

fn capture(window: &Window, out: &Path) {
    let (w, h) = (window.width() as f32, window.height() as f32);
    let paintable = gtk::WidgetPaintable::new(Some(window));
    let snapshot = gtk::Snapshot::new();
    snapshot.scale(2.0, 2.0);
    paintable.snapshot(&snapshot, f64::from(w), f64::from(h));
    let node: gsk::RenderNode = snapshot.to_node().expect("window has content");
    let renderer = window.renderer().expect("realized window");
    let texture = renderer.render_texture(&node, Some(&graphene::Rect::new(0.0, 0.0, 2.0 * w, 2.0 * h)));
    texture.save_to_png(out).expect("writable screenshot path");
}
