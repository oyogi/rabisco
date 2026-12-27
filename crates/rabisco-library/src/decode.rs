//! loads pictures at the small size the descriptors need, as fast as possible.

use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::sync::{Condvar, Mutex};

use jpeg_decoder::{CodingProcess, PixelFormat};
use rabisco_core::RgbImage;

/// shortest side we aim for: the encoder looks at 256 px.
pub const TARGET: u32 = 256;
/// refuse absurd dimensions (decompression bombs).
pub const MAX_PIXELS: u64 = 200_000_000;
/// the most memory one picture may take: that many pixels at 8 bits per colour.
const MAX_BYTES: u64 = 3 * MAX_PIXELS;
/// pictures decoded at full size share this much memory, whatever the thread
/// count: small ones run side by side, large ones take turns.
const BUDGET: u64 = 192_000_000;

static IN_FLIGHT: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());

/// a share of the memory budget, returned on drop.
pub(crate) struct Share(u64);

impl Share {
    pub(crate) fn take(bytes: u64) -> Result<Self, DecodeError> {
        if bytes > MAX_BYTES {
            return Err(DecodeError::TooLarge);
        }
        let (used, freed) = &IN_FLIGHT;
        let mut n = used.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        // a picture larger than the whole budget waits until it runs alone.
        while *n > 0 && *n + bytes > BUDGET {
            n = freed.wait(n).unwrap_or_else(std::sync::PoisonError::into_inner);
        }
        *n += bytes;
        Ok(Self(bytes))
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
    #[error("picture changed or became unavailable during decoding")]
    Changed,
}

impl DecodeError {
    /// A failed read is not evidence that a previously indexed picture is
    /// corrupt. Decoders can encounter I/O errors after the initial open.
    pub(crate) fn retryable(&self) -> bool {
        match self {
            Self::Changed | Self::Io(_) => true,
            Self::Jpeg(jpeg_decoder::Error::Io(e)) | Self::Image(image::ImageError::IoError(e)) => {
                !matches!(e.kind(), std::io::ErrorKind::InvalidData | std::io::ErrorKind::UnexpectedEof)
            }
            _ => false,
        }
    }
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

/// Original dimensions after applying the orientation, without decoding pixels.
#[must_use]
pub fn dimensions(path: &Path) -> Option<(u32, u32)> {
    use image::ImageDecoder;
    let reader = open(path).ok()?;
    if reader.format() == Some(image::ImageFormat::Jpeg) {
        let mut dec = jpeg_decoder::Decoder::new(reader.into_inner());
        dec.read_info().ok()?;
        let info = dec.info()?;
        let orientation = dec.exif_data().map_or(1, exif_orientation);
        return Some(oriented_size((info.width.into(), info.height.into()), orientation));
    }
    let mut decoder = reader.into_decoder().ok()?;
    Some(oriented_size(decoder.dimensions(), decoder.orientation().ok()?.to_exif()))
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
    let samples = |w: u32, h: u32| u64::from(w) * u64::from(h) * info.pixel_format.pixel_bytes() as u64;
    let _share = Share::take(match info.coding_process {
        CodingProcess::DctSequential => samples(sw.into(), sh.into()),
        // stays whole until the last scan, at two bytes per sample.
        CodingProcess::DctProgressive => 2 * samples(w, h),
        // the decoder garbles these when it shrinks them, and cameras never write them.
        CodingProcess::Lossless => return Err(DecodeError::Unsupported),
    })?;
    let px = dec.decode()?;
    let rgb: Vec<u8> = match info.pixel_format {
        PixelFormat::RGB24 => px,
        PixelFormat::L8 => px.iter().flat_map(|&g| [g, g, g]).collect(),
        PixelFormat::L16 => return Err(DecodeError::Unsupported),
        // amounts of ink: the decoder has already undone adobe's inversion.
        PixelFormat::CMYK32 => px
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[c, m, y, k]| {
                let light = 255 - u16::from(k);
                [c, m, y].map(|ink| ((255 - u16::from(ink)) * light / 255) as u8)
            })
            .collect(),
    };
    let image = RgbImage::from_raw(sw.into(), sh.into(), rgb).ok_or(DecodeError::Unsupported)?;
    Ok(upright(image, (w, h), dec.exif_data().map_or(1, exif_orientation)))
}

fn load_other(reader: image::ImageReader<BufReader<File>>) -> Result<Decoded, DecodeError> {
    use image::{ColorType, ImageDecoder};
    let mut decoder = reader.into_decoder()?;
    let (w, h) = decoder.dimensions();
    let pixels = u64::from(w) * u64::from(h);
    if pixels > MAX_PIXELS {
        return Err(DecodeError::TooLarge);
    }
    // other colour types are converted, next to the original.
    let converted = if matches!(decoder.color_type(), ColorType::Rgb8 | ColorType::Rgba8) { 0 } else { 4 * pixels };
    let _share = Share::take(decoder.total_bytes().saturating_add(converted))?;
    let orientation = decoder.orientation()?.to_exif();
    let img = image::DynamicImage::from_decoder(decoder)?;
    let rgb =
        if img.color().has_alpha() { over_white(img.into_rgba8().into_raw()) } else { img.into_rgb8().into_raw() };
    let image = RgbImage::from_raw(w, h, rgb).ok_or(DecodeError::Unsupported)?;
    Ok(upright(image, (w, h), orientation))
}

/// lays straight-alpha pixels over white, in place: the picture may be huge.
fn over_white(mut px: Vec<u8>) -> Vec<u8> {
    let count = px.len() / 4;
    for i in 0..count {
        let a = u16::from(px[i * 4 + 3]);
        for c in 0..3 {
            px[i * 3 + c] = ((u16::from(px[i * 4 + c]) * a + 255 * (255 - a)) / 255) as u8;
        }
    }
    px.truncate(count * 3);
    px
}

fn oriented_size((w, h): (u32, u32), orientation: u8) -> (u32, u32) {
    if orientation >= 5 { (h, w) } else { (w, h) }
}

/// shrinks a picture of `w x h` pixels, then turns it as its exif tag says.
fn upright(image: RgbImage, (w, h): (u32, u32), orientation: u8) -> Decoded {
    let (width, height) = oriented_size((w, h), orientation);
    let image = shrink(image);
    Decoded { image: if orientation == 1 { image } else { orient(&image, orientation) }, width, height }
}

/// area-downscales so the shortest side is about [`TARGET`].
#[must_use]
pub fn shrink(image: RgbImage) -> RgbImage {
    let (w, h) = (image.width(), image.height());
    let short = w.min(h);
    if short <= TARGET + TARGET / 4 {
        return image;
    }
    image.resized((w * TARGET).div_ceil(short), (h * TARGET).div_ceil(short))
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
    let (nw, nh) = oriented_size((w, h), orientation);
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

    #[test]
    fn distinguish_read_failures_from_truncated_images() {
        use std::io::ErrorKind;
        for (kind, retry) in [(ErrorKind::TimedOut, true), (ErrorKind::UnexpectedEof, false)] {
            let jpeg = DecodeError::Jpeg(jpeg_decoder::Error::Io(kind.into()));
            let png = DecodeError::Image(image::ImageError::IoError(kind.into()));
            assert_eq!(jpeg.retryable(), retry);
            assert_eq!(png.retryable(), retry);
        }
    }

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
    fn header_and_direct_decodes_agree_for_every_jpeg_orientation() {
        use image::ImageEncoder;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rotated.jpg");
        for tag in 1..=8 {
            let exif = vec![b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0, 0x12, 1, 3, 0, 1, 0, 0, 0, tag, 0, 0, 0, 0, 0, 0, 0];
            let mut encoder = image::codecs::jpeg::JpegEncoder::new(File::create(&path).unwrap());
            encoder.set_exif_metadata(exif).unwrap();
            encoder.write_image(&[80; 8 * 4 * 3], 8, 4, image::ExtendedColorType::Rgb8).unwrap();
            let direct = load(&path).unwrap();
            assert_eq!(dimensions(&path), Some((direct.width, direct.height)));
            assert_eq!(dimensions(&path), Some(if tag < 5 { (8, 4) } else { (4, 8) }));
        }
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
    fn cmyk_jpegs_keep_their_colours() {
        let dir = tempfile::tempdir().unwrap();
        // four flat quarters of ink, stored as cmyk and as photoshop's ycck
        for bytes in [&include_bytes!("../tests/data/cmyk.jpg")[..], include_bytes!("../tests/data/ycck.jpg")] {
            let path = dir.path().join("print.jpg");
            std::fs::write(&path, bytes).unwrap();
            let image = load(&path).unwrap().image;
            for ((x, y), rgb) in
                [((8, 8), [255, 0, 0]), ((24, 8), [255; 3]), ((8, 24), [55; 3]), ((24, 24), [0, 102, 205])]
            {
                let close = image.pixel(x, y).iter().zip(rgb).all(|(&a, b): (_, u8)| a.abs_diff(b) <= 3);
                assert!(close, "{:?} instead of {rgb:?}", image.pixel(x, y));
            }
        }
    }

    #[test]
    fn refuses_pictures_that_need_too_much_memory() {
        let dir = tempfile::tempdir().unwrap();
        let error = |name: &str, bytes: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            load(&path).unwrap_err()
        };
        let too_large = |name: &str, bytes: &[u8]| matches!(error(name, bytes), DecodeError::TooLarge);
        // headers alone, with 180 million pixels each
        assert!(too_large("16-bit.ppm", b"P6 15000 12000 65535\n"));
        assert!(!too_large("8-bit.ppm", b"P6 15000 12000 255\n"));
        let jpeg = |sof: u8| {
            let [w, h] = [15000u16, 12000].map(u16::to_be_bytes);
            let frame = [0xff, 0xd8, 0xff, sof, 0, 17, 8, h[0], h[1], w[0], w[1], 3];
            [&frame[..], &[1, 0x11, 0, 2, 0x11, 0, 3, 0x11, 0]].concat()
        };
        assert!(too_large("progressive.jpg", &jpeg(0xc2)), "held whole until the last scan");
        assert!(!too_large("baseline.jpg", &jpeg(0xc0)), "shrinks as it is read");
        assert!(matches!(error("lossless.jpg", &jpeg(0xc3)), DecodeError::Unsupported));
    }

    #[test]
    fn transparency_is_white_paper() {
        assert_eq!(
            over_white(vec![0, 0, 0, 0, 10, 20, 30, 255, 200, 100, 0, 51]),
            [255, 255, 255, 10, 20, 30, 244, 224, 204]
        );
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
