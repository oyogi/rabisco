//! Pixel preprocessing that matches the reference (PIL/torchvision) pipeline.

use fast_image_resize::images::{Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};
use rabisco_core::RgbImage;
use serde::Deserialize;

use crate::ImageSpec;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Interpolation {
    Bicubic,
    Bilinear,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ResizeMode {
    /// Scale the shortest side to `size`, then centre-crop.
    Shortest,
    /// Scale both sides to `size`, ignoring the aspect ratio.
    Squash,
}

/// Appends the CHW, normalised tensor of `image` to `out`.
pub fn tensor(image: &RgbImage, spec: &ImageSpec, out: &mut Vec<f32>) {
    let s = spec.size;
    let (w, h) = (image.width(), image.height());
    let src = ImageRef::new(w, h, image.as_raw(), PixelType::U8x3).expect("valid image");
    let mut dst = Image::new(s, s, PixelType::U8x3);
    let filter = match spec.interpolation {
        Interpolation::Bicubic => FilterType::CatmullRom,
        Interpolation::Bilinear => FilterType::Bilinear,
    };
    let mut options = ResizeOptions::new().resize_alg(ResizeAlg::Convolution(filter));
    if spec.resize == ResizeMode::Shortest {
        let side = f64::from(w.min(h));
        options = options.crop((f64::from(w) - side) / 2.0, (f64::from(h) - side) / 2.0, side, side);
    }
    Resizer::new().resize(&src, &mut dst, &options).expect("resize");
    let pixels = dst.buffer();
    let plane = (s * s) as usize;
    let base = out.len();
    out.resize(base + 3 * plane, 0.0);
    for (i, px) in pixels.as_chunks::<3>().0.iter().enumerate() {
        for c in 0..3 {
            out[base + c * plane + i] = (f32::from(px[c]) / 255.0 - spec.mean[c]) / spec.std[c];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(resize: ResizeMode) -> ImageSpec {
        ImageSpec {
            file: String::new(),
            size: 4,
            mean: [0.5; 3],
            std: [0.5; 3],
            interpolation: Interpolation::Bicubic,
            resize,
        }
    }

    #[test]
    fn normalises_to_chw() {
        let img = RgbImage::filled(8, 8, [255, 0, 128]);
        let mut out = Vec::new();
        tensor(&img, &spec(ResizeMode::Squash), &mut out);
        assert_eq!(out.len(), 3 * 16);
        assert!(out[..16].iter().all(|&v| (v - 1.0).abs() < 1e-6));
        assert!(out[16..32].iter().all(|&v| (v + 1.0).abs() < 1e-6));
    }

    #[test]
    fn shortest_side_crops_the_centre() {
        // Left third red, middle third green, right third blue.
        let mut data = Vec::new();
        for _ in 0..4 {
            for x in 0..12 {
                data.extend_from_slice(match x / 4 {
                    0 => &[255, 0, 0],
                    1 => &[0, 255, 0],
                    _ => &[0, 0, 255],
                });
            }
        }
        let img = RgbImage::from_raw(12, 4, data).unwrap();
        let mut out = Vec::new();
        tensor(&img, &spec(ResizeMode::Shortest), &mut out);
        let green = &out[16..32];
        assert!(green.iter().all(|&v| v > 0.9), "only the green centre survives the crop");
    }
}
