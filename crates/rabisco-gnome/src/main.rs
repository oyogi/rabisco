#![allow(missing_debug_implementations, reason = "GObject subclass internals")]
#![allow(clippy::wildcard_imports, reason = "`use super::*` is the gtk-rs subclassing idiom")]

mod application;
mod canvas;
mod config;
#[cfg(feature = "screenshots")]
mod demo;
mod engine;
mod files;
mod portal;
mod preferences;
mod results;
mod search_provider;
mod welcome;
mod window;

use gettextrs::{LocaleCategory, bind_textdomain_codeset, bindtextdomain, setlocale, textdomain};
use gtk::prelude::*;
use gtk::{gio, glib};

fn main() -> std::process::ExitCode {
    // inference threads would each get their own glibc malloc arena, holding
    // ~60 mb of freed memory, and two arenas cost no measurable speed.
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: called first thing in main, before any other thread exists.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 2);
    }

    // `rabisco search …`, `rabisco index …`, `rabisco mcp`: the command line,
    // without a window or even a display
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if let Some(code) = rabisco_cli::dispatch_with_host_paths(&args, Some(engine::decode_with_gnome), portal::host_path)
    {
        return code;
    }

    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_env("RABISCO_LOG").unwrap_or_else(|_| "warn".into()))
        .init();

    // SAFETY: called first thing in main, before any other thread exists.
    unsafe { setlocale(LocaleCategory::LcAll, "") };
    bindtextdomain(config::GETTEXT_PACKAGE, config::LOCALEDIR).expect("valid locale directory");
    bind_textdomain_codeset(config::GETTEXT_PACKAGE, "UTF-8").expect("UTF-8 codeset");
    textdomain(config::GETTEXT_PACKAGE).expect("text domain");

    gio::resources_register_include!("rabisco.gresource").expect("bundled resources");
    glib::set_application_name("Rabisco");

    application::Application::new().run().into()
}
