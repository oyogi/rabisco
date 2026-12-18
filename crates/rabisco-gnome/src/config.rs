//! build-time configuration (set by meson, development defaults otherwise).

use std::path::PathBuf;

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

/// folders to index: from settings, else the pictures folder.
pub fn folders() -> Vec<PathBuf> {
    let saved: Vec<PathBuf> =
        settings().map(|s| s.strv("folders").iter().map(|f| PathBuf::from(f.as_str())).collect()).unwrap_or_default();
    // A disconnected drive or an expired portal grant is still a preference.
    // Falling back in that case silently searches a different folder.
    if saved.is_empty() { vec![rabisco_library::xdg::pictures_dir()] } else { saved }
}

pub fn set_folders(folders: &[PathBuf]) {
    if let Some(s) = settings() {
        let list: Vec<String> = folders.iter().map(|p| p.display().to_string()).collect();
        let list: Vec<&str> = list.iter().map(String::as_str).collect();
        if let Err(e) = s.set_strv("folders", list.as_slice()) {
            tracing::warn!("cannot save folders: {e}");
        }
    }
}
