//! loads pictures at the small size the descriptors need, as fast as possible.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::{Condvar, Mutex};

use rabisco_core::RgbImage;

/// shortest side we aim for: the encoder looks at 256 px.
pub const TARGET: u32 = 256;
/// refuse absurd dimensions (decompression bombs).
pub const MAX_PIXELS: u64 = 200_000_000;
/// formats without scaled decoding hold ~4 bytes per pixel until shrunk, so
/// full-size decodes share a budget, whatever the thread count: small ones run
/// side by side, large ones take turns (~100 mb in flight at most).
const BUDGET_PIXELS: u64 = 24_000_000;

static IN_FLIGHT: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());

/// a share of the decoding budget, returned on drop.
pub(crate) struct Share(u64);

impl Share {
    pub(crate) fn take(pixels: u64) -> Self {
        let (used, freed) = &IN_FLIGHT;
        let mut n = used.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // a picture larger than the whole budget waits until it runs alone.
        while *n > 0 && *n + pixels > BUDGET_PIXELS {
            n = freed.wait(n).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        *n += pixels;
        Self(pixels)
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        let (used, freed) = &IN_FLIGHT;
        *used.lock().unwrap_or_else(std::sync::PoisonError::into_inner) -= self.0;
        freed.notify_all();
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DecodeError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("jpeg: {0}")]
    Jpeg(#[from] jpeg_decoder::Error),
    #[error(transparent)]
    Image(#[from] image::ImageError),
    #[error("picture is too large")]
    TooLarge,
    #[error("unsupported pixel format")]
    Unsupported,
}

#[derive(Debug)]
pub struct Decoded {
    pub image: RgbImage,
    pub width: u32,
    pub height: u32,
}

/// decodes `path`, shrinking jpegs inside the idct (up to 8x less work).
pub fn load(path: &Path) -> Result<Decoded, DecodeError> {
    let reader = open(path)?;
    if reader.format() == Some(image::ImageFormat::Jpeg) { load_jpeg(reader.into_inner()) } else { load_other(reader) }
}

/// Trust the header even if a picture was renamed or came from a portal.
/// TGA has no reliable magic number, so keep the extension as a fallback.
fn open(path: &Path) -> Result<image::ImageReader<BufReader<File>>, std::io::Error> {
    let mut reader = BufReader::new(File::open(path)?);
    let format = image::guess_format(reader.fill_buf()?).or_else(|_| image::ImageFormat::from_path(path));
    let mut reader = image::ImageReader::new(reader);
    if let Ok(format) = format {
        reader.set_format(format);
    }
    Ok(reader)
}

/// original pixel dimensions, read from the header only.
#[must_use]
pub fn dimensions(path: &Path) -> Option<(u32, u32)> {
    let reader = open(path).ok()?;
    if reader.format() == Some(image::ImageFormat::Jpeg) {
        let mut dec = jpeg_decoder::Decoder::new(reader.into_inner());
        dec.read_info().ok()?;
        let info = dec.info()?;
        return Some((info.width.into(), info.height.into()));
    }
    reader.into_dimensions().ok()
}

fn load_jpeg(reader: BufReader<File>) -> Result<Decoded, DecodeError> {
    let mut dec = jpeg_decoder::Decoder::new(reader);
    dec.read_info()?;
    let info = dec.info().ok_or(DecodeError::Unsupported)?;
    let (w, h) = (u32::from(info.width), u32::from(info.height));
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return Err(DecodeError::TooLarge);
    }
    let s = (TARGET as f32 / w.min(h) as f32).min(1.0);
    let (sw, sh) = dec.scale((w as f32 * s).ceil() as u16, (h as f32 * s).ceil() as u16)?;
    let _share = Share::take(u64::from(sw) * u64::from(sh));
    let px = dec.decode()?;
    let info = dec.info().ok_or(DecodeError::Unsupported)?;
    let rgb: Vec<u8> = match info.pixel_format {
        jpeg_decoder::PixelFormat::RGB24 => px,
        jpeg_decoder::PixelFormat::L8 => px.iter().flat_map(|&g| [g, g, g]).collect(),
        jpeg_decoder::PixelFormat::L16 => px.as_chunks::<2>().0.iter().flat_map(|g| [g[0], g[0], g[0]]).collect(),
        // adobe cmyk jpegs store inverted channels.
        jpeg_decoder::PixelFormat::CMYK32 => px
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| {
                let k = u16::from(p[3]);
                [p[0], p[1], p[2]].map(|c| (u16::from(c) * k / 255) as u8)
            })
            .collect(),
    };
    let image = RgbImage::from_raw(u32::from(sw), u32::from(sh), rgb).ok_or(DecodeError::Unsupported)?;
    let orientation = dec.exif_data().map_or(1, exif_orientation);
    let (width, height) = if orientation >= 5 { (h, w) } else { (w, h) };
    let image = shrink(image);
    let image = if orientation == 1 { image } else { orient(&image, orientation) };
    Ok(Decoded { image, width, height })
}

fn load_other(reader: image::ImageReader<BufReader<File>>) -> Result<Decoded, DecodeError> {
    use image::ImageDecoder;
    let mut decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    let pixels = u64::from(w) * u64::from(h);
    if pixels > MAX_PIXELS {
        return Err(DecodeError::TooLarge);
    }
    let _share = Share::take(pixels);
    let orientation = decoder.orientation()?;
    let mut img = image::DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    let (width, height) = (img.width(), img.height());
    let rgb = if img.color().has_alpha() {
        let rgba = img.into_rgba8();
        let over = |c: u8, a: u8| ((u16::from(c) * u16::from(a) + 255 * (255 - u16::from(a))) / 255) as u8;
        rgba.pixels().flat_map(|p| [over(p[0], p[3]), over(p[1], p[3]), over(p[2], p[3])]).collect()
    } else {
        img.into_rgb8().into_raw()
    };
    let image = RgbImage::from_raw(width, height, rgb).ok_or(DecodeError::Unsupported)?;
    Ok(Decoded { image: shrink(image), width, height })
}

/// area-downscales so the shortest side is about [`TARGET`].
#[must_use]
pub fn shrink(image: RgbImage) -> RgbImage {
    let (w, h) = (image.width(), image.height());
    let short = w.min(h);
    if short <= TARGET + TARGET / 4 {
        return image;
    }
    let (nw, nh) = ((w * TARGET).div_ceil(short), (h * TARGET).div_ceil(short));
    let data = image.resample(nw, nh).iter().map(|&v| v.round() as u8).collect();
    RgbImage::from_raw(nw, nh, data).expect("resample size")
}

/// the exif orientation tag (1 to 8) from a raw tiff/exif block.
fn exif_orientation(exif: &[u8]) -> u8 {
    let le = match exif.get(..2) {
        Some(b"II") => true,
        Some(b"MM") => false,
        _ => return 1,
    };
    let u16_at = |i: usize| {
        exif.get(i..i + 2).map(|b| if le { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) })
    };
    let u32_at = |i: usize| {
        exif.get(i..i + 4).map(|b| {
            let b = [b[0], b[1], b[2], b[3]];
            if le { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) }
        })
    };
    let find = || -> Option<u8> {
        let ifd = u32_at(4)? as usize;
        for k in 0..usize::from(u16_at(ifd)?) {
            let entry = ifd + 2 + k * 12;
            if u16_at(entry)? == 0x0112 {
                return u8::try_from(u16_at(entry + 8)?).ok().filter(|o| (1..=8).contains(o));
            }
        }
        None
    };
    find().unwrap_or(1)
}

#[must_use]
pub fn orient(image: &RgbImage, orientation: u8) -> RgbImage {
    if !(2..=8).contains(&orientation) {
        return image.clone();
    }
    let (w, h) = (image.width(), image.height());
    let (nw, nh) = if orientation >= 5 { (h, w) } else { (w, h) };
    let mut data = Vec::with_capacity(image.as_raw().len());
    for y in 0..nh {
        for x in 0..nw {
            // source pixel for destination (x, y), per the exif definition.
            let (sx, sy) = match orientation {
                2 => (w - 1 - x, y),
                3 => (w - 1 - x, h - 1 - y),
                4 => (x, h - 1 - y),
                5 => (y, x),
                6 => (y, h - 1 - x),
                7 => (w - 1 - y, h - 1 - x),
                _ => (w - 1 - y, x),
            };
            data.extend_from_slice(&image.pixel(sx, sy));
        }
    }
    RgbImage::from_raw(nw, nh, data).expect("same pixel count")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2x1 image: red, blue.
    fn strip() -> RgbImage {
        RgbImage::from_raw(2, 1, vec![255, 0, 0, 0, 0, 255]).unwrap()
    }

    #[test]
    fn orientation_6_rotates_clockwise() {
        let r = orient(&strip(), 6);
        assert_eq!((r.width(), r.height()), (1, 2));
        assert_eq!(r.pixel(0, 0), [255, 0, 0], "left becomes top");
    }

    #[test]
    fn orientation_8_rotates_counter_clockwise() {
        let r = orient(&strip(), 8);
        assert_eq!(r.pixel(0, 0), [0, 0, 255], "right becomes top");
    }

    #[test]
    fn mirror_and_identity() {
        assert_eq!(orient(&strip(), 2).pixel(0, 0), [0, 0, 255]);
        assert_eq!(orient(&strip(), 1), strip());
    }

    #[test]
    fn parses_exif_orientation_both_endians() {
        // tiff header, ifd at 8 with one entry: tag 0x0112, short, count 1, value 6.
        let le = [b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0, 0x12, 0x01, 3, 0, 1, 0, 0, 0, 6, 0, 0, 0];
        let be = [b'M', b'M', 0, 42, 0, 0, 0, 8, 0, 1, 0x01, 0x12, 0, 3, 0, 0, 0, 1, 0, 6, 0, 0];
        assert_eq!(exif_orientation(&le), 6);
        assert_eq!(exif_orientation(&be), 6);
        assert_eq!(exif_orientation(b"junk"), 1);
    }

    #[test]
    fn shrink_keeps_aspect() {
        let big = RgbImage::filled(1200, 800, [10, 20, 30]);
        let small = shrink(big);
        assert_eq!((small.width(), small.height()), (384, 256));
        assert_eq!(small.pixel(5, 5), [10, 20, 30]);
    }

    #[test]
    fn decodes_jpeg_scaled_and_png() {
        let dir = tempfile::tempdir().unwrap();
        let img = image::RgbImage::from_fn(1024, 768, |x, _| image::Rgb([(x % 256) as u8, 100, 50]));
        img.save(dir.path().join("a.jpg")).unwrap();
        img.save(dir.path().join("b.png")).unwrap();
        let jpg = load(&dir.path().join("a.jpg")).unwrap();
        assert_eq!((jpg.width, jpg.height), (1024, 768));
        assert!(jpg.image.height() >= TARGET && jpg.image.height() < 768, "decoded at reduced scale");
        let png = load(&dir.path().join("b.png")).unwrap();
        assert_eq!(png.image.height(), TARGET);
        for (from, to, expected) in [("a.jpg", "no-extension", jpg), ("b.png", "renamed.jpg", png)] {
            let path = dir.path().join(to);
            std::fs::rename(dir.path().join(from), &path).unwrap();
            assert_eq!(dimensions(&path), Some((1024, 768)));
            assert_eq!(load(&path).unwrap().image, expected.image);
        }
    }

    #[test]
    fn reads_icons_targa_and_portable_pixmaps() {
        let dir = tempfile::tempdir().unwrap();
        let pixels = image::RgbImage::from_pixel(32, 16, image::Rgb([70, 80, 90]));
        for name in ["icon.ico", "picture.tga", "picture.ppm"] {
            let path = dir.path().join(name);
            if name == "icon.ico" {
                // PNG entries in ICO use RGBA, even for opaque icons.
                image::RgbaImage::from_pixel(32, 16, image::Rgba([70, 80, 90, 255])).save(&path).unwrap();
            } else {
                pixels.save(&path).unwrap();
            }
            assert_eq!(dimensions(&path), Some((32, 16)));
            assert_eq!(load(&path).unwrap().image.pixel(0, 0), [70, 80, 90]);
        }
    }
}
