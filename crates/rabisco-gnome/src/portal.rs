//! folders the document portal shared with a flatpak'ed app (from GNOME Files or
//! the folder chooser) live under `$XDG_RUNTIME_DIR/doc`. this finds where they
//! really are, for showing them and for the desktop's thumbnails.

use std::collections::{BTreeMap, HashMap};
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use gtk::{gio, glib};

const DOCUMENTS: &str = "org.freedesktop.portal.Documents";

/// what the portal said of each folder: every picture in it asks again.
static ANSWERS: Mutex<BTreeMap<String, Option<PathBuf>>> = Mutex::new(BTreeMap::new());

pub fn host_path(path: &Path) -> PathBuf {
    let Ok(rest) = path.strip_prefix(glib::user_runtime_dir().join("doc")) else {
        return path.to_owned();
    };
    let mut parts = rest.iter();
    let (Some(id), Some(_)) = (parts.next(), parts.next()) else {
        return path.to_owned();
    };
    let id = id.to_string_lossy().into_owned();
    let host = ANSWERS.lock().expect("portal answers").entry(id).or_insert_with_key(|id| ask(id)).clone();
    match host {
        Some(host) if parts.as_path().as_os_str().is_empty() => host,
        Some(host) => host.join(parts.as_path()),
        None => path.to_owned(),
    }
}

fn ask(id: &str) -> Option<PathBuf> {
    let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
    let reply = bus.call_sync(
        Some(DOCUMENTS),
        "/org/freedesktop/portal/documents",
        DOCUMENTS,
        "GetHostPaths",
        Some(&(vec![id],).into()),
        Some(glib::VariantTy::new("(a{say})").expect("valid type")),
        gio::DBusCallFlags::NONE,
        1000,
        gio::Cancellable::NONE,
    );
    let mut bytes = reply.ok()?.child_value(0).get::<HashMap<String, Vec<u8>>>()?.remove(id)?;
    if bytes.last() == Some(&0) {
        bytes.pop();
    }
    Some(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_paths_are_kept() {
        assert_eq!(host_path(Path::new("/home/me/Pictures")), Path::new("/home/me/Pictures"));
    }
}
