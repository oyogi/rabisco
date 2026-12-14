//! Shape layout: oriented edges on a coarse grid, compared with bit operations.
//!
//! Inspired by the edgel index of MindFinder (Cao et al., CVPR 2011). Each
//! picture keeps one bit per (orientation, cell) holding a strong edge, dilated
//! by one cell to tolerate imprecise memories. A sketch matches a picture when
//! its strokes fall on edges of the same orientation; the score subtracts the
//! matches expected by chance, so busy textures do not win by default.

use crate::image::{RgbImage, RgbaImage};

/// Cells per side.
pub const GRID: usize = 32;
/// Orientation bins over 180°.
pub const BINS: usize = 6;
/// `u64` words per picture.
pub const WORDS: usize = BINS * GRID * GRID / 64;

/// Edges are found at twice the grid resolution, then OR-pooled.
const RES: usize = GRID * 2;
/// Fraction of the strongest edge pixels kept in a photo.
const KEEP: f32 = 0.12;

/// Oriented edge bitmap of one picture or sketch.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ShapeMap(pub [u64; WORDS]);

impl std::fmt::Debug for ShapeMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ShapeMap({} bits)", self.0.iter().map(|w| w.count_ones()).sum::<u32>())
    }
}

impl ShapeMap {
    /// Edge map of a photograph, dilated for tolerance.
    #[must_use]
    pub fn of_photo(image: &RgbImage) -> Self {
        let gray = blur(&image.gray(RES as u32, RES as u32));
        let (mag, bin) = gradients(&gray);
        let peaks = suppress_non_maxima(&mag, &bin);
        // Adaptive threshold: the strongest KEEP fraction of all gradients,
        // so dim and contrasty photos yield comparable amounts of edges.
        let mut sorted = mag.clone();
        let k = ((1.0 - KEEP) * sorted.len() as f32) as usize;
        let threshold = *sorted.select_nth_unstable_by(k, f32::total_cmp).1;
        let mut cells = pool(&peaks, &bin, |m| m >= threshold.max(0.02));
        dilate(&mut cells);
        Self::pack(&cells)
    }

    /// Edge map of a drawing: every stroke boundary counts. `None` if blank.
    #[must_use]
    pub fn of_sketch(sketch: &RgbaImage) -> Option<Self> {
        let alpha: Vec<f32> = sketch.as_raw().as_chunks::<4>().0.iter().map(|p| f32::from(p[3]) / 255.0).collect();
        let ink = crate::image::resample_area(&alpha, sketch.width(), sketch.height(), 1, RES as u32, RES as u32);
        let (mag, bin) = gradients(&ink);
        let cells = pool(&mag, &bin, |m| m > 0.25);
        cells.iter().any(|&c| c).then(|| Self::pack(&cells))
    }

    fn pack(cells: &[bool]) -> Self {
        let mut words = [0u64; WORDS];
        for (i, _) in cells.iter().enumerate().filter(|(_, c)| **c) {
            words[i / 64] |= 1 << (i % 64);
        }
        Self(words)
    }

    /// Number of set bits per orientation.
    #[must_use]
    pub fn counts(&self) -> [u32; BINS] {
        let per_bin = WORDS / BINS;
        std::array::from_fn(|b| self.0[b * per_bin..(b + 1) * per_bin].iter().map(|w| w.count_ones()).sum())
    }
}

/// A sketch's edges, ready to be compared against many pictures.
#[derive(Clone, Debug)]
pub struct ShapeQuery {
    map: ShapeMap,
    counts: [u32; BINS],
}

impl ShapeQuery {
    #[must_use]
    pub fn new(map: ShapeMap) -> Self {
        Self { counts: map.counts(), map }
    }

    /// Bits set, a confidence for the cue.
    #[must_use]
    pub fn ink(&self) -> u32 {
        self.counts.iter().sum()
    }

    /// Matches above chance, in standard deviations (a binomial z-score).
    #[must_use]
    pub fn score(&self, picture: &[u64]) -> f32 {
        debug_assert_eq!(picture.len(), WORDS);
        let per_bin = WORDS / BINS;
        let cells = (GRID * GRID) as f32;
        let mut matched = 0u32;
        let mut expected = 0.0f32;
        for b in 0..BINS {
            let (q, p) = (&self.map.0[b * per_bin..(b + 1) * per_bin], &picture[b * per_bin..(b + 1) * per_bin]);
            matched += crate::kernels::and_popcount(q, p);
            expected += self.counts[b] as f32 * crate::kernels::popcount(p) as f32 / cells;
        }
        (matched as f32 - expected) / (expected + 1.0).sqrt()
    }
}

fn blur(src: &[f32]) -> Vec<f32> {
    const K: [f32; 5] = [1.0 / 16.0, 4.0 / 16.0, 6.0 / 16.0, 4.0 / 16.0, 1.0 / 16.0];
    let at = |i: isize| i.clamp(0, RES as isize - 1) as usize;
    let mut tmp = vec![0.0; RES * RES];
    for y in 0..RES {
        for x in 0..RES {
            tmp[y * RES + x] = (0..5).map(|k| K[k] * src[y * RES + at(x as isize + k as isize - 2)]).sum();
        }
    }
    let mut out = vec![0.0; RES * RES];
    for y in 0..RES {
        for x in 0..RES {
            out[y * RES + x] = (0..5).map(|k| K[k] * tmp[at(y as isize + k as isize - 2) * RES + x]).sum();
        }
    }
    out
}

/// Sobel magnitude and orientation bin (gradient direction modulo 180°).
fn gradients(src: &[f32]) -> (Vec<f32>, Vec<u8>) {
    let at =
        |x: isize, y: isize| src[y.clamp(0, RES as isize - 1) as usize * RES + x.clamp(0, RES as isize - 1) as usize];
    let mut mag = vec![0.0; RES * RES];
    let mut bin = vec![0u8; RES * RES];
    for y in 0..RES as isize {
        for x in 0..RES as isize {
            let gx = 2.0 * (at(x + 1, y) - at(x - 1, y)) + at(x + 1, y - 1) - at(x - 1, y - 1) + at(x + 1, y + 1)
                - at(x - 1, y + 1);
            let gy = 2.0 * (at(x, y + 1) - at(x, y - 1)) + at(x - 1, y + 1) - at(x - 1, y - 1) + at(x + 1, y + 1)
                - at(x + 1, y - 1);
            let i = y as usize * RES + x as usize;
            mag[i] = gx.hypot(gy);
            let theta = gy.atan2(gx).rem_euclid(std::f32::consts::PI);
            bin[i] = ((theta / (std::f32::consts::PI / BINS as f32)) as usize % BINS) as u8;
        }
    }
    (mag, bin)
}

/// Keeps only pixels that are local maxima across the edge (thin edges).
fn suppress_non_maxima(mag: &[f32], bin: &[u8]) -> Vec<f32> {
    let at = |x: isize, y: isize| {
        if (0..RES as isize).contains(&x) && (0..RES as isize).contains(&y) {
            mag[y as usize * RES + x as usize]
        } else {
            0.0
        }
    };
    let mut out = vec![0.0; RES * RES];
    for y in 0..RES as isize {
        for x in 0..RES as isize {
            let i = y as usize * RES + x as usize;
            // Gradient direction quantised to 0°, 45°, 90°, 135°.
            let angle = (f32::from(bin[i]) + 0.5) * 180.0 / BINS as f32;
            let (dx, dy) = match ((angle + 22.5) / 45.0) as usize % 4 {
                0 => (1, 0),
                1 => (1, 1),
                2 => (0, 1),
                _ => (-1, 1),
            };
            let m = mag[i];
            if m >= at(x + dx, y + dy) && m >= at(x - dx, y - dy) {
                out[i] = m;
            }
        }
    }
    out
}

/// OR-pools 2x2 pixels into grid cells, one plane per orientation.
fn pool(mag: &[f32], bin: &[u8], keep: impl Fn(f32) -> bool) -> Vec<bool> {
    let mut cells = vec![false; BINS * GRID * GRID];
    for y in 0..RES {
        for x in 0..RES {
            let i = y * RES + x;
            if keep(mag[i]) {
                cells[usize::from(bin[i]) * GRID * GRID + (y / 2) * GRID + x / 2] = true;
            }
        }
    }
    cells
}

/// 3x3 spatial dilation within each orientation plane.
fn dilate(cells: &mut [bool]) {
    let src = cells.to_vec();
    for b in 0..BINS {
        let plane = &src[b * GRID * GRID..(b + 1) * GRID * GRID];
        for y in 0..GRID {
            for x in 0..GRID {
                let hit = (y.saturating_sub(1)..=(y + 1).min(GRID - 1))
                    .any(|yy| (x.saturating_sub(1)..=(x + 1).min(GRID - 1)).any(|xx| plane[yy * GRID + xx]));
                cells[b * GRID * GRID + y * GRID + x] = hit;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sketch::{Sketch, Stroke};

    /// A dark disc on a light background.
    fn disc(cx: f32, cy: f32) -> RgbImage {
        let n = 128;
        let mut data = Vec::new();
        for y in 0..n {
            for x in 0..n {
                let d = ((x as f32 / n as f32 - cx).powi(2) + (y as f32 / n as f32 - cy).powi(2)).sqrt();
                data.extend_from_slice(if d < 0.2 { &[30, 30, 30] } else { &[230, 230, 230] });
            }
        }
        RgbImage::from_raw(n, n, data).unwrap()
    }

    fn circle(cx: f32, cy: f32) -> RgbaImage {
        let points = (0..=40)
            .map(|i| {
                let t = i as f32 / 40.0 * std::f32::consts::TAU;
                [cx + 0.2 * t.cos(), cy + 0.2 * t.sin()]
            })
            .collect();
        Sketch { aspect: 1.0, strokes: vec![Stroke { color: [0; 3], width: 0.01, points }] }.render(256, 256, 2.0)
    }

    #[test]
    fn sketch_matches_where_it_was_drawn() {
        let query = ShapeQuery::new(ShapeMap::of_sketch(&circle(0.3, 0.3)).unwrap());
        let here = ShapeMap::of_photo(&disc(0.3, 0.3));
        let there = ShapeMap::of_photo(&disc(0.7, 0.7));
        assert!(query.score(&here.0) > 3.0 * query.score(&there.0).max(1.0));
    }

    #[test]
    fn blank_sketch_has_no_shape() {
        let blank = RgbaImage::from_raw(64, 64, vec![0; 64 * 64 * 4]).unwrap();
        assert!(ShapeMap::of_sketch(&blank).is_none());
    }

    #[test]
    fn flat_photo_has_no_edges() {
        let flat = RgbImage::filled(64, 64, [120, 120, 120]);
        assert_eq!(ShapeMap::of_photo(&flat).counts().iter().sum::<u32>(), 0);
    }
}
