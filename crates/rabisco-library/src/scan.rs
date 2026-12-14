//! Finds pictures under a set of folders.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use rabisco_core::Meta;

/// Extensions we can describe (directly or through a desktop thumbnail).
const DECODABLE: &[&str] = &["jpg", "jpeg", "jpe", "jfif", "png", "webp", "gif", "bmp", "tif", "tiff"];
/// Described only when the desktop has already thumbnailed them.
const THUMBNAIL_ONLY: &[&str] = &["heic", "heif", "avif", "jxl"];

/// Whether `path` names a picture we may index.
#[must_use]
pub fn is_picture(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        let e = e.to_ascii_lowercase();
        DECODABLE.contains(&e.as_str()) || THUMBNAIL_ONLY.contains(&e.as_str())
    })
}

/// Whether decoding needs a desktop thumbnail.
#[must_use]
pub fn needs_thumbnail(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| THUMBNAIL_ONLY.contains(&e.to_ascii_lowercase().as_str()))
}

/// Size and modification time, or `None` if `path` is not a regular file.
#[must_use]
pub fn stat(path: &Path) -> Option<Meta> {
    let m = std::fs::metadata(path).ok()?;
    if !m.is_file() {
        return None;
    }
    let mtime = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64;
    Some(Meta { mtime, size: m.len(), width: 0, height: 0 })
}

/// Every picture under `roots`, skipping hidden files and folders, sorted.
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
        assert!(!is_picture(Path::new("x.pdf")));
    }
}
