//! standard locations (xdg base directory and user-dirs specifications).

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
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
        .find_map(|config| std::fs::read(config.join("user-dirs.dirs")).ok())
        .and_then(|text| parse_user_dir(&text, "XDG_PICTURES_DIR", &home()))
        .unwrap_or_else(|| home().join("Pictures"))
}

fn parse_user_dir(text: &[u8], key: &str, home: &Path) -> Option<PathBuf> {
    let value = text.split(|&b| b == b'\n').rev().find_map(|line| {
        let rest = line.trim_ascii().strip_prefix(key.as_bytes())?.trim_ascii_start();
        Some(rest.strip_prefix(b"=")?.trim_ascii_start())
    })?;
    // user-dirs.dirs is shell-quoted, but only $HOME/ is expanded. Never
    // execute the file or convert its paths to Unicode.
    let mut unquoted = Vec::new();
    let value = if let Some(quoted) = value.strip_prefix(b"\"") {
        if !quoted.starts_with(b"$HOME/") && !quoted.starts_with(b"/") {
            return None;
        }
        let mut bytes = quoted.iter().copied().peekable();
        loop {
            match bytes.next()? {
                b'"' => break,
                b'\\' if matches!(bytes.peek(), Some(b'"' | b'\\' | b'$' | b'`')) => unquoted.push(bytes.next()?),
                byte => unquoted.push(byte),
            }
        }
        if bytes.find(|b| !b.is_ascii_whitespace()).is_some_and(|b| b != b'#') {
            return None;
        }
        unquoted.as_slice()
    } else {
        value
    };
    if value.contains(&0) {
        return None;
    }
    let path = Path::new(OsStr::from_bytes(value));
    let path = path.strip_prefix("$HOME").map_or_else(|_| path.to_owned(), |rest| home.join(rest));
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
    let system = std::env::var_os("XDG_DATA_DIRS")
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    dirs.extend(std::env::split_paths(&system).filter(|dir| dir.is_absolute()));
    dirs.into_iter().map(|d| d.join("rabisco/models").join(id)).find(|d| d.join("model.json").is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_localised_user_dirs() {
        let text = "# comment\nXDG_DESKTOP_DIR=\"$HOME/Área de trabalho\"\nXDG_PICTURES_DIR=\"$HOME/Imagens\"\n";
        assert_eq!(
            parse_user_dir(text.as_bytes(), "XDG_PICTURES_DIR", Path::new("/home/a")),
            Some("/home/a/Imagens".into())
        );
        assert_eq!(parse_user_dir(text.as_bytes(), "XDG_MUSIC_DIR", Path::new("/home/a")), None);
    }

    #[test]
    fn preserves_raw_bytes_and_shell_quoted_picture_names() {
        let parse = |text: &[u8]| parse_user_dir(text, "XDG_PICTURES_DIR", Path::new("/home/a"));
        let config = b"# \xff\nXDG_PICTURES_DIR = \"$HOME/Minhas \\\"fotos\\\" \\$2026\\\\Caf\xe9\" # album\n";
        assert_eq!(parse(config).unwrap().as_os_str().as_bytes(), b"/home/a/Minhas \"fotos\" $2026\\Caf\xe9");
        assert_eq!(parse(b"XDG_PICTURES_DIR=\"/data/photos\""), Some("/data/photos".into()));
        for value in ["$HOMELESS/album", "relative", "\"$HOME/album", "\"\\$HOME/album\"", "\"/tmp\"extra", "/a\0b"] {
            assert_eq!(parse(format!("XDG_PICTURES_DIR={value}").as_bytes()), None);
        }
    }

    #[test]
    fn ignores_home_itself() {
        let text = "XDG_PICTURES_DIR=\"$HOME/\"";
        assert_eq!(parse_user_dir(text.as_bytes(), "XDG_PICTURES_DIR", Path::new("/home/a")), None);
    }
}
