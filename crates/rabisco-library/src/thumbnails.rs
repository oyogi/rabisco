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
    let source = path.metadata().ok()?;
    (source.mtime() == mtime).then(|| lookup(cache, path, path)).flatten().map(|(_, image)| image)
}

/// Use the desktop path for the thumbnail key and the accessible (possibly
/// portal) path to check the actual file. Shell icons and indexing must
/// agree about which version of the picture the PNG represents.
#[must_use]
pub fn lookup(cache: &Path, path: &Path, host: &Path) -> Option<(PathBuf, RgbImage)> {
    candidates(cache, host).find_map(|thumb| {
        let file = File::open(&thumb).ok()?;
        let source = File::open(path).ok()?.metadata().ok()?;
        let image = decode(file, &source, &file_uri(host))?;
        Some((thumb, image))
    })
}

fn decode(file: File, source: &std::fs::Metadata, uri: &str) -> Option<RgbImage> {
    let saved = file.metadata().ok()?;
    // A copy can restore a past mtime. Its inode change time still tells us
    // if the original changed after this thumbnail was written.
    if (saved.mtime(), saved.mtime_nsec()) < (source.mtime(), source.mtime_nsec())
        || (saved.ctime(), saved.ctime_nsec()) < (source.ctime(), source.ctime_nsec())
    {
        return None;
    }
    let mut decoder = png::Decoder::new(BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut fresh = false;
    for field in &reader.info().uncompressed_latin1_text {
        match field.keyword.as_str() {
            "Thumb::MTime" => {
                if field.text.trim().parse::<i64>() != Ok(source.mtime()) {
                    return None;
                }
                fresh = true;
            }
            "Thumb::Size" if field.text.trim().parse::<u64>() != Ok(source.len()) => return None,
            "Thumb::URI" if field.text != uri => return None,
            _ => {}
        }
    }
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
pub(crate) mod tests {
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

    fn picture(dir: &Path) -> PathBuf {
        let path = dir.join("source.png");
        std::fs::write(&path, b"photo").unwrap();
        set_time(&path, 100, 500_000_000);
        path
    }

    fn set_time(path: &Path, seconds: u64, nanos: u32) {
        let time = std::time::UNIX_EPOCH + std::time::Duration::new(seconds, nanos);
        File::open(path).unwrap().set_modified(time).unwrap();
    }

    pub(crate) fn write_thumbnail(cache: &Path, source: &Path, width: u32, fields: &[(&str, &str)]) -> PathBuf {
        let thumb = candidates(cache, source).next().unwrap();
        std::fs::create_dir_all(thumb.parent().unwrap()).unwrap();
        let mut enc = png::Encoder::new(File::create(&thumb).unwrap(), width, 1);
        enc.set_color(png::ColorType::Rgb);
        for &(key, value) in fields {
            enc.add_text_chunk(key.into(), value.into()).unwrap();
        }
        enc.write_header().unwrap().write_image_data(&vec![50; width as usize * 3]).unwrap();
        thumb
    }

    #[test]
    fn thumbnail_metadata_must_match_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path();
        let photo = picture(cache);
        let mtime = ("Thumb::MTime", "100");
        let size = ("Thumb::Size", "5");
        let uri = file_uri(&photo);
        let original = ("Thumb::URI", uri.as_str());
        for fields in [
            vec![size, original],
            vec![("Thumb::MTime", "101")],
            vec![mtime, ("Thumb::Size", "6")],
            vec![mtime, ("Thumb::URI", "file:///other.png")],
        ] {
            write_thumbnail(cache, &photo, 2, &fields);
            assert!(lookup(cache, &photo, &photo).is_none());
        }
        let thumb = write_thumbnail(cache, &photo, 2, &[mtime, size, original]);
        assert_eq!(load(cache, &photo, 100).unwrap().pixel(1, 0), [50; 3]);
        assert!(load(cache, &photo, 101).is_none());
        set_time(&thumb, 100, 600_000_000);
        assert!(load(cache, &photo, 100).is_some());
        set_time(&thumb, 100, 200_000_000);
        assert!(load(cache, &photo, 100).is_none());
    }

    #[test]
    fn oversized_thumbnails_are_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let photo = picture(dir.path());
        write_thumbnail(dir.path(), &photo, 1025, &[("Thumb::MTime", "100")]);
        assert!(load(dir.path(), &photo, 100).is_none());
    }
}
