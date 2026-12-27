//! `org.gnome.Shell.SearchProvider2`: type a description in the activities
//! overview and matching pictures appear, in any language.

use std::path::{Path, PathBuf};

use gtk::{gio, glib, prelude::*};
use rabisco_library::Request;

use crate::application::Application;

pub const OBJECT_PATH: &str = "/io/github/oyogi/Rabisco/SearchProvider";
const RESULTS: usize = 6;

const INTERFACE: &str = r#"
<node>
  <interface name="org.gnome.Shell.SearchProvider2">
    <method name="GetInitialResultSet">
      <arg type="as" name="terms" direction="in"/>
      <arg type="as" name="results" direction="out"/>
    </method>
    <method name="GetSubsearchResultSet">
      <arg type="as" name="previous_results" direction="in"/>
      <arg type="as" name="terms" direction="in"/>
      <arg type="as" name="results" direction="out"/>
    </method>
    <method name="GetResultMetas">
      <arg type="as" name="identifiers" direction="in"/>
      <arg type="aa{sv}" name="metas" direction="out"/>
    </method>
    <method name="ActivateResult">
      <arg type="s" name="identifier" direction="in"/>
      <arg type="as" name="terms" direction="in"/>
      <arg type="u" name="timestamp" direction="in"/>
    </method>
    <method name="LaunchSearch">
      <arg type="as" name="terms" direction="in"/>
      <arg type="u" name="timestamp" direction="in"/>
    </method>
  </interface>
</node>"#;

pub fn register(connection: &gio::DBusConnection, app: &Application) -> Result<gio::RegistrationId, glib::Error> {
    let info = gio::DBusNodeInfo::for_xml(INTERFACE)?
        .lookup_interface("org.gnome.Shell.SearchProvider2")
        .expect("interface is defined above");
    connection
        .register_object(OBJECT_PATH, &info)
        .method_call(glib::clone!(
            #[weak]
            app,
            move |_, _, _, _, method, params, invocation| handle(&app, method, &params, invocation)
        ))
        .build()
}

fn handle(app: &Application, method: &str, params: &glib::Variant, invocation: gio::DBusMethodInvocation) {
    match method {
        "GetInitialResultSet" => {
            let (terms,) = params.get::<(Vec<String>,)>().unwrap_or_default();
            search(app, &terms, invocation);
        }
        "GetSubsearchResultSet" => {
            let (_, terms) = params.get::<(Vec<String>, Vec<String>)>().unwrap_or_default();
            search(app, &terms, invocation);
        }
        "GetResultMetas" => {
            let (ids,) = params.get::<(Vec<String>,)>().unwrap_or_default();
            let guard = app.hold();
            let app = app.clone();
            glib::spawn_future_local(async move {
                let paths = result_paths(&app, &ids).await;
                let metas = paths.iter().filter_map(|p| meta(p));
                let array = glib::Variant::array_from_iter_with_type(glib::VariantTy::VARDICT, metas);
                invocation.return_value(Some(&glib::Variant::tuple_from_iter([array])));
                drop(guard);
            });
        }
        "ActivateResult" => {
            let (id, _, _) = params.get::<(String, Vec<String>, u32)>().unwrap_or_default();
            let guard = app.hold();
            let app = app.clone();
            glib::spawn_future_local(async move {
                if !result_paths(&app, std::slice::from_ref(&id)).await.is_empty()
                    && let Err(e) = gio::AppInfo::launch_default_for_uri(&id, gio::AppLaunchContext::NONE)
                {
                    tracing::warn!("cannot open {id}: {e}");
                }
                invocation.return_value(None);
                drop(guard);
            });
        }
        "LaunchSearch" => {
            // continue the search in the app, with the words already typed.
            let (terms, _) = params.get::<(Vec<String>, u32)>().unwrap_or_default();
            let window = app.main_window();
            window.set_description(&terms.join(" "));
            window.present();
            invocation.return_value(None);
        }
        _ => invocation.return_dbus_error("org.freedesktop.DBus.Error.UnknownMethod", method),
    }
}

fn search(app: &Application, terms: &[String], invocation: gio::DBusMethodInvocation) {
    let text = terms.join(" ");
    let reply = |ids: Vec<String>| (ids,).to_variant();
    if text.chars().count() < 3 {
        invocation.return_value(Some(&reply(Vec::new())));
        return;
    }
    let engine = match app.engine() {
        Ok(engine) if engine.has_text() => engine,
        _ => {
            invocation.return_value(Some(&reply(Vec::new())));
            return;
        }
    };
    let guard = app.hold();
    glib::spawn_future_local(async move {
        let request = Request { text: Some(text), ..Request::default() };
        let ids = engine
            .search(request, None, RESULTS)
            .await
            .map(|found| {
                // Preferences can change while the model is running.
                found
                    .into_iter()
                    .filter(|f| engine.is_searchable(&f.path))
                    .map(|f| gio::File::for_path(f.path).uri().to_string())
                    .collect()
            })
            .unwrap_or_default();
        invocation.return_value(Some(&reply(ids)));
        drop(guard);
    });
}

/// D-Bus callers supply the identifiers. Only accept local picture URIs
/// still in the user's library, even after a folder has been removed.
async fn result_paths(app: &Application, ids: &[String]) -> Vec<PathBuf> {
    let Ok(engine) = app.engine() else { return Vec::new() };
    let paths = ids
        .iter()
        .filter_map(|id| {
            let path = gio::File::for_uri(id).path()?;
            (gio::File::for_path(&path).uri() == id.as_str()).then_some(path)
        })
        .collect();
    engine.verify(paths).await
}

fn meta(path: &Path) -> Option<glib::Variant> {
    let id = gio::File::for_path(path).uri();
    let path = crate::portal::host_path(path);
    let name = path.file_name()?.to_string_lossy().into_owned();
    let dict = glib::VariantDict::new(None);
    dict.insert("id", id.as_str());
    dict.insert("name", name.as_str());
    dict.insert("description", folder_label(&path).as_str());
    let icon = thumbnail(&path).unwrap_or(path);
    let icon = gio::FileIcon::new(&gio::File::for_path(icon));
    dict.insert("gicon", IconExt::to_string(&icon).map(|s| s.to_string()).unwrap_or_default().as_str());
    Some(dict.end())
}

fn folder_label(path: &Path) -> String {
    let parent = path.parent().unwrap_or(path);
    match std::env::var_os("HOME").map(PathBuf::from) {
        Some(home) if parent.starts_with(&home) => {
            format!("~/{}", parent.strip_prefix(&home).unwrap_or(parent).display())
        }
        _ => parent.display().to_string(),
    }
}

/// the desktop's own thumbnail, if one exists (cheaper for the shell to load).
fn thumbnail(path: &Path) -> Option<PathBuf> {
    let name = format!("{}.png", rabisco_library::thumbnails::digest(path));
    let cache = rabisco_library::xdg::thumbnails_dir();
    ["large", "x-large", "normal"].iter().map(|f| cache.join(f).join(&name)).find(|p| p.is_file())
}
