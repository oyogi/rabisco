//! reuses the thumbnails the desktop already made (freedesktop.org spec).
//!
//! gnome files writes a 256 px png for every picture it shows, much cheaper to
//! read than a large png or avif.

use std::fs::File;
use std::io::BufReader;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use rabisco_core::RgbImage;

/// sizes to try, best first (the encoder wants ≥ 256 px).
const FLAVOURS: [&str; 4] = ["x-large", "large", "xx-large", "normal"];

/// `file://` uri of an absolute path, escaped exactly like glib does.
#[must_use]
pub fn file_uri(path: &Path) -> String {
    use std::fmt::Write;
    use std::os::unix::ffi::OsStrExt;
    const KEEP: &[u8] = b"/!$&'()*+,=:@-._~";
    let mut uri = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || KEEP.contains(&b) {
            uri.push(b as char);
        } else {
            let _ = write!(uri, "%{b:02X}");
        }
    }
    uri
}

/// the thumbnail's file stem: the md5 of the picture's uri, in hex.
#[must_use]
pub fn digest(path: &Path) -> String {
    format!("{:x}", md5::compute(file_uri(path)))
}

fn candidates(cache: &Path, path: &Path) -> impl Iterator<Item = PathBuf> {
    let name = format!("{}.png", digest(path));
    let cache = cache.to_path_buf();
    FLAVOURS.into_iter().map(move |f| cache.join(f).join(&name))
}

/// loads a fresh thumbnail of `path` (modified at `mtime`), if one exists.
#[must_use]
pub fn load(cache: &Path, path: &Path, mtime: i64) -> Option<RgbImage> {
    load_at(cache, path, mtime, 0)
}

pub(crate) fn load_at(cache: &Path, path: &Path, mtime: i64, nsec: i64) -> Option<RgbImage> {
    candidates(cache, path).find_map(|thumb| decode(&thumb, mtime, nsec))
}

fn decode(thumb: &Path, mtime: i64, nsec: i64) -> Option<RgbImage> {
    let file = File::open(thumb).ok()?;
    // Thumb::MTime only records seconds. A cached PNG can predate a second edit.
    let saved = file.metadata().ok()?;
    if (saved.mtime(), saved.mtime_nsec()) < (mtime, nsec) {
        return None;
    }
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let fresh = reader
        .info()
        .uncompressed_latin1_text
        .iter()
        .find(|t| t.keyword == "Thumb::MTime")
        .is_some_and(|t| t.text.trim().parse::<i64>() == Ok(mtime));
    // Even the largest desktop thumbnail (xx-large) fits in 1024 px.
    // Check the dimensions before allocating the expanded frame buffer.
    if !fresh || reader.info().width.max(reader.info().height) > 1024 {
        return None;
    }
    let mut buf = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (frame.width, frame.height);
    let px = &buf[..frame.buffer_size()];
    let rgb: Vec<u8> = match frame.color_type {
        png::ColorType::Rgb => px.to_vec(),
        png::ColorType::Rgba => px.as_chunks::<4>().0.iter().flat_map(|p| over_white(p[0], p[1], p[2], p[3])).collect(),
        png::ColorType::Grayscale => px.iter().flat_map(|&g| [g, g, g]).collect(),
        png::ColorType::GrayscaleAlpha => {
            px.as_chunks::<2>().0.iter().flat_map(|p| over_white(p[0], p[0], p[0], p[1])).collect()
        }
        png::ColorType::Indexed => return None, // EXPAND removes palettes
    };
    RgbImage::from_raw(w, h, rgb)
}

fn over_white(r: u8, g: u8, b: u8, a: u8) -> [u8; 3] {
    let a = u16::from(a);
    let f = |c: u8| ((u16::from(c) * a + 255 * (255 - a)) / 255) as u8;
    [f(r), f(g), f(b)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_escaping_matches_glib() {
        let p = Path::new("/home/ana/Imagens/Capturas de tela/pôr do sol #1.png");
        assert_eq!(file_uri(p), "file:///home/ana/Imagens/Capturas%20de%20tela/p%C3%B4r%20do%20sol%20%231.png");
        // every other printable ascii character, as `g_filename_to_uri` writes it
        let p = Path::new("/!\"$%&'()*+,-.:;<=>?@[\\]^_`{|}~");
        assert_eq!(file_uri(p), "file:///!%22$%25&'()*+,-.:%3B%3C=%3E%3F@%5B%5C%5D%5E_%60%7B%7C%7D~");
    }

    #[test]
    fn thumbnail_name_is_md5_of_uri() {
        // matches what gnome files wrote for this picture.
        let p = Path::new("/home/yogi/Imagens/Imagem colada.png");
        let first = candidates(Path::new("/c"), p).next().unwrap();
        assert_eq!(first, Path::new("/c/x-large/89cc3c76d0f82f7d5f713861019f6e09.png"));
    }

    #[test]
    fn stale_thumbnails_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let thumb = dir.path().join("t.png");
        let mut enc = png::Encoder::new(File::create(&thumb).unwrap(), 2, 1);
        enc.set_color(png::ColorType::Rgb);
        enc.add_text_chunk("Thumb::MTime".into(), "100".into()).unwrap();
        enc.write_header().unwrap().write_image_data(&[255, 0, 0, 0, 0, 255]).unwrap();
        assert_eq!(decode(&thumb, 100, 0).unwrap().pixel(1, 0), [0, 0, 255]);
        assert!(decode(&thumb, 101, 0).is_none());
        let saved = std::time::UNIX_EPOCH + std::time::Duration::new(100, 200_000_000);
        File::open(&thumb).unwrap().set_modified(saved).unwrap();
        assert!(decode(&thumb, 100, 100_000_000).is_some());
        assert!(decode(&thumb, 100, 880_000_000).is_none());
    }

    #[test]
    fn oversized_thumbnails_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let thumb = dir.path().join("t.png");
        let mut enc = png::Encoder::new(File::create(&thumb).unwrap(), 1025, 1);
        enc.set_color(png::ColorType::Rgb);
        enc.add_text_chunk("Thumb::MTime".into(), "100".into()).unwrap();
        enc.write_header().unwrap().write_image_data(&[0; 1025 * 3]).unwrap();
        assert!(decode(&thumb, 100, 0).is_none());
    }
}
