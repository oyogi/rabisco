//! minimal raster types shared by every descriptor.

/// packed 8-bit sRGB image, row-major, without padding.
#[derive(Clone, PartialEq, Eq)]
pub struct RgbImage {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

/// packed 8-bit sRGB image with straight (non-premultiplied) alpha.
#[derive(Clone, PartialEq, Eq)]
pub struct RgbaImage {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl std::fmt::Debug for RgbImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RgbImage({}x{})", self.width, self.height)
    }
}

impl std::fmt::Debug for RgbaImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RgbaImage({}x{})", self.width, self.height)
    }
}

impl RgbImage {
    #[must_use]
    pub fn from_raw(width: u32, height: u32, data: Vec<u8>) -> Option<Self> {
        let ok = width > 0 && height > 0 && data.len() == width as usize * height as usize * 3;
        ok.then_some(Self { width, height, data })
    }

    #[must_use]
    pub fn filled(width: u32, height: u32, rgb: [u8; 3]) -> Self {
        let data = rgb.repeat(width as usize * height as usize);
        Self { width, height, data }
    }

    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    #[must_use]
    pub fn as_raw(&self) -> &[u8] {
        &self.data
    }

    #[must_use]
    pub fn into_raw(self) -> Vec<u8> {
        self.data
    }

    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> [u8; 3] {
        let i = (y as usize * self.width as usize + x as usize) * 3;
        [self.data[i], self.data[i + 1], self.data[i + 2]]
    }

    /// luma (itu-r bt.601, as most image libraries) in `0.0..=1.0`, resampled
    /// to `w x h` by area averaging.
    #[must_use]
    pub fn gray(&self, w: u32, h: u32) -> Vec<f32> {
        let luma: Vec<f32> = self
            .data
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| (0.299 * f32::from(p[0]) + 0.587 * f32::from(p[1]) + 0.114 * f32::from(p[2])) / 255.0)
            .collect();
        resample_area::<1, _>(&luma, self.width, self.height, w, h)
    }

    /// resamples to `w x h` by area averaging (a box filter that is exact for
    /// any scale factor). values stay in `0.0..=255.0`, interleaved rgb.
    #[must_use]
    pub fn resample(&self, w: u32, h: u32) -> Vec<f32> {
        resample_area::<3, _>(&self.data, self.width, self.height, w, h)
    }

    /// the same picture at `w x h`, area averaged.
    #[must_use]
    pub fn resized(&self, w: u32, h: u32) -> Self {
        let data = self.resample(w, h).iter().map(|&v| v.round() as u8).collect();
        Self { width: w, height: h, data }
    }
}

impl RgbaImage {
    #[must_use]
    pub fn from_raw(width: u32, height: u32, data: Vec<u8>) -> Option<Self> {
        let ok = width > 0 && height > 0 && data.len() == width as usize * height as usize * 4;
        ok.then_some(Self { width, height, data })
    }

    /// treats near-white pixels of an opaque drawing as unpainted paper.
    #[must_use]
    pub fn from_paper(image: &RgbImage) -> Self {
        let data = image
            .as_raw()
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|p| {
                let ink = 255 - p[0].min(p[1]).min(p[2]);
                // fully transparent above ~94% brightness, ramping up below.
                let alpha = (u16::from(ink).saturating_sub(15) * 255 / 60).min(255) as u8;
                [p[0], p[1], p[2], alpha]
            })
            .collect();
        Self { width: image.width, height: image.height, data }
    }

    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    #[must_use]
    pub fn as_raw(&self) -> &[u8] {
        &self.data
    }

    #[must_use]
    pub fn on_paper(&self) -> RgbImage {
        let data = self
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                let a = u16::from(p[3]);
                let over = |c: u8| ((u16::from(c) * a + 255 * (255 - a) + 127) / 255) as u8;
                [over(p[0]), over(p[1]), over(p[2])]
            })
            .collect();
        RgbImage { width: self.width, height: self.height, data }
    }
}

/// area-averaging resampler for images of `C` interleaved channels.
///
/// each output pixel is the exact mean of the source area it covers, so
/// downscaling never aliases and integer factors are lossless averages. it
/// works row by row: a huge picture needs no memory beyond its own pixels.
#[must_use]
pub fn resample_area<const C: usize, T: Copy + Into<f32>>(src: &[T], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<f32> {
    assert_eq!(src.len(), sw as usize * sh as usize * C, "source size mismatch");
    let (xw, yw) = (weights(sw, dw), weights(sh, dh));
    let (src, sw, dw) = (src.as_chunks::<C>().0, sw as usize, dw as usize);

    let mut dst = vec![[0.0f32; C]; dw * dh as usize];
    // source row `at`, squeezed to the new width: neighbours often share one
    let (mut line, mut at) = (vec![[0.0f32; C]; dw], usize::MAX);
    for (out, taps) in dst.chunks_exact_mut(dw).zip(&yw) {
        for &(sy, wy) in taps {
            if at != sy {
                at = sy;
                let row = &src[sy * sw..(sy + 1) * sw];
                for (o, taps) in line.iter_mut().zip(&xw) {
                    let mut sum = [0.0f32; C];
                    for &(sx, wx) in taps {
                        for (s, v) in sum.iter_mut().zip(row[sx]) {
                            *s += v.into() * wx;
                        }
                    }
                    *o = sum;
                }
            }
            for (o, v) in out.iter_mut().flatten().zip(line.iter().flatten()) {
                *o += v * wy;
            }
        }
    }
    dst.into_flattened()
}

/// for each destination index, the source indices it overlaps and the
/// normalised overlap weights.
fn weights(src: u32, dst: u32) -> Vec<Vec<(usize, f32)>> {
    let scale = f64::from(src) / f64::from(dst);
    (0..dst)
        .map(|d| {
            let (a, b) = (f64::from(d) * scale, f64::from(d + 1) * scale);
            if scale <= 1.0 {
                // upsampling: nearest source pixel.
                let s = f64::midpoint(a, b).floor().min(f64::from(src - 1)) as usize;
                return vec![(s, 1.0)];
            }
            let mut taps = Vec::with_capacity(scale.ceil() as usize + 1);
            let mut s = a.floor();
            while s < b {
                let overlap = (s + 1.0).min(b) - s.max(a);
                if overlap > 1e-9 {
                    taps.push((s as usize, (overlap / scale) as f32));
                }
                s += 1.0;
            }
            taps
        })
        .collect()
}

/// converts 8-bit sRGB to cie l\*a\*b\* (d65).
#[must_use]
pub fn srgb_to_lab(rgb: [f32; 3]) -> [f32; 3] {
    fn linear(c: f32) -> f32 {
        let c = c / 255.0;
        if c <= 0.040_45 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    }
    fn f(t: f32) -> f32 {
        const D: f32 = 6.0 / 29.0;
        if t > D * D * D { t.cbrt() } else { t / (3.0 * D * D) + 4.0 / 29.0 }
    }
    let [r, g, b] = rgb.map(linear);
    let x = (0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b) / 0.950_47;
    let y = 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175 * b;
    let z = (0.019_333_9 * r + 0.119_192 * g + 0.950_304_1 * b) / 1.088_83;
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_resample_preserves_mean() {
        let src: Vec<f32> = (0..64).map(|v| v as f32).collect();
        let out = resample_area::<1, _>(&src, 8, 8, 3, 3);
        let mean_in = src.iter().sum::<f32>() / 64.0;
        let mean_out = out.iter().sum::<f32>() / 9.0;
        assert!((mean_in - mean_out).abs() < 1e-3);
    }

    #[test]
    fn integer_downscale_is_block_average() {
        assert_eq!(resample_area::<1, u8>(&[0, 2, 4, 6], 2, 2, 1, 1), [3.0]);
    }

    #[test]
    fn a_row_between_two_outputs_counts_in_both() {
        // three rows into two: each takes half of the middle one
        let out = resample_area::<1, u8>(&[0, 60, 120], 1, 3, 1, 2);
        assert!((out[0] - 20.0).abs() < 1e-3 && (out[1] - 100.0).abs() < 1e-3, "{out:?}");
        assert_eq!(resample_area::<1, u8>(&[1, 2], 2, 1, 4, 2), [1.0, 1.0, 2.0, 2.0, 1.0, 1.0, 2.0, 2.0], "enlarged");
    }

    #[test]
    fn lab_reference_values() {
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.2);
        assert!(close(srgb_to_lab([255.0; 3]), [100.0, 0.0, 0.0]));
        assert!(close(srgb_to_lab([0.0; 3]), [0.0, 0.0, 0.0]));
        assert!(close(srgb_to_lab([255.0, 0.0, 0.0]), [53.24, 80.09, 67.20]));
        assert!(close(srgb_to_lab([0.0, 0.0, 255.0]), [32.30, 79.19, -107.86]));
    }

    #[test]
    fn paper_round_trip_keeps_ink() {
        let img = RgbImage::from_raw(2, 1, vec![255, 255, 255, 10, 20, 30]).unwrap();
        let rgba = RgbaImage::from_paper(&img);
        assert_eq!(rgba.as_raw()[3], 0, "white paper is transparent");
        assert_eq!(rgba.as_raw()[7], 255, "dark ink is opaque");
        assert_eq!(rgba.on_paper().pixel(1, 0), [10, 20, 30]);
    }
}
