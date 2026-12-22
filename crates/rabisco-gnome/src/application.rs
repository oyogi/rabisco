//! the application: windows, actions, files opened from gnome files, and the
//! gnome shell search provider.

use std::cell::OnceCell;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;
use gtk::{gio, glib};

use crate::config::{APP_ID, RESOURCES, VERSION};
use crate::engine::Engine;
use crate::welcome::Welcome;
use crate::window::Window;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Application {
        pub engine: OnceCell<Result<Engine, String>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Application {
        const NAME: &'static str = "RabiscoApplication";
        type Type = super::Application;
        type ParentType = adw::Application;
    }

    impl ObjectImpl for Application {}

    impl ApplicationImpl for Application {
        fn startup(&self) {
            self.parent_startup();
            let obj = self.obj();
            obj.setup_actions();
            crate::files::refresh();
            // searches from the shell keep the process alive only briefly
            obj.set_inactivity_timeout(60_000);
        }

        fn activate(&self) {
            self.parent_activate();
            let window = self.obj().main_window();
            #[cfg(feature = "screenshots")]
            crate::demo::start(&window);
            window.present();
            first_launch(&window);
        }

        fn shutdown(&self) {
            self.parent_shutdown();
            if let Some(Ok(engine)) = self.engine.get()
                && engine.is_indexing()
            {
                // the window leaves the screen now, not once everything is saved
                if let Some(display) = gtk::gdk::Display::default() {
                    display.flush();
                }
                self.obj().release_name();
                engine.close();
            }
        }

        /// folders set where to search, pictures start a "more like this" search.
        fn open(&self, files: &[gio::File], _hint: &str) {
            let window = self.obj().main_window();
            let paths: Vec<_> = files.iter().filter_map(gio::prelude::FileExt::path).collect();
            if let Some(dir) = paths.iter().find(|p| p.is_dir()) {
                window.set_scope(Some(dir.clone()));
            } else if let Some(picture) = paths.into_iter().next() {
                window.set_example(picture);
            }
            window.present();
        }

        fn dbus_register(&self, connection: &gio::DBusConnection, object_path: &str) -> Result<(), glib::Error> {
            self.parent_dbus_register(connection, object_path)?;
            crate::search_provider::register(connection, &self.obj())?;
            Ok(())
        }
    }

    impl GtkApplicationImpl for Application {}
    impl AdwApplicationImpl for Application {}

    fn first_launch(window: &Window) {
        let Some(settings) = crate::config::settings() else { return };
        if settings.boolean("show-welcome") && settings.set_boolean("show-welcome", false).is_ok() {
            Welcome::default().present(Some(window));
        }
    }
}

glib::wrapper! {
    pub struct Application(ObjectSubclass<imp::Application>)
        @extends gio::Application, gtk::Application, adw::Application,
        @implements gio::ActionGroup, gio::ActionMap;
}

impl Default for Application {
    fn default() -> Self {
        Self::new()
    }
}

impl Application {
    pub fn new() -> Self {
        glib::Object::builder()
            .property("application-id", APP_ID)
            .property("flags", gio::ApplicationFlags::HANDLES_OPEN)
            .property("resource-base-path", RESOURCES)
            .build()
    }

    /// opened on first use and shared by the windows and the shell.
    pub fn engine(&self) -> Result<Engine, String> {
        self.imp().engine.get_or_init(Engine::open).clone()
    }

    pub fn main_window(&self) -> Window {
        self.active_window().and_downcast().unwrap_or_else(|| Window::new(self))
    }

    /// opening the app again now starts a new one, while this one ends.
    fn release_name(&self) {
        let (bus, path) = ("org.freedesktop.DBus", "/org/freedesktop/DBus");
        if let Some(connection) = self.dbus_connection() {
            let name = (APP_ID,).to_variant();
            let (flags, cancel) = (gio::DBusCallFlags::NONE, gio::Cancellable::NONE);
            let _ = connection.call_sync(Some(bus), path, bus, "ReleaseName", Some(&name), None, flags, 1000, cancel);
        }
    }

    fn setup_actions(&self) {
        let quit = gio::ActionEntry::builder("quit")
            .activate(|app: &Self, _, _| {
                // a window that closes saves its size
                app.windows().iter().for_each(GtkWindowExt::close);
                app.quit();
            })
            .build();
        let about = gio::ActionEntry::builder("about")
            .activate(|app: &Self, _, _| {
                if !app.has_dialog() {
                    app.show_about();
                }
            })
            .build();
        let preferences = gio::ActionEntry::builder("preferences")
            .activate(|app: &Self, _, _| {
                if app.has_dialog() {
                    return;
                }
                let window = app.main_window();
                let pictures = app.engine().map_or(0, |e| e.count(None));
                crate::preferences::Preferences::new(&window, pictures).present(Some(&window));
            })
            .build();
        let shortcuts = gio::ActionEntry::builder("shortcuts")
            .activate(|app: &Self, _, _| {
                if app.has_dialog() {
                    return;
                }
                let builder = gtk::Builder::from_resource(&format!("{RESOURCES}/shortcuts-dialog.ui"));
                if let Some(dialog) = builder.object::<adw::ShortcutsDialog>("shortcuts_dialog") {
                    dialog.present(app.active_window().as_ref());
                }
            })
            .build();
        let welcome = gio::ActionEntry::builder("welcome")
            .activate(|app: &Self, _, _| {
                if !app.has_dialog() {
                    Welcome::default().present(app.active_window().as_ref());
                }
            })
            .build();
        self.add_action_entries([quit, about, preferences, shortcuts, welcome]);

        self.set_accels_for_action("app.quit", &["<Control>q"]);
        self.set_accels_for_action("app.preferences", &["<Control>comma"]);
        self.set_accels_for_action("app.shortcuts", &["<Control>question"]);
        self.set_accels_for_action("window.close", &["<Control>w"]);
        self.set_accels_for_action("win.undo", &["<Control>z"]);
        self.set_accels_for_action("win.redo", &["<Control><Shift>z", "<Control>y"]);
        self.set_accels_for_action("win.clear", &["<Control>Delete"]);
        self.set_accels_for_action("win.focus-description", &["<Control>f"]);
        self.set_accels_for_action("win.open-picture", &["<Control>o"]);
        self.set_accels_for_action("win.paste-picture", &["<Control>v"]);
    }

    /// one dialog at a time: a shortcut pressed twice must not stack a second copy.
    fn has_dialog(&self) -> bool {
        self.active_window().and_downcast::<adw::ApplicationWindow>().is_some_and(|w| w.visible_dialog().is_some())
    }

    fn show_about(&self) {
        let about = adw::AboutDialog::builder()
            .application_name("Rabisco")
            .application_icon(APP_ID)
            .developer_name("Yogi Nam")
            .version(VERSION)
            .comments(gettext("Find pictures by sketching what you remember."))
            .website("https://github.com/oyogi/rabisco")
            .issue_url("https://github.com/oyogi/rabisco/issues")
            .license_type(gtk::License::MitX11)
            .translator_credits(gettext("translator-credits"))
            .build();
        about.add_css_class("rabisco-about");
        // the dialog shows a section's own text only for custom licences, so the
        // note on what was changed goes under the copyright line
        let changes =
            gettext("Image and text encoder (ViT-B/32, 256 px), quantised to 8-bit weights and a 6-bit token table.");
        about.add_legal_section(
            "SigLIP 2",
            Some(&format!("© Google\n{}", glib::markup_escape_text(&changes))),
            gtk::License::Apache20,
            None,
        );
        about.add_acknowledgement_section(
            Some(&gettext("Data")),
            &[
                "The Sketchy Database (Sangkloy et al., 2016) https://doi.org/10.1145/2897824.2925954",
                "Quick, Draw! (Google, CC BY 4.0) https://quickdraw.withgoogle.com/data",
            ],
        );
        about.present(self.active_window().as_ref());
    }
}
