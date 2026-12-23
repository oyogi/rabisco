//! finds pictures under a set of folders.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use rabisco_core::Meta;

/// extensions we can describe (directly or through a desktop thumbnail).
const DECODABLE: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "apng", "webp", "gif", "bmp", "tif", "tiff", "ico", "tga", "dds", "pnm",
    "pbm", "pgm", "ppm", "pam", "hdr", "rgbe",
];
/// read from a desktop thumbnail, or by the decoder the app lends (`Library::with_decoder`).
const THUMBNAIL_ONLY: &[&str] = &["heic", "heif", "hif", "avif", "avifs", "jxl", "exr", "qoi", "xpm"];

#[must_use]
pub fn is_picture(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        let e = e.to_ascii_lowercase();
        DECODABLE.contains(&e.as_str()) || THUMBNAIL_ONLY.contains(&e.as_str())
    })
}

#[must_use]
pub fn needs_thumbnail(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| THUMBNAIL_ONLY.contains(&e.to_ascii_lowercase().as_str()))
}

/// size and modification time, or `None` if `path` is not a regular file.
#[must_use]
pub fn stat(path: &Path) -> Option<Meta> {
    let m = std::fs::metadata(path).ok()?;
    if !m.is_file() {
        return None;
    }
    Some(Meta { mtime: m.mtime(), mtime_nsec: m.mtime_nsec(), size: m.len(), width: 0, height: 0 })
}

pub(crate) fn unchanged(before: &Meta, now: &Meta) -> bool {
    before.size == now.size && before.mtime == now.mtime && before.mtime_nsec == now.mtime_nsec
}

/// every picture under `roots`, skipping hidden files and folders, sorted.
#[must_use]
pub fn pictures(roots: &[PathBuf]) -> Vec<(PathBuf, Meta)> {
    let mut found: Vec<(PathBuf, Meta)> = roots
        .iter()
        .flat_map(|root| {
            walkdir::WalkDir::new(root)
                .follow_links(false)
                .into_iter()
                .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'))
                .filter_map(Result::ok)
                .filter(|e| e.file_type().is_file() && is_picture(e.path()))
                .filter_map(|e| stat(e.path()).map(|m| (e.into_path(), m)))
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found.dedup_by(|a, b| a.0 == b.0);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_pictures_and_skips_hidden() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("trip/.cache")).unwrap();
        for f in ["a.JPG", "trip/b.png", "trip/notes.txt", "trip/.cache/c.jpg", ".d.webp"] {
            std::fs::write(root.join(f), b"x").unwrap();
        }
        let names: Vec<String> = pictures(&[root.to_path_buf(), root.join("trip")])
            .into_iter()
            .map(|(p, _)| p.strip_prefix(root).unwrap().display().to_string())
            .collect();
        assert_eq!(names, ["a.JPG", "trip/b.png"]);
    }

    #[test]
    fn classifies_extensions() {
        assert!(is_picture(Path::new("x.HEIC")));
        assert!(needs_thumbnail(Path::new("x.heic")));
        assert!(!needs_thumbnail(Path::new("x.jpeg")));
        for ext in DECODABLE.iter().chain(THUMBNAIL_ONLY) {
            let path = PathBuf::from(format!("x.{}", ext.to_ascii_uppercase()));
            assert!(is_picture(&path));
            assert_eq!(needs_thumbnail(&path), THUMBNAIL_ONLY.contains(ext));
        }
        assert!(!is_picture(Path::new("x.pdf")));
    }
}
