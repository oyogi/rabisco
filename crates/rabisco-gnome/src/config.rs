//! Build-time configuration (set by Meson; development defaults otherwise).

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
/// Resource base path shared by every UI file.
pub const RESOURCES: &str = "/io/github/oyogi/Rabisco";

/// `GSettings`, when the schema is installed. Development builds run without it.
pub fn settings() -> Option<gio::Settings> {
    let source = gio::SettingsSchemaSource::default()?;
    source.lookup(APP_ID, true).map(|_| gio::Settings::new(APP_ID))
}

/// Folders to index: from settings, else the Pictures folder.
pub fn folders() -> Vec<PathBuf> {
    let saved: Vec<PathBuf> =
        settings().map(|s| s.strv("folders").iter().map(|f| PathBuf::from(f.as_str())).collect()).unwrap_or_default();
    let existing: Vec<PathBuf> = saved.into_iter().filter(|p| p.is_dir()).collect();
    if existing.is_empty() { vec![rabisco_library::xdg::pictures_dir()] } else { existing }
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
