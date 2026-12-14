//! Vector sketches and their rasterisation.

use serde::{Deserialize, Serialize};
use tiny_skia::{LineCap, LineJoin, Paint, PathBuilder, Pixmap, Stroke as SkStroke, Transform};

use crate::image::RgbaImage;

/// A drawing on a canvas of any aspect ratio.
///
/// Coordinates are normalised to `0.0..=1.0` on both axes, so the same sketch
/// can be rendered at any resolution.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sketch {
    /// Canvas width divided by height.
    pub aspect: f32,
    pub strokes: Vec<Stroke>,
}

/// One continuous pen or brush movement.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stroke {
    /// sRGB colour.
    pub color: [u8; 3],
    /// Line width as a fraction of the canvas width.
    pub width: f32,
    /// Polyline vertices as `[x, y]` pairs.
    pub points: Vec<[f32; 2]>,
}

impl Sketch {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.strokes.iter().all(|s| s.points.is_empty())
    }

    /// Renders onto a transparent `width x height` canvas.
    ///
    /// Lines never get thinner than `min_width` pixels, so a hairline drawn on
    /// a big canvas survives being rendered small.
    #[must_use]
    pub fn render(&self, width: u32, height: u32, min_width: f32) -> RgbaImage {
        let mut pixmap = Pixmap::new(width, height).expect("non-zero canvas");
        let (w, h) = (width as f32, height as f32);
        for stroke in &self.strokes {
            let Some(path) = smooth_path(&stroke.points, w, h) else { continue };
            let [r, g, b] = stroke.color;
            let mut paint = Paint::default();
            paint.set_color_rgba8(r, g, b, 255);
            paint.anti_alias = true;
            let line = SkStroke {
                width: (stroke.width * w).max(min_width),
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..SkStroke::default()
            };
            pixmap.stroke_path(&path, &paint, &line, Transform::identity(), None);
        }
        // tiny-skia stores premultiplied RGBA; un-premultiply for the caller.
        let data = pixmap
            .pixels()
            .iter()
            .flat_map(|p| {
                let c = p.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            })
            .collect();
        RgbaImage::from_raw(width, height, data).expect("pixmap size")
    }
}

/// Quadratic smoothing through segment midpoints (Chaikin-like), which turns
/// jittery pointer samples into the strokes the user meant to draw.
fn smooth_path(points: &[[f32; 2]], w: f32, h: f32) -> Option<tiny_skia::Path> {
    let p = |i: usize| (points[i][0] * w, points[i][1] * h);
    let mut pb = PathBuilder::new();
    match points.len() {
        0 => return None,
        1 => {
            // A dot: a zero-length segment rendered with round caps.
            let (x, y) = p(0);
            pb.move_to(x, y);
            pb.line_to(x + 0.01, y);
        }
        n => {
            let (x0, y0) = p(0);
            pb.move_to(x0, y0);
            for i in 1..n - 1 {
                let (cx, cy) = p(i);
                let (nx, ny) = p(i + 1);
                pb.quad_to(cx, cy, f32::midpoint(cx, nx), f32::midpoint(cy, ny));
            }
            let (xn, yn) = p(n - 1);
            pb.line_to(xn, yn);
        }
    }
    pb.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(color: [u8; 3]) -> Stroke {
        Stroke { color, width: 0.05, points: vec![[0.1, 0.5], [0.5, 0.5], [0.9, 0.5]] }
    }

    #[test]
    fn renders_strokes_where_drawn() {
        let sketch = Sketch { aspect: 1.0, strokes: vec![line([200, 0, 0])] };
        let img = sketch.render(64, 64, 1.0);
        let px = |x: usize, y: usize| &img.as_raw()[(y * 64 + x) * 4..(y * 64 + x) * 4 + 4];
        assert_eq!(px(32, 32), &[200, 0, 0, 255]);
        assert_eq!(px(32, 5)[3], 0, "untouched paper stays transparent");
    }

    #[test]
    fn single_point_is_a_dot() {
        let sketch =
            Sketch { aspect: 1.0, strokes: vec![Stroke { color: [0; 3], width: 0.1, points: vec![[0.5, 0.5]] }] };
        assert!(sketch.render(32, 32, 1.0).as_raw()[(16 * 32 + 16) * 4 + 3] > 0);
    }

    #[test]
    fn json_round_trip() {
        let sketch = Sketch { aspect: 1.5, strokes: vec![line([1, 2, 3])] };
        let json = serde_json::to_string(&sketch).unwrap();
        assert_eq!(serde_json::from_str::<Sketch>(&json).unwrap(), sketch);
    }
}
