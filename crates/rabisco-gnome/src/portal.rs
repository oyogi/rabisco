//! folders the document portal shared with a flatpak'ed app (from GNOME Files or
//! the folder chooser) live under `$XDG_RUNTIME_DIR/doc`. this finds where they
//! really are, for showing them and for the desktop's thumbnails.

use std::collections::HashMap;
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};

use gtk::{gio, glib};

const DOCUMENTS: &str = "org.freedesktop.portal.Documents";

pub fn host_path(path: &Path) -> PathBuf {
    let Ok(rest) = path.strip_prefix(glib::user_runtime_dir().join("doc")) else {
        return path.to_owned();
    };
    let mut parts = rest.iter();
    let (Some(id), Some(_)) = (parts.next(), parts.next()) else {
        return path.to_owned();
    };
    let id = id.to_string_lossy().into_owned();
    let host = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE)
        .and_then(|bus| {
            bus.call_sync(
                Some(DOCUMENTS),
                "/org/freedesktop/portal/documents",
                DOCUMENTS,
                "GetHostPaths",
                Some(&(vec![id.clone()],).into()),
                Some(glib::VariantTy::new("(a{say})").expect("valid type")),
                gio::DBusCallFlags::NONE,
                1000,
                gio::Cancellable::NONE,
            )
        })
        .ok()
        .and_then(|reply| reply.child_value(0).get::<HashMap<String, Vec<u8>>>())
        .and_then(|mut paths| paths.remove(&id));
    match host {
        Some(mut bytes) => {
            if bytes.last() == Some(&0) {
                bytes.pop();
            }
            let host = PathBuf::from(std::ffi::OsString::from_vec(bytes));
            let inner = parts.as_path();
            if inner.as_os_str().is_empty() { host } else { host.join(inner) }
        }
        None => path.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_paths_are_kept() {
        assert_eq!(host_path(Path::new("/home/me/Pictures")), Path::new("/home/me/Pictures"));
    }
}
