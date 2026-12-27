//! build-time configuration (set by meson, development defaults otherwise).

use std::path::{Path, PathBuf};

use gtk::gio;
use gtk::prelude::*;

pub const APP_ID: &str = match option_env!("RABISCO_APP_ID") {
    Some(id) => id,
    None => "io.github.oyogi.Rabisco",
};
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GETTEXT_PACKAGE: &str = "rabisco";
pub const LOCALEDIR: &str = match option_env!("RABISCO_LOCALEDIR") {
    Some(dir) => dir,
    None => "/usr/share/locale",
};
pub const RESOURCES: &str = "/io/github/oyogi/Rabisco";

/// Keep the chooser and the Files menu in sync with the desktop entry.
pub fn picture_types() -> impl Iterator<Item = &'static str> {
    include_str!("../../../data/io.github.oyogi.Rabisco.desktop.in")
        .lines()
        .filter_map(|line| line.strip_prefix("MimeType="))
        .flat_map(|types| types.split(';'))
        .filter(|mime| mime.starts_with("image/"))
}

/// `GSettings`, when the schema is installed. development builds run without it.
pub fn settings() -> Option<gio::Settings> {
    let source = gio::SettingsSchemaSource::default()?;
    source.lookup(APP_ID, true).map(|_| gio::Settings::new(APP_ID))
}

// GSettings strings are UTF-8. Keep existing absolute paths as they are,
// and let GIO escape names that otherwise lose bytes on the way to disk.
pub(crate) fn encode_folder(path: &Path) -> String {
    path.to_str().map_or_else(|| gio::File::for_path(path).uri().to_string(), str::to_owned)
}

pub(crate) fn decode_folder(value: &str) -> Option<PathBuf> {
    if value.starts_with("file:///") {
        gio::File::for_uri(value).path()
    } else {
        let path = Path::new(value);
        path.is_absolute().then(|| path.to_owned())
    }
}

/// folders to index: from settings, else the pictures folder.
pub fn folders() -> Vec<PathBuf> {
    let saved = settings().map(|s| s.strv("folders")).unwrap_or_default();
    // A disconnected drive or an expired portal grant is still a preference.
    // Falling back in that case silently searches a different folder.
    if saved.is_empty() {
        vec![rabisco_library::xdg::pictures_dir()]
    } else {
        saved.iter().filter_map(|value| decode_folder(value.as_str())).collect()
    }
}

pub fn set_folders(folders: &[PathBuf]) {
    if let Some(s) = settings() {
        let list: Vec<String> = folders.iter().map(|p| encode_folder(p)).collect();
        let list: Vec<&str> = list.iter().map(String::as_str).collect();
        if let Err(e) = s.set_strv("folders", list.as_slice()) {
            tracing::warn!("cannot save folders: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::ffi::OsStrExt;

    use super::*;

    #[test]
    fn folder_preferences_preserve_raw_names_and_existing_paths() {
        let ordinary = "/home/ana/Férias %20";
        assert_eq!(encode_folder(Path::new(ordinary)), ordinary);
        assert_eq!(decode_folder(ordinary).as_deref(), Some(Path::new(ordinary)));
        let raw = Path::new(std::ffi::OsStr::from_bytes(b"/home/ana/caf\xe9 #1"));
        let saved = encode_folder(raw);
        assert!(saved.starts_with("file:///"));
        assert_eq!(decode_folder(&saved).as_deref(), Some(raw));
        let similar = Path::new("/home/ana/caf� #1");
        assert_ne!(saved, encode_folder(similar));
        assert_eq!(decode_folder(&encode_folder(similar)).as_deref(), Some(similar));
        assert!(decode_folder("").is_none());
        assert!(decode_folder("relative").is_none());
        assert!(decode_folder("file://remote/album").is_none());
    }
}
