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

/// File identity, size and timestamps, or `None` for a non-regular file.
#[must_use]
pub fn stat(path: &Path) -> Option<Meta> {
    metadata(&std::fs::metadata(path).ok()?)
}

/// A search can still use legacy rows until their next refresh. Compare
/// only the facts the writer recorded, including subsecond mtime in v2.
pub(crate) fn same_version(before: &Meta, now: &Meta) -> bool {
    before.size == now.size
        && before.mtime == now.mtime
        && (before.mtime_nsec == -1 || before.mtime_nsec == now.mtime_nsec)
        && (before.ctime_nsec == -1
            || (before.ctime, before.ctime_nsec, before.inode) == (now.ctime, now.ctime_nsec, now.inode))
}

/// A replacement at the same path must not inherit the previous picture's score.
pub(crate) fn current(path: &Path, before: &Meta) -> bool {
    let Some(now) = path.symlink_metadata().ok().and_then(|m| metadata(&m)) else { return false };
    same_version(before, &now) && std::fs::File::open(path).is_ok()
}

fn metadata(m: &std::fs::Metadata) -> Option<Meta> {
    if !m.is_file() {
        return None;
    }
    Some(Meta {
        mtime: m.mtime(),
        mtime_nsec: m.mtime_nsec(),
        ctime: m.ctime(),
        ctime_nsec: m.ctime_nsec(),
        inode: m.ino(),
        size: m.len(),
        ..Meta::default()
    })
}

pub(crate) fn unchanged(before: &Meta, now: &Meta) -> bool {
    // Missing fields must come from a new decode, never a guess about an old row.
    before.mtime_nsec != -1 && before.ctime_nsec != -1 && same_version(before, now)
}

/// every picture under `roots`, skipping hidden files and folders, sorted.
#[must_use]
pub fn pictures(roots: &[PathBuf]) -> Vec<(PathBuf, Meta)> {
    inventory(roots).found
}

#[derive(Default)]
pub(crate) struct Inventory {
    pub found: Vec<(PathBuf, Meta)>,
    /// A failed walk cannot establish that the pictures below it were deleted.
    pub unavailable: Vec<PathBuf>,
}

pub(crate) fn inventory(roots: &[PathBuf]) -> Inventory {
    let mut scan = Inventory::default();
    for root in roots {
        let entries = walkdir::WalkDir::new(root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'));
        for entry in entries {
            let entry = match entry {
                Ok(e) => e,
                Err(error) => {
                    tracing::warn!("incomplete picture scan: {error}");
                    scan.unavailable.push(error.path().unwrap_or(root).to_owned());
                    continue;
                }
            };
            if !entry.file_type().is_file() || !is_picture(entry.path()) {
                continue;
            }
            match std::fs::symlink_metadata(entry.path()) {
                Ok(m) => {
                    if let Some(meta) = metadata(&m) {
                        scan.found.push((entry.into_path(), meta));
                    }
                }
                Err(error) => {
                    tracing::warn!("cannot stat {}: {error}", entry.path().display());
                    scan.unavailable.push(entry.into_path());
                }
            }
        }
        // A drive may have disappeared during the walk.
        if !root.exists() {
            scan.unavailable.push(root.clone());
        }
    }
    scan.found.sort_by(|a, b| a.0.cmp(&b.0));
    scan.found.dedup_by(|a, b| a.0 == b.0);
    scan.unavailable.sort_unstable();
    scan.unavailable.dedup();
    scan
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
    fn rechecks_versions_without_excluding_legacy_timestamps() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("picture.png");
        std::fs::write(&path, b"first").unwrap();
        let before = stat(&path).unwrap();
        let v2 = Meta { ctime: 0, ctime_nsec: -1, inode: 0, ..before };
        let legacy = Meta { mtime_nsec: -1, ..v2 };
        assert!(current(&path, &before));
        assert!(current(&path, &v2));
        assert!(!unchanged(&v2, &before));
        assert!(current(&path, &legacy));
        assert!(same_version(&legacy, &before));
        assert!(!same_version(&legacy, &Meta { size: before.size + 1, ..before }));
        assert!(!unchanged(&legacy, &before), "upgrade on the next scan");
        let other_nanos = (before.mtime_nsec + 1) % 1_000_000_000;
        assert!(!current(&path, &Meta { mtime_nsec: other_nanos, ..before }));
        assert!(!current(&path, &Meta { mtime_nsec: other_nanos, ..v2 }));
        std::fs::write(&path, b"replacement").unwrap();
        assert!(!current(&path, &before));
        assert!(!current(&path, &legacy));
    }

    #[test]
    fn restored_mtime_cannot_mask_a_new_inode_or_a_later_change() {
        let before = Meta { inode: 100, ctime: 1234, ctime_nsec: 5, ..Meta::default() };
        assert!(unchanged(&before, &before));
        for changed in [Meta { inode: 101, ..before }, Meta { ctime: 1235, ..before }, Meta { ctime_nsec: 6, ..before }]
        {
            assert!(!same_version(&before, &changed));
            assert!(!unchanged(&before, &changed));
        }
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
