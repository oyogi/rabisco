//! The main window: paper on one side, live results on the other.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::{gettext, ngettext};
use gtk::{gdk, gio, glib};
use rabisco_core::RgbImage;
use rabisco_library::Request;

use crate::canvas::{INK, SketchCanvas, Tool};
use crate::engine::{Engine, Indexing, on_events};
use crate::results::{self, ResultObject, Thumbnails};

/// Results shown per search.
const RESULTS: usize = 120;
/// Quiet time after the last stroke or keystroke before searching.
const DEBOUNCE: Duration = Duration::from_millis(120);
/// Idle time after which the encoder's memory is given back.
const UNLOAD_AFTER: Duration = Duration::from_secs(90);

/// The palette: GNOME's colours plus ink.
const PALETTE: [(&str, [u8; 3]); 9] = [
    ("ink", INK),
    ("blue", [0x35, 0x84, 0xe4]),
    ("green", [0x33, 0xd1, 0x7a]),
    ("yellow", [0xf6, 0xd3, 0x2d]),
    ("orange", [0xff, 0x78, 0x00]),
    ("red", [0xe0, 0x1b, 0x24]),
    ("purple", [0x91, 0x41, 0xac]),
    ("brown", [0x98, 0x6a, 0x44]),
    ("white", [0xff, 0xff, 0xff]),
];

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/io/github/oyogi/Rabisco/window.ui")]
    pub struct Window {
        #[template_child]
        pub toasts: TemplateChild<adw::ToastOverlay>,
        #[template_child]
        pub scope_popover: TemplateChild<gtk::Popover>,
        #[template_child]
        pub scope_list: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub scope_content: TemplateChild<adw::ButtonContent>,
        #[template_child]
        pub title_widget: TemplateChild<adw::WindowTitle>,
        #[template_child]
        pub progress_revealer: TemplateChild<gtk::Revealer>,
        #[template_child]
        pub progress: TemplateChild<gtk::ProgressBar>,
        #[template_child]
        pub canvas: TemplateChild<SketchCanvas>,
        #[template_child]
        pub palette: TemplateChild<gtk::Box>,
        #[template_child]
        pub compact_palette: TemplateChild<gtk::Box>,
        #[template_child]
        pub description: TemplateChild<gtk::SearchEntry>,
        #[template_child]
        pub example_revealer: TemplateChild<gtk::Revealer>,
        #[template_child]
        pub example_picture: TemplateChild<gtk::Picture>,
        #[template_child]
        pub example_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub results_stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub grid: TemplateChild<gtk::GridView>,
        #[template_child]
        pub error_page: TemplateChild<adw::StatusPage>,

        pub engine: RefCell<Option<Engine>>,
        pub results: RefCell<Option<gio::ListStore>>,
        pub thumbnails: Rc<Thumbnails>,
        pub scope: RefCell<Option<PathBuf>>,
        pub example: RefCell<Option<(PathBuf, RgbImage)>>,
        pub debounce: RefCell<Option<glib::SourceId>>,
        pub unload: RefCell<Option<glib::SourceId>>,
        pub generation: Cell<u64>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Window {
        const NAME: &'static str = "RabiscoWindow";
        type Type = super::Window;
        type ParentType = adw::ApplicationWindow;

        fn class_init(klass: &mut Self::Class) {
            SketchCanvas::ensure_type();
            klass.bind_template();
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for Window {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.setup_actions();
            obj.setup_palette();
            obj.setup_input();
            obj.restore_size();
        }
    }

    impl WidgetImpl for Window {}

    impl WindowImpl for Window {
        fn close_request(&self) -> glib::Propagation {
            self.obj().save_size();
            self.parent_close_request()
        }
    }

    impl ApplicationWindowImpl for Window {}
    impl AdwApplicationWindowImpl for Window {}
}

glib::wrapper! {
    pub struct Window(ObjectSubclass<imp::Window>)
        @extends gtk::Widget, gtk::Window, gtk::ApplicationWindow, adw::ApplicationWindow,
        @implements gio::ActionGroup, gio::ActionMap, gtk::Accessible, gtk::Buildable,
                    gtk::ConstraintTarget, gtk::Native, gtk::Root, gtk::ShortcutManager;
}

impl Window {
    pub fn new(app: &crate::application::Application) -> Self {
        let win: Self = glib::Object::builder().property("application", app).build();
        match app.engine() {
            Ok(engine) => win.attach(&engine),
            Err(e) => win.show_error(&e),
        }
        win
    }

    fn engine(&self) -> Option<Engine> {
        self.imp().engine.borrow().clone()
    }

    fn attach(&self, engine: &Engine) {
        let imp = self.imp();
        let store = gio::ListStore::new::<ResultObject>();
        imp.grid.set_model(Some(&gtk::NoSelection::new(Some(store.clone()))));
        imp.grid.set_factory(Some(&results::factory(engine.clone(), imp.thumbnails.clone())));
        imp.grid.connect_activate(glib::clone!(
            #[weak(rename_to = win)]
            self,
            move |_, position| {
                if let Some(result) = win.result_at(position) {
                    win.open_uri(&result.uri());
                }
            }
        ));
        imp.results.replace(Some(store));
        imp.description.set_sensitive(engine.has_text());
        imp.engine.replace(Some(engine.clone()));
        self.rebuild_scope_list();
        if engine.is_empty_library() {
            imp.results_stack.set_visible_child_name("first-run");
        }
        self.refresh_index();
    }

    fn result_at(&self, position: u32) -> Option<ResultObject> {
        self.imp().results.borrow().as_ref()?.item(position).and_downcast()
    }

    // ----- actions -----------------------------------------------------------

    fn setup_actions(&self) {
        let canvas = self.imp().canvas.get();
        let tool = gio::ActionEntry::builder("tool")
            .parameter_type(Some(glib::VariantTy::STRING))
            .state("pen".to_variant())
            .activate(glib::clone!(
                #[weak]
                canvas,
                move |_: &Self, action, value| {
                    let Some(name) = value.and_then(glib::Variant::get::<String>) else { return };
                    canvas.set_tool(match name.as_str() {
                        "brush" => Tool::Brush,
                        "eraser" => Tool::Eraser,
                        _ => Tool::Pen,
                    });
                    action.set_state(&name.to_variant());
                }
            ))
            .build();
        let color = gio::ActionEntry::builder("color")
            .parameter_type(Some(glib::VariantTy::STRING))
            .state("ink".to_variant())
            .activate(glib::clone!(
                #[weak]
                canvas,
                move |win: &Self, action, value| {
                    let Some(name) = value.and_then(glib::Variant::get::<String>) else { return };
                    if let Some((_, rgb)) = PALETTE.iter().find(|(n, _)| *n == name) {
                        canvas.set_color(*rgb);
                        action.set_state(&name.to_variant());
                        // Picking a colour while erasing means "draw again".
                        if win.action_state("tool").and_then(|s| s.get::<String>()).as_deref() == Some("eraser") {
                            gio::prelude::ActionGroupExt::activate_action(win, "tool", Some(&"pen".to_variant()));
                        }
                    }
                }
            ))
            .build();
        let simple =
            |name: &str, f: fn(&Self)| gio::ActionEntry::builder(name).activate(move |win: &Self, _, _| f(win)).build();
        let with_uri = |name: &str, f: fn(&Self, &str)| {
            gio::ActionEntry::builder(name)
                .parameter_type(Some(glib::VariantTy::STRING))
                .activate(move |win: &Self, _, value| {
                    if let Some(uri) = value.and_then(glib::Variant::get::<String>) {
                        f(win, &uri);
                    }
                })
                .build()
        };
        self.add_action_entries([
            tool,
            color,
            simple("undo", |w| w.imp().canvas.undo()),
            simple("redo", |w| w.imp().canvas.redo()),
            simple("clear", |w| w.imp().canvas.clear()),
            simple("clear-example", Self::clear_example),
            simple("choose-scope", Self::choose_scope),
            simple("focus-description", |w| {
                w.imp().description.grab_focus();
            }),
            gio::ActionEntry::builder("set-scope")
                .parameter_type(Some(glib::VariantTy::STRING))
                .activate(|win: &Self, _, value| {
                    let path = value.and_then(glib::Variant::get::<String>).unwrap_or_default();
                    win.set_scope((!path.is_empty()).then(|| PathBuf::from(path)));
                })
                .build(),
            with_uri("open-result", Self::open_uri),
            with_uri("show-result", |w, uri| {
                let launcher = gtk::FileLauncher::new(Some(&gio::File::for_uri(uri)));
                launcher.open_containing_folder(Some(w), gio::Cancellable::NONE, |_| {});
            }),
            with_uri("copy-result", |w, uri| {
                let files = gdk::FileList::from_array(&[gio::File::for_uri(uri)]);
                w.clipboard().set_content(Some(&gdk::ContentProvider::for_value(&files.to_value()))).ok();
                w.toast(&gettext("Copied"));
            }),
            with_uri("similar-result", |w, uri| {
                if let Some(path) = gio::File::for_uri(uri).path() {
                    w.set_example(path);
                }
            }),
        ]);
        self.update_history_actions();
    }

    fn update_history_actions(&self) {
        let canvas = &self.imp().canvas;
        let enable = |name: &str, on: bool| {
            if let Some(a) = self.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                a.set_enabled(on);
            }
        };
        enable("undo", canvas.can_undo());
        enable("redo", canvas.can_redo());
        enable("clear", !canvas.is_blank());
    }

    fn setup_palette(&self) {
        // The same swatches inline (wide windows) and in a popover (narrow ones).
        for palette in [&*self.imp().palette, &*self.imp().compact_palette] {
            Self::fill_palette(palette);
        }
    }

    fn fill_palette(palette: &gtk::Box) {
        for (name, _) in PALETTE {
            let swatch = gtk::ToggleButton::builder()
                .action_name("win.color")
                .action_target(&name.to_variant())
                .css_classes(["swatch", name])
                .valign(gtk::Align::Center)
                .tooltip_text(match name {
                    "ink" => gettext("Ink"),
                    "blue" => gettext("Blue"),
                    "green" => gettext("Green"),
                    "yellow" => gettext("Yellow"),
                    "orange" => gettext("Orange"),
                    "red" => gettext("Red"),
                    "purple" => gettext("Purple"),
                    "brown" => gettext("Brown"),
                    _ => gettext("White"),
                })
                .build();
            palette.append(&swatch);
        }
    }

    fn setup_input(&self) {
        let imp = self.imp();
        imp.canvas.connect_changed(glib::clone!(
            #[weak(rename_to = win)]
            self,
            move |_| {
                win.update_history_actions();
                win.schedule_search();
            }
        ));
        imp.description.connect_search_changed(glib::clone!(
            #[weak(rename_to = win)]
            self,
            move |_| win.schedule_search()
        ));

        // Single-key tool shortcuts, unless the user is typing.
        let keys = gtk::EventControllerKey::new();
        keys.connect_key_pressed(glib::clone!(
            #[weak(rename_to = win)]
            self,
            #[upgrade_or]
            glib::Propagation::Proceed,
            move |_, key, _, modifiers| {
                if !modifiers.is_empty() || GtkWindowExt::focus(&win).is_some_and(|f| f.is::<gtk::Text>()) {
                    return glib::Propagation::Proceed;
                }
                let tool = match key.to_unicode() {
                    Some('p') => "pen",
                    Some('b') => "brush",
                    Some('e') => "eraser",
                    _ => return glib::Propagation::Proceed,
                };
                gio::prelude::ActionGroupExt::activate_action(&win, "tool", Some(&tool.to_variant()));
                glib::Propagation::Stop
            }
        ));
        self.add_controller(keys);
    }

    // ----- searching ---------------------------------------------------------

    fn schedule_search(&self) {
        let imp = self.imp();
        if let Some(id) = imp.debounce.take() {
            id.remove();
        }
        let id = glib::timeout_add_local_once(
            DEBOUNCE,
            glib::clone!(
                #[weak(rename_to = win)]
                self,
                move || {
                    win.imp().debounce.take();
                    win.search();
                }
            ),
        );
        imp.debounce.replace(Some(id));
    }

    fn search(&self) {
        let imp = self.imp();
        let Some(engine) = self.engine() else { return };
        let text = imp.description.text().trim().to_owned();
        let request = Request {
            sketch: imp.canvas.render(),
            example: imp.example.borrow().as_ref().map(|(_, image)| image.clone()),
            text: (!text.is_empty()).then_some(text),
            scope: imp.scope.borrow().clone(),
            ..Request::default()
        };
        // Newer searches supersede older ones still running.
        let generation = imp.generation.get() + 1;
        imp.generation.set(generation);
        if request.sketch.is_none() && request.example.is_none() && request.text.is_none() {
            imp.results_stack.set_visible_child_name(if engine.is_empty_library() { "first-run" } else { "hint" });
            return;
        }
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = win)]
            self,
            async move {
                let found = engine.search(request, RESULTS).await;
                if win.imp().generation.get() != generation {
                    return;
                }
                match found {
                    Ok(found) => win.show_results(found.into_iter().map(|f| f.path).collect()),
                    Err(e) => win.show_error(&e),
                }
                win.schedule_unload();
            }
        ));
    }

    fn show_results(&self, paths: Vec<PathBuf>) {
        let imp = self.imp();
        let Some(store) = imp.results.borrow().clone() else { return };
        let items: Vec<ResultObject> = paths.into_iter().map(ResultObject::new).collect();
        store.splice(0, store.n_items(), &items);
        let page = if !items.is_empty() {
            "results"
        } else if self.engine().is_some_and(|e| e.is_empty_library()) {
            "first-run"
        } else {
            "empty"
        };
        imp.results_stack.set_visible_child_name(page);
        if !items.is_empty() {
            imp.grid.scroll_to(0, gtk::ListScrollFlags::NONE, None);
        }
    }

    fn show_error(&self, message: &str) {
        let imp = self.imp();
        imp.error_page.set_description(Some(message));
        imp.results_stack.set_visible_child_name("error");
    }

    /// Gives the encoder's memory back after a quiet period.
    fn schedule_unload(&self) {
        let imp = self.imp();
        if let Some(id) = imp.unload.take() {
            id.remove();
        }
        let id = glib::timeout_add_local_once(
            UNLOAD_AFTER,
            glib::clone!(
                #[weak(rename_to = win)]
                self,
                move || {
                    win.imp().unload.take();
                    if let Some(engine) = win.engine() {
                        engine.unload();
                    }
                }
            ),
        );
        imp.unload.replace(Some(id));
    }

    fn open_uri(&self, uri: &str) {
        gtk::FileLauncher::new(Some(&gio::File::for_uri(uri))).launch(Some(self), gio::Cancellable::NONE, |_| {});
    }

    fn toast(&self, message: &str) {
        self.imp().toasts.add_toast(adw::Toast::new(message));
    }

    /// Replaces the drawing (used for scripted screenshots).
    #[cfg_attr(not(feature = "screenshots"), allow(dead_code))]
    pub fn load_sketch(&self, sketch: rabisco_core::Sketch) {
        self.imp().canvas.load(sketch.strokes);
    }

    #[cfg_attr(not(feature = "screenshots"), allow(dead_code))]
    pub fn set_description(&self, text: &str) {
        self.imp().description.set_text(text);
    }

    // ----- example pictures ("more like this") -------------------------------

    pub fn set_example(&self, path: PathBuf) {
        let Some(engine) = self.engine() else { return };
        let unreadable = gettext("This picture cannot be opened");
        let similar = gettext("Similar to %s");
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = win)]
            self,
            async move {
                let Some(image) = engine.preview(path.clone()).await else {
                    win.toast(&unreadable);
                    return;
                };
                let imp = win.imp();
                imp.example_picture.set_paintable(Some(&results::texture(&image)));
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                imp.example_label.set_label(&similar.replace("%s", &name));
                imp.example.replace(Some((path, image)));
                imp.example_revealer.set_reveal_child(true);
                win.search();
            }
        ));
    }

    fn clear_example(&self) {
        let imp = self.imp();
        imp.example.take();
        imp.example_revealer.set_reveal_child(false);
        self.search();
    }

    // ----- scope -------------------------------------------------------------

    pub fn set_scope(&self, scope: Option<PathBuf>) {
        let imp = self.imp();
        let label = scope
            .as_ref()
            .and_then(|p| p.file_name())
            .map_or_else(|| gettext("All Folders"), |n| n.to_string_lossy().into_owned());
        imp.scope_content.set_label(&label);
        imp.scope.replace(scope.clone());
        imp.scope_popover.popdown();
        self.rebuild_scope_list();
        // A folder outside the indexed ones gets indexed on the spot.
        if let Some(dir) = scope
            && !Engine::covers(&crate::config::folders(), &dir)
        {
            self.refresh_index();
        }
        self.search();
    }

    fn rebuild_scope_list(&self) {
        let imp = self.imp();
        let list = &imp.scope_list;
        list.remove_all();
        let current = imp.scope.borrow().clone();
        let mut entries: Vec<Option<PathBuf>> = vec![None];
        entries.extend(crate::config::folders().into_iter().map(Some));
        if let Some(c) = &current
            && !entries.contains(&Some(c.clone()))
        {
            entries.push(Some(c.clone()));
        }
        for entry in entries {
            let title = entry
                .as_ref()
                .and_then(|p| p.file_name())
                .map_or_else(|| gettext("All Folders"), |n| n.to_string_lossy().into_owned());
            let row = adw::ActionRow::builder().title(glib::markup_escape_text(&title)).activatable(true).build();
            if let Some(p) = &entry {
                row.set_subtitle(&glib::markup_escape_text(&p.display().to_string()));
            }
            if entry == current {
                row.add_suffix(&gtk::Image::from_icon_name("object-select-symbolic"));
            }
            row.set_action_name(Some("win.set-scope"));
            let target = entry.map(|p| p.display().to_string()).unwrap_or_default();
            row.set_action_target_value(Some(&target.to_variant()));
            list.append(&row);
        }
    }

    fn choose_scope(&self) {
        let dialog = gtk::FileDialog::builder().title(gettext("Search in Folder")).modal(true).build();
        dialog.select_folder(
            Some(self),
            gio::Cancellable::NONE,
            glib::clone!(
                #[weak(rename_to = win)]
                self,
                move |result| {
                    if let Some(path) = result.ok().and_then(|f| f.path()) {
                        win.set_scope(Some(path));
                    }
                }
            ),
        );
    }

    // ----- indexing ----------------------------------------------------------

    /// Updates the index with the configured folders (and the current scope).
    pub fn refresh_index(&self) {
        let Some(engine) = self.engine() else { return };
        let mut roots = crate::config::folders();
        if let Some(scope) = self.imp().scope.borrow().clone()
            && !Engine::covers(&roots, &scope)
        {
            roots.push(scope);
        }
        let Some(events) = engine.refresh(roots) else { return };
        let first_run = engine.is_empty_library();
        on_events(
            events,
            glib::clone!(
                #[weak(rename_to = win)]
                self,
                move |event| win.on_indexing(event, first_run)
            ),
        );
    }

    fn on_indexing(&self, event: Indexing, first_run: bool) {
        let imp = self.imp();
        match event {
            Indexing::Progress(p) if p.total > 0 => {
                imp.progress_revealer.set_reveal_child(true);
                imp.progress.set_fraction(p.done as f64 / p.total as f64);
                let text = ngettext("Indexing %d new picture…", "Indexing %d new pictures…", p.total as u32)
                    .replace("%d", &p.total.to_string());
                imp.title_widget.set_subtitle(&text);
            }
            Indexing::Progress(_) => {}
            Indexing::Done(result) => {
                imp.progress_revealer.set_reveal_child(false);
                imp.title_widget.set_subtitle("");
                match result {
                    Ok(stats) if first_run || stats.described > 0 => {
                        let n = self.engine().map_or(0, |e| e.len());
                        let text = ngettext("%d picture ready to search", "%d pictures ready to search", n as u32)
                            .replace("%d", &n.to_string());
                        self.toast(&text);
                        self.search();
                    }
                    Ok(_) => {}
                    Err(e) => self.toast(&gettext("Indexing failed: %s").replace("%s", &e)),
                }
            }
        }
    }

    // ----- window state ------------------------------------------------------

    fn restore_size(&self) {
        let Some(settings) = crate::config::settings() else { return };
        self.set_default_size(settings.int("window-width"), settings.int("window-height"));
        if settings.boolean("window-maximized") {
            self.maximize();
        }
    }

    fn save_size(&self) {
        let Some(settings) = crate::config::settings() else { return };
        let (w, h) = self.default_size();
        let _ = settings.set_int("window-width", w);
        let _ = settings.set_int("window-height", h);
        let _ = settings.set_boolean("window-maximized", self.is_maximized());
    }
}
