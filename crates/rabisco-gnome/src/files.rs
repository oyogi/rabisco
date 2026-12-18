//! the gnome files menu items: a nautilus-python extension that rabisco
//! writes into the user's data folder, with the labels in the user's language.
//! a flatpak cannot install anything system-wide, and this needs no root.

use std::io;
use std::path::PathBuf;
use std::time::SystemTime;

use gettextrs::gettext;
use gtk::{gio, prelude::*};

use crate::config::APP_ID;

const SOURCE: &str = include_str!("../../../nautilus/rabisco.py");

/// The optional host extension can be disabled by the Flatpak sandbox.
/// Do not offer its switch or try to install anything without access.
pub fn available() -> bool {
    if !std::path::Path::new("/.flatpak-info").exists() {
        return true;
    }
    gio::File::for_path(rabisco_library::xdg::files_extensions_dir())
        .query_info("standard::type,access::can-write", gio::FileQueryInfoFlags::NONE, gio::Cancellable::NONE)
        .is_ok_and(|info| info.file_type() == gio::FileType::Directory && info.boolean("access::can-write"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Missing,
    /// written, but gnome files has not loaded it since
    Waiting,
    Active,
}

fn file() -> PathBuf {
    // a python module name: no dots, one per app id
    let module = APP_ID.to_lowercase().replace('.', "_");
    rabisco_library::xdg::files_extensions_dir().join(format!("{module}.py"))
}

fn modified(path: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

pub fn state() -> State {
    let Some(written) = modified(&file()) else { return State::Missing };
    // the extension touches this file whenever gnome files loads it
    match modified(&file().with_extension("loaded")) {
        Some(loaded) if loaded >= written => State::Active,
        _ => State::Waiting,
    }
}

fn contents() -> String {
    let literal = |s: String| s.replace('\\', "\\\\").replace('"', "\\\"");
    SOURCE
        .replace("@APP_ID@", APP_ID)
        .replace("@SIMILAR@", &literal(gettext("Find Similar Pictures")))
        .replace("@SKETCH@", &literal(gettext("Search by Sketch…")))
}

pub fn install() -> io::Result<()> {
    if !available() {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let file = file();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // written aside and renamed, so gnome files never loads half a file
    gio::File::for_path(file)
        .replace_contents(
            contents().as_bytes(),
            None,
            false,
            gio::FileCreateFlags::PRIVATE | gio::FileCreateFlags::REPLACE_DESTINATION,
            gio::Cancellable::NONE,
        )
        .map(|_| ())
        .map_err(io::Error::other)
}

/// keeps an installed extension in step with this version and language.
pub fn refresh() {
    if !available() {
        return;
    }
    let Ok(current) = std::fs::read_to_string(file()) else { return };
    if current != contents()
        && let Err(e) = install()
    {
        tracing::warn!("cannot update the gnome files extension: {e}");
    }
}

pub fn remove() -> io::Result<()> {
    let file = file();
    let mut paths = vec![file.with_extension("loaded")];
    // python's bytecode cache, named after the module
    if let (Some(dir), Some(module)) = (file.parent(), file.file_stem().and_then(|m| m.to_str()))
        && let Ok(cached) = std::fs::read_dir(dir.join("__pycache__"))
    {
        let prefix = format!("{module}.");
        paths.extend(cached.flatten().map(|e| e.path()).filter(|p| {
            p.extension().is_some_and(|ext| ext == "pyc")
                && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&prefix))
        }));
    }
    paths.push(file);
    for path in paths {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
    }
    Ok(())
}

pub fn describe(state: State) -> String {
    match state {
        State::Missing => String::new(),
        State::Waiting => gettext("Restart Files to finish: log out and back in"),
        State::Active => gettext("Right-click a picture or a folder in Files"),
    }
}

/// how to install nautilus-python on the host, when the distribution is known.
pub fn requirement_command() -> Option<&'static str> {
    // a flatpak sees the host's os-release here, a native build reads its own
    let text = ["/run/host/os-release", "/etc/os-release"].iter().find_map(|p| std::fs::read_to_string(p).ok())?;
    let field = |key: &str| {
        text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).map(|v| v.trim_matches('"').to_owned())
    };
    let family = format!("{} {}", field("ID").unwrap_or_default(), field("ID_LIKE").unwrap_or_default());
    let is = |name: &str| family.split_whitespace().any(|w| w == name);
    let atomic =
        field("VARIANT_ID").is_some_and(|v| ["silverblue", "kinoite", "sericea", "onyx"].contains(&v.as_str()));
    if is("fedora") {
        Some(if atomic { "rpm-ostree install nautilus-python" } else { "sudo dnf install nautilus-python" })
    } else if is("debian") || is("ubuntu") {
        Some("sudo apt install python3-nautilus")
    } else if is("arch") {
        Some("sudo pacman -S python-nautilus")
    } else {
        None
    }
}
