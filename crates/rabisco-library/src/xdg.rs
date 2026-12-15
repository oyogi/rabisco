//! standard locations (xdg base directory and user-dirs specifications).

use std::path::{Path, PathBuf};

fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| PathBuf::from("/"), PathBuf::from)
}

fn env_dir(var: &str, fallback: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(fallback))
}

/// the host's base directory: inside a flatpak sandbox `$XDG_*` point into the
/// app's own directory, and the host's values come as `$HOST_XDG_*`.
fn host_dir(var: &str, fallback: &str) -> PathBuf {
    if !Path::new("/.flatpak-info").exists() {
        return env_dir(var, fallback);
    }
    env_dir(&format!("HOST_{var}"), fallback)
}

/// `$XDG_CACHE_HOME/rabisco`: the index, which can always be rebuilt.
#[must_use]
pub fn cache_dir() -> PathBuf {
    env_dir("XDG_CACHE_HOME", ".cache").join("rabisco")
}

/// the desktop's thumbnails, shared with the file manager.
#[must_use]
pub fn thumbnails_dir() -> PathBuf {
    host_dir("XDG_CACHE_HOME", ".cache").join("thumbnails")
}

/// where gnome files (through nautilus-python) loads the user's extensions.
#[must_use]
pub fn files_extensions_dir() -> PathBuf {
    host_dir("XDG_DATA_HOME", ".local/share").join("nautilus-python").join("extensions")
}

/// the user's pictures folder, localised (e.g. `~/Imagens`).
#[must_use]
pub fn pictures_dir() -> PathBuf {
    [env_dir("XDG_CONFIG_HOME", ".config"), host_dir("XDG_CONFIG_HOME", ".config")]
        .iter()
        .find_map(|config| std::fs::read_to_string(config.join("user-dirs.dirs")).ok())
        .and_then(|text| parse_user_dir(&text, "XDG_PICTURES_DIR", &home()))
        .unwrap_or_else(|| home().join("Pictures"))
}

fn parse_user_dir(text: &str, key: &str, home: &Path) -> Option<PathBuf> {
    let value = text.lines().map(str::trim).find_map(|l| l.strip_prefix(key)?.trim_start().strip_prefix('='))?;
    let value = value.trim().trim_matches('"');
    let path = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    };
    (path.is_absolute() && path != home).then_some(path)
}

/// where the encoder lives: `$RABISCO_MODEL_DIR`, then the user's and the
/// system's data directories.
#[must_use]
pub fn model_dir(id: &str) -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("RABISCO_MODEL_DIR") {
        return Some(PathBuf::from(dir));
    }
    let mut dirs = vec![env_dir("XDG_DATA_HOME", ".local/share")];
    let system = std::env::var("XDG_DATA_DIRS").unwrap_or_else(|_| "/usr/local/share:/usr/share".into());
    dirs.extend(system.split(':').filter(|d| !d.is_empty()).map(PathBuf::from));
    dirs.into_iter().map(|d| d.join("rabisco/models").join(id)).find(|d| d.join("model.json").is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_localised_user_dirs() {
        let text = "# comment\nXDG_DESKTOP_DIR=\"$HOME/Área de trabalho\"\nXDG_PICTURES_DIR=\"$HOME/Imagens\"\n";
        assert_eq!(parse_user_dir(text, "XDG_PICTURES_DIR", Path::new("/home/a")), Some("/home/a/Imagens".into()));
        assert_eq!(parse_user_dir(text, "XDG_MUSIC_DIR", Path::new("/home/a")), None);
    }

    #[test]
    fn ignores_home_itself() {
        let text = "XDG_PICTURES_DIR=\"$HOME/\"";
        assert_eq!(parse_user_dir(text, "XDG_PICTURES_DIR", Path::new("/home/a")), None);
    }
}
