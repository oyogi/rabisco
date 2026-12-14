//! Colour layout: where in the picture each colour is.
//!
//! Pictures are summarised as a small grid of CIE L\*a\*b\* cells. A sketch
//! only constrains the cells the user actually painted; untouched paper means
//! "I don't remember", never "white". Line art (dark, unsaturated ink) carries
//! shape, not colour, so it is ignored here.

use crate::image::{RgbImage, RgbaImage, resample_area, srgb_to_lab};

/// Cells per side.
pub const GRID: usize = 12;
/// Bytes per picture: one quantised L\*a\*b\* triple per cell.
pub const BYTES: usize = GRID * GRID * 3;

/// Perceptual tolerance (ΔE\*ab) of a remembered colour.
const SIGMA: f32 = 22.0;
/// Extra distance charged for matching a neighbouring cell.
const SHIFT_PENALTY: f32 = 6.0;

/// Quantised colour grid of one picture.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ColorGrid(pub [u8; BYTES]);

impl std::fmt::Debug for ColorGrid {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ColorGrid(..)")
    }
}

impl ColorGrid {
    #[must_use]
    pub fn of(image: &RgbImage) -> Self {
        let cells = image.resample(GRID as u32, GRID as u32);
        let mut out = [0u8; BYTES];
        for (o, c) in out.as_chunks_mut::<3>().0.iter_mut().zip(cells.as_chunks::<3>().0.iter()) {
            o.copy_from_slice(&quantize(srgb_to_lab([c[0], c[1], c[2]])));
        }
        Self(out)
    }
}

/// The painted cells of a sketch.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorQuery {
    cells: Vec<Cell>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Cell {
    x: i32,
    y: i32,
    lab: [f32; 3],
    weight: f32,
}

impl ColorQuery {
    /// Extracts colour constraints from a drawing; `None` if nothing was painted.
    #[must_use]
    pub fn of_sketch(sketch: &RgbaImage) -> Option<Self> {
        // Premultiply by "paint-ness": opaque, saturated or light strokes.
        let (w, h) = (sketch.width(), sketch.height());
        let mut planes = Vec::with_capacity(w as usize * h as usize * 4);
        for p in sketch.as_raw().as_chunks::<4>().0 {
            let a = f32::from(p[3]) / 255.0;
            let rgb = [f32::from(p[0]), f32::from(p[1]), f32::from(p[2])];
            let paint = if a > 0.0 && is_line_art(rgb) { 0.0 } else { a };
            planes.extend_from_slice(&[rgb[0] * paint, rgb[1] * paint, rgb[2] * paint, paint]);
        }
        let grid = resample_area(&planes, w, h, 4, GRID as u32, GRID as u32);
        let cells: Vec<Cell> = grid
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, c)| c[3] >= 0.15)
            .map(|(i, c)| Cell {
                x: (i % GRID) as i32,
                y: (i / GRID) as i32,
                lab: srgb_to_lab([c[0] / c[3], c[1] / c[3], c[2] / c[3]]),
                weight: c[3],
            })
            .collect();
        (!cells.is_empty()).then_some(Self { cells })
    }

    /// Every cell of a photograph (for "more like this" queries).
    #[must_use]
    pub fn of_photo(image: &RgbImage) -> Self {
        let cells = image.resample(GRID as u32, GRID as u32);
        let cells = cells
            .as_chunks::<3>()
            .0
            .iter()
            .enumerate()
            .map(|(i, c)| Cell {
                x: (i % GRID) as i32,
                y: (i / GRID) as i32,
                lab: srgb_to_lab([c[0], c[1], c[2]]),
                weight: 1.0,
            })
            .collect();
        Self { cells }
    }

    /// The fraction of the canvas that is painted, a confidence for the cue.
    #[must_use]
    pub fn coverage(&self) -> f32 {
        self.cells.iter().map(|c| c.weight).sum::<f32>() / (GRID * GRID) as f32
    }

    /// Similarity in `0.0..=1.0` between the painted cells and a picture.
    #[must_use]
    pub fn score(&self, grid: &[u8]) -> f32 {
        debug_assert_eq!(grid.len(), BYTES);
        let mut total = 0.0;
        let mut weights = 0.0;
        for cell in &self.cells {
            let mut best = f32::MAX;
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let (x, y) = (cell.x + dx, cell.y + dy);
                    if !(0..GRID as i32).contains(&x) || !(0..GRID as i32).contains(&y) {
                        continue;
                    }
                    let i = (y as usize * GRID + x as usize) * 3;
                    let lab = dequantize([grid[i], grid[i + 1], grid[i + 2]]);
                    let d = distance(cell.lab, lab) + if dx == 0 && dy == 0 { 0.0 } else { SHIFT_PENALTY };
                    best = best.min(d);
                }
            }
            total += cell.weight * (-(best / SIGMA).powi(2)).exp();
            weights += cell.weight;
        }
        total / weights
    }
}

/// Dark, unsaturated strokes are outlines, not paint.
fn is_line_art(rgb: [f32; 3]) -> bool {
    let [l, a, b] = srgb_to_lab(rgb);
    l < 35.0 && a.hypot(b) < 12.0
}

fn distance(p: [f32; 3], q: [f32; 3]) -> f32 {
    ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()
}

fn quantize([l, a, b]: [f32; 3]) -> [u8; 3] {
    let q = |v: f32| (v + 128.0).round().clamp(0.0, 255.0) as u8;
    [(l * 2.55).round().clamp(0.0, 255.0) as u8, q(a), q(b)]
}

fn dequantize([l, a, b]: [u8; 3]) -> [f32; 3] {
    [f32::from(l) / 2.55, f32::from(a) - 128.0, f32::from(b) - 128.0]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sketch::{Sketch, Stroke};

    fn sky_over_grass() -> RgbImage {
        let mut data = Vec::new();
        for y in 0..48 {
            for _ in 0..48 {
                data.extend_from_slice(if y < 24 { &[90, 160, 230] } else { &[60, 150, 50] });
            }
        }
        RgbImage::from_raw(48, 48, data).unwrap()
    }

    fn paint(color: [u8; 3], y: f32) -> Stroke {
        Stroke { color, width: 0.3, points: vec![[0.1, y], [0.9, y]] }
    }

    #[test]
    fn matching_layout_beats_swapped_layout() {
        let picture = ColorGrid::of(&sky_over_grass());
        let right = Sketch { aspect: 1.0, strokes: vec![paint([80, 150, 240], 0.2), paint([50, 160, 60], 0.8)] };
        let wrong = Sketch { aspect: 1.0, strokes: vec![paint([50, 160, 60], 0.2), paint([80, 150, 240], 0.8)] };
        let score = |s: &Sketch| ColorQuery::of_sketch(&s.render(96, 96, 1.0)).unwrap().score(&picture.0);
        assert!(score(&right) > 0.8);
        assert!(score(&wrong) < 0.2);
    }

    #[test]
    fn line_art_is_not_colour() {
        let ink = Sketch {
            aspect: 1.0,
            strokes: vec![Stroke { color: [20, 20, 20], width: 0.02, points: vec![[0.1, 0.1], [0.9, 0.9]] }],
        };
        assert!(ColorQuery::of_sketch(&ink.render(96, 96, 1.0)).is_none());
    }

    #[test]
    fn quantization_is_close() {
        for lab in [[50.0, 10.0, -20.0], [99.0, -100.0, 120.0], [0.0, 0.0, 0.0]] {
            assert!(distance(lab, dequantize(quantize(lab))) < 0.5);
        }
    }
}
