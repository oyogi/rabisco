//! the main window: the query (a sketch or a picture) on one side, live results on the other.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::{gettext, ngettext};
use gtk::{gdk, gio, glib};
use rabisco_core::{RgbImage, RgbaImage};
use rabisco_library::{Found, Request};

use crate::canvas::{INK, SketchCanvas, Tool};
use crate::engine::{Engine, Indexing, on_events};
use crate::results::{self, ResultObject, Thumbnails};

const RESULTS: usize = rabisco_library::WINDOW_RESULTS;
/// quiet time after the last stroke or keystroke before searching.
const DEBOUNCE: Duration = Duration::from_millis(120);
/// characters the description takes: the encoder reads about 60 words.
const LONGEST_TEXT: i32 = 500;

/// At most one window search runs at a time. Changes invalidate its results
/// immediately, but queue a replacement only once the input settles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum SearchState {
    #[default]
    Idle,
    Running,
    Stale,
    Queued,
}

impl SearchState {
    fn invalidate(&mut self) {
        if *self != Self::Idle {
            *self = Self::Stale;
        }
    }

    fn start(&mut self) -> bool {
        let ready = *self == Self::Idle;
        *self = if ready { Self::Running } else { Self::Queued };
        ready
    }
}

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

/// gnome's palette, lightest to darkest, behind the colourful swatch.
const SHADES: [(&str, [&str; 5]); 9] = [
    ("blue", ["99c1f1", "62a0ea", "3584e4", "1c71d8", "1a5fb4"]),
    ("green", ["8ff0a4", "57e389", "33d17a", "2ec27e", "26a269"]),
    ("yellow", ["f9f06b", "f8e45c", "f6d32d", "f5c211", "e5a50a"]),
    ("orange", ["ffbe6f", "ffa348", "ff7800", "e66100", "c64600"]),
    ("red", ["f66151", "ed333b", "e01b24", "c01c28", "a51d2d"]),
    ("purple", ["dc8add", "c061cb", "9141ac", "813d9c", "613583"]),
    ("brown", ["cdab8f", "b5835a", "986a44", "865e3c", "63452c"]),
    ("light", ["ffffff", "f6f5f4", "deddda", "c0bfbc", "9a9996"]),
    ("dark", ["77767b", "5e5c64", "3d3846", "241f31", "000000"]),
];

fn hex_rgb(hex: &str) -> [u8; 3] {
    let channel = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0);
    [channel(0), channel(2), channel(4)]
}

fn hue_name(hue: &str) -> String {
    match hue {
        "blue" => gettext("Blue"),
        "green" => gettext("Green"),
        "yellow" => gettext("Yellow"),
        "orange" => gettext("Orange"),
        "red" => gettext("Red"),
        "purple" => gettext("Purple"),
        "brown" => gettext("Brown"),
        "light" => gettext("Light Grey"),
        _ => gettext("Dark Grey"),
    }
}

/// the picture a "more like this" search starts from.
pub struct Example {
    path: Option<PathBuf>,
    image: RgbImage,
}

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
        pub query_stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub canvas: TemplateChild<SketchCanvas>,
        #[template_child]
        pub palette: TemplateChild<gtk::Box>,
        #[template_child]
        pub compact_palette: TemplateChild<gtk::Box>,
        #[template_child]
        pub example_frame: TemplateChild<gtk::AspectFrame>,
        #[template_child]
        pub example_picture: TemplateChild<gtk::Picture>,
        #[template_child]
        pub example_label: TemplateChild<gtk::Label>,
        #[template_child]
        pub description: TemplateChild<gtk::SearchEntry>,
        #[template_child]
        pub results_stack: TemplateChild<gtk::Stack>,
        #[template_child]
        pub grid: TemplateChild<gtk::GridView>,
        #[template_child]
        pub error_page: TemplateChild<adw::StatusPage>,
        #[template_child]
        pub drop_revealer: TemplateChild<gtk::Revealer>,

        pub engine: RefCell<Option<Engine>>,
        pub results: RefCell<Option<gio::ListStore>>,
        pub thumbnails: Rc<Thumbnails>,
        pub scope: RefCell<Option<PathBuf>>,
        pub example: RefCell<Option<Example>>,
        pub debounce: RefCell<Option<glib::SourceId>>,
        pub(super) search: RefCell<SearchState>,
        /// the query changed since results were last shown.
        pub new_query: Cell<bool>,
        pub example_generation: Cell<u64>,
        pub indexed_at: Cell<Option<Instant>>,
        pub custom_color: Cell<Option<[u8; 3]>>,
        pub custom_css: gtk::CssProvider,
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
            gtk::style_context_add_provider_for_display(
                &WidgetExt::display(&*obj),
                &self.custom_css,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
            );
            obj.setup_input();
            obj.setup_drop();
            obj.restore_size();
            // pictures added while rabisco was in the background are picked up
            // when the window is used again
            obj.connect_is_active_notify(|win| {
                let stale = win.imp().indexed_at.get().is_some_and(|t| t.elapsed() > STALE_AFTER);
                if win.is_active() && stale && win.engine().is_some_and(|e| !e.is_indexing()) {
                    win.refresh_index();
                }
            });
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
        results::install_keyboard_menu(&imp.grid);
        imp.grid.connect_activate(glib::clone!(
            #[weak(rename_to = win)]
            self,
            move |_, position| {
                if let Some(result) = win.result_at(position) {
                    win.launch(&result.uri(), false);
                }
            }
        ));
        imp.results.replace(Some(store));
        imp.description.set_sensitive(engine.has_text());
        imp.engine.replace(Some(engine.clone()));
        on_events(
            engine.events(),
            glib::clone!(
                #[weak(rename_to = win)]
                self,
                move |event| win.on_indexing(event)
            ),
        );
        self.refresh_index();
    }

    fn result_at(&self, position: u32) -> Option<ResultObject> {
        self.imp().results.borrow().as_ref()?.item(position).and_downcast()
    }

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
                    if name == "custom" {
                        win.choose_color();
                    } else if let Some((_, rgb)) = PALETTE.iter().find(|(n, _)| *n == name) {
                        canvas.set_color(*rgb);
                        action.set_state(&name.to_variant());
                        win.draw_again();
                        win.close_palette();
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
            // in the description field these keys edit the text, not the drawing
            simple("undo", |w| match w.focused_text() {
                Some(text) => {
                    let _ = text.activate_action("text.undo", None);
                }
                None => w.imp().canvas.undo(),
            }),
            simple("redo", |w| match w.focused_text() {
                Some(text) => {
                    let _ = text.activate_action("text.redo", None);
                }
                None => w.imp().canvas.redo(),
            }),
            simple("clear", |w| match w.focused_text() {
                Some(text) => text.emit_by_name::<()>("delete-from-cursor", &[&gtk::DeleteType::WordEnds, &1i32]),
                None => w.imp().canvas.clear(),
            }),
            simple("add-folder", |w| w.add_folder(|| {})),
            simple("open-picture", Self::open_picture),
            simple("paste-picture", Self::paste_picture),
            simple("clear-example", Self::clear_example),
            simple("choose-scope", Self::choose_scope),
            simple("focus-description", |w| {
                w.imp().description.grab_focus();
            }),
            gio::ActionEntry::builder("set-scope")
                .parameter_type(Some(glib::VariantTy::STRING))
                .activate(|win: &Self, _, value| {
                    let Some(target) = value.and_then(glib::Variant::str) else { return };
                    if target.is_empty() {
                        win.set_scope(None);
                    } else if let Some(path) = crate::config::decode_folder(target) {
                        win.set_scope(Some(path));
                    }
                })
                .build(),
            with_uri("open-result", |w, uri| w.launch(uri, false)),
            with_uri("show-result", |w, uri| w.launch(uri, true)),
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
        // a picture hides the drawing, which nothing may change unseen
        let drawing = self.imp().example.borrow().is_none();
        let enable = |name: &str, on: bool| {
            if let Some(a) = self.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                a.set_enabled(on && drawing);
            }
        };
        enable("undo", canvas.can_undo());
        enable("redo", canvas.can_redo());
        enable("clear", !canvas.is_blank());
    }

    fn setup_palette(&self) {
        // the same swatches inline on wide paper, in a popover on narrow paper
        for palette in [&*self.imp().palette, &*self.imp().compact_palette] {
            Self::fill_palette(palette);
        }
    }

    /// picking a colour while erasing means "draw again".
    fn draw_again(&self) {
        if self.action_state("tool").and_then(|s| s.get::<String>()).as_deref() == Some("eraser") {
            gio::prelude::ActionGroupExt::activate_action(self, "tool", Some(&"pen".to_variant()));
        }
    }

    /// the rest of gnome's palette, five shades of each colour, in a popover on
    /// the colourful swatch: no window to place or resize.
    fn choose_color(&self) {
        let imp = self.imp();
        // the swatch that was clicked: the inline palette or the one in its popover
        let palette = if imp.palette.is_mapped() { &imp.palette } else { &imp.compact_palette };
        let Some(anchor) = palette.last_child() else { return };
        // the toggle shows the action's state, not the click, until a colour is chosen
        self.update_color_state();

        let grid = gtk::Grid::builder().row_spacing(2).column_spacing(2).build();
        // up over the paper, like the toolbar it comes from
        let popover = gtk::Popover::builder().child(&grid).position(gtk::PositionType::Top).build();
        for (column, (hue, shades)) in SHADES.iter().enumerate() {
            let name = hue_name(hue);
            for (row, hex) in shades.iter().enumerate() {
                let label = format!("{name} {}", row + 1);
                let swatch =
                    gtk::Button::builder().css_classes(["swatch", &format!("c{hex}")]).tooltip_text(&label).build();
                swatch.update_property(&[gtk::accessible::Property::Label(&label)]);
                let rgb = hex_rgb(hex);
                swatch.connect_clicked(glib::clone!(
                    #[weak(rename_to = win)]
                    self,
                    #[weak]
                    popover,
                    move |_| {
                        win.set_custom_color(rgb);
                        popover.popdown();
                    }
                ));
                grid.attach(&swatch, column as i32, row as i32, 1, 1);
            }
        }
        popover.set_parent(&anchor);
        popover.connect_closed(|popover| {
            // a fresh popover each time, so this one goes once closed
            let popover = popover.clone();
            glib::idle_add_local_once(move || popover.unparent());
        });
        popover.popup();
    }

    fn set_custom_color(&self, rgb: [u8; 3]) {
        let imp = self.imp();
        imp.custom_color.set(Some(rgb));
        let [r, g, b] = rgb;
        imp.custom_css.load_from_string(&format!(".swatch.custom {{ background: rgb({r}, {g}, {b}); }}"));
        imp.canvas.set_color(rgb);
        if let Some(action) = self.lookup_action("color").and_downcast::<gio::SimpleAction>() {
            action.set_state(&"custom".to_variant());
        }
        self.draw_again();
        self.close_palette();
    }

    /// once a colour is picked, the narrow paper's palette makes way for drawing.
    fn close_palette(&self) {
        if let Some(popover) =
            self.imp().compact_palette.ancestor(gtk::Popover::static_type()).and_downcast::<gtk::Popover>()
        {
            popover.popdown();
        }
    }

    /// re-applies the action state to the toggles after a click that only opened the dialog.
    fn update_color_state(&self) {
        if let Some(action) = self.lookup_action("color").and_downcast::<gio::SimpleAction>()
            && let Some(state) = action.state()
        {
            action.set_state(&state);
        }
    }

    fn fill_palette(palette: &gtk::Box) {
        for (name, _) in PALETTE {
            let label = match name {
                "ink" => gettext("Ink"),
                "blue" => gettext("Blue"),
                "green" => gettext("Green"),
                "yellow" => gettext("Yellow"),
                "orange" => gettext("Orange"),
                "red" => gettext("Red"),
                "purple" => gettext("Purple"),
                "brown" => gettext("Brown"),
                _ => gettext("White"),
            };
            let swatch = gtk::ToggleButton::builder()
                .action_name("win.color")
                .action_target(&name.to_variant())
                .css_classes(["swatch", name])
                .valign(gtk::Align::Center)
                .tooltip_text(&label)
                .build();
            swatch.update_property(&[gtk::accessible::Property::Label(&label)]);
            palette.append(&swatch);
        }
        let label = gettext("More Colours");
        let custom = gtk::ToggleButton::builder()
            .action_name("win.color")
            .action_target(&"custom".to_variant())
            .css_classes(["swatch", "custom"])
            .valign(gtk::Align::Center)
            .tooltip_text(&label)
            .build();
        custom.update_property(&[gtk::accessible::Property::Label(&label)]);
        palette.append(&custom);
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
        if let Some(text) = imp.description.delegate().and_downcast::<gtk::Text>() {
            text.set_max_length(LONGEST_TEXT);
        }
        // SearchEntry's search-changed signal adds a second delay.
        imp.description.connect_changed(glib::clone!(
            #[weak(rename_to = win)]
            self,
            move |_| win.schedule_search()
        ));

        // single-key tools, unless the user is typing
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

    /// pictures dropped anywhere on the window start a "more like this" search.
    fn setup_drop(&self) {
        let drop = gtk::DropTarget::new(glib::Type::INVALID, gdk::DragAction::COPY);
        drop.set_types(&[gdk::FileList::static_type(), gdk::Texture::static_type()]);
        drop.connect_enter(glib::clone!(
            #[weak(rename_to = win)]
            self,
            #[upgrade_or]
            gdk::DragAction::empty(),
            move |_, _, _| {
                win.imp().drop_revealer.set_reveal_child(true);
                gdk::DragAction::COPY
            }
        ));
        drop.connect_leave(glib::clone!(
            #[weak(rename_to = win)]
            self,
            move |_| win.imp().drop_revealer.set_reveal_child(false)
        ));
        drop.connect_drop(glib::clone!(
            #[weak(rename_to = win)]
            self,
            #[upgrade_or]
            false,
            move |_, value, _, _| {
                win.imp().drop_revealer.set_reveal_child(false);
                if let Ok(list) = value.get::<gdk::FileList>()
                    && let Some(path) = list.files().iter().find_map(gio::prelude::FileExt::path)
                {
                    win.set_example(path);
                    return true;
                }
                if let Ok(texture) = value.get::<gdk::Texture>() {
                    win.set_example_texture(texture);
                    return true;
                }
                false
            }
        ));
        self.add_controller(drop);
    }

    fn schedule_search(&self) {
        let imp = self.imp();
        imp.new_query.set(true);
        imp.search.borrow_mut().invalidate();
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

    /// searches for something else, so the results start from the top.
    fn search_anew(&self) {
        self.imp().new_query.set(true);
        self.search();
    }

    fn search(&self) {
        let imp = self.imp();
        if let Some(id) = imp.debounce.take() {
            id.remove();
        }
        let Some(engine) = self.engine() else { return };
        let text = imp.description.text().trim().to_owned();
        let has_text = rabisco_library::has_text_terms(&text);
        if !has_text && imp.example.borrow().is_none() && imp.canvas.is_blank() {
            imp.search.borrow_mut().invalidate();
            if let Some(store) = imp.results.borrow().as_ref() {
                store.remove_all();
            }
            let page = if self.count(&engine) == 0 { empty_page(&engine) } else { "hint" };
            imp.results_stack.set_visible_child_name(page);
            return;
        }
        if !imp.search.borrow_mut().start() {
            return;
        }
        let (example, example_path) =
            imp.example.borrow().as_ref().map_or((None, None), |e| (Some(e.image.clone()), e.path.clone()));
        let drawing = if example.is_some() { None } else { imp.canvas.drawing() };
        let request = Request {
            example,
            example_path,
            text: has_text.then_some(text),
            scope: imp.scope.borrow().clone(),
            ..Request::default()
        };
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = win)]
            self,
            async move {
                let found = engine.search(request, drawing, RESULTS + 1).await;
                let state = win.imp().search.take();
                match state {
                    SearchState::Queued => win.search(),
                    SearchState::Running => match found {
                        Ok(found) => win.show_results(found),
                        Err(e) => win.show_error(&e),
                    },
                    SearchState::Idle | SearchState::Stale => {}
                }
            }
        ));
    }

    fn show_results(&self, found: Vec<Found>) {
        let imp = self.imp();
        let Some(store) = imp.results.borrow().clone() else { return };
        // the picture itself is not a result of "more like this", nor are pictures
        // no closer to it than an average one (0%)
        let own = imp.example.borrow().as_ref().and_then(|e| e.path.clone());
        let items: Vec<ResultObject> = found
            .into_iter()
            .filter(|f| own.as_ref() != Some(&f.path) && f.similarity.is_none_or(|s| s >= 0.005))
            .take(RESULTS)
            .map(ResultObject::new)
            .collect();
        store.splice(0, store.n_items(), &items);
        let page = match self.engine() {
            _ if !items.is_empty() => "results",
            Some(engine) if self.count(&engine) == 0 => empty_page(&engine),
            _ => "empty",
        };
        imp.results_stack.set_visible_child_name(page);
        // the same query again, after indexing, keeps its place
        if imp.new_query.take() && !items.is_empty() {
            imp.grid.scroll_to(0, gtk::ListScrollFlags::NONE, None);
        }
    }

    fn show_error(&self, message: &str) {
        let imp = self.imp();
        imp.error_page.set_description(Some(&glib::markup_escape_text(message)));
        imp.results_stack.set_visible_child_name("error");
    }

    /// opens a result, or its folder in files. says when it cannot: the picture
    /// may be gone since it was indexed.
    fn launch(&self, uri: &str, in_files: bool) {
        let file = gio::File::for_uri(uri);
        let unreadable = gettext("This picture cannot be opened");
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = win)]
            self,
            async move {
                let launcher = gtk::FileLauncher::new(Some(&file));
                let (flags, priority) = (gio::FileQueryInfoFlags::NONE, glib::Priority::DEFAULT);
                let opened = match file.query_info_future("standard::type", flags, priority).await {
                    Ok(_) if in_files => launcher.open_containing_folder_future(Some(&win)).await,
                    Ok(_) => launcher.launch_future(Some(&win)).await,
                    Err(e) => Err(e),
                };
                if let Err(e) = opened
                    && !e.matches(gtk::DialogError::Dismissed)
                    && !e.matches(gtk::DialogError::Cancelled)
                {
                    win.toast(&unreadable);
                    // what is gone leaves the results: a folder at once, a file once noticed
                    win.search();
                    win.refresh_index();
                }
            }
        ));
    }

    fn toast(&self, message: &str) {
        self.imp().toasts.add_toast(adw::Toast::new(message));
    }

    #[cfg_attr(not(feature = "screenshots"), allow(dead_code))]
    pub fn load_sketch(&self, sketch: rabisco_core::Sketch) {
        self.imp().canvas.load(sketch.strokes);
    }

    pub fn set_description(&self, text: &str) {
        self.imp().description.set_text(text);
    }

    fn next_example(&self) -> u64 {
        let generation = &self.imp().example_generation;
        generation.set(generation.get() + 1);
        generation.get()
    }

    pub fn set_example(&self, path: PathBuf) {
        let Some(engine) = self.engine() else { return };
        let generation = self.next_example();
        let unreadable = gettext("This picture cannot be opened");
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = win)]
            self,
            async move {
                let file = path.clone();
                let preview = gio::spawn_blocking(move || {
                    let image = engine.load_preview(&file)?;
                    let texture = results::texture(&image);
                    Some((image, texture))
                })
                .await;
                if win.imp().example_generation.get() != generation {
                    return;
                }
                let Ok(Some((image, texture))) = preview else {
                    win.toast(&unreadable);
                    return;
                };
                // Start matching immediately. The full preview can arrive later.
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                win.show_example(Example { path: Some(path.clone()), image }, &texture, &name);
                if let Ok(Some(sharp)) = gio::spawn_blocking(move || display_texture(&path)).await
                    && win.imp().example_generation.get() == generation
                {
                    win.imp().example_frame.set_ratio(sharp.width() as f32 / sharp.height().max(1) as f32);
                    win.imp().example_picture.set_paintable(Some(&sharp));
                }
            }
        ));
    }

    /// a picture without a file: pasted or dragged from another app.
    pub fn set_example_texture(&self, texture: gdk::Texture) {
        let generation = self.next_example();
        let name = gettext("Pasted picture");
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = win)]
            self,
            async move {
                let pasted = gio::spawn_blocking(move || {
                    let image = on_paper(&texture)?;
                    let shown = results::memory_texture(&image);
                    Some((rabisco_library::decode::shrink(image), shown))
                });
                if let Ok(Some((image, shown))) = pasted.await
                    && win.imp().example_generation.get() == generation
                {
                    win.show_example(Example { path: None, image }, &shown, &name);
                }
            }
        ));
    }

    fn show_example(&self, example: Example, texture: &gdk::Texture, name: &str) {
        let imp = self.imp();
        imp.example_frame.set_ratio(texture.width() as f32 / texture.height().max(1) as f32);
        imp.example_picture.set_paintable(Some(texture));
        imp.example_picture.set_alternative_text(Some(name));
        imp.example_picture.update_property(&[gtk::accessible::Property::Label(name)]);
        imp.example_label.set_label(name);
        imp.example.replace(Some(example));
        imp.query_stack.set_visible_child_name("picture");
        self.update_history_actions();
        self.search_anew();
    }

    fn clear_example(&self) {
        self.next_example();
        let imp = self.imp();
        imp.example.take();
        imp.example_picture.set_paintable(None::<&gdk::Paintable>);
        imp.query_stack.set_visible_child_name("sketch");
        self.update_history_actions();
        self.search_anew();
    }

    fn open_picture(&self) {
        let filter = gtk::FileFilter::new();
        filter.set_name(Some(&gettext("Pictures")));
        for mime in crate::config::picture_types() {
            filter.add_mime_type(mime);
        }
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder()
            .title(gettext("Search With a Picture"))
            .accept_label(gettext("_Search"))
            .modal(true)
            .filters(&filters)
            .initial_folder(&gio::File::for_path(rabisco_library::xdg::pictures_dir()))
            .build();
        dialog.open(
            Some(self),
            gio::Cancellable::NONE,
            glib::clone!(
                #[weak(rename_to = win)]
                self,
                move |result| {
                    if let Some(path) = result.ok().and_then(|f| f.path()) {
                        win.set_example(path);
                    }
                }
            ),
        );
    }

    /// the text field being typed in. the app's shortcuts reach the window before
    /// it, so the editing keys they share are handed back to it.
    fn focused_text(&self) -> Option<gtk::Text> {
        GtkWindowExt::focus(self).and_downcast::<gtk::Text>()
    }

    fn paste_picture(&self) {
        if let Some(text) = self.focused_text() {
            text.emit_by_name::<()>("paste-clipboard", &[]);
            return;
        }
        let clipboard = self.clipboard();
        let formats = clipboard.formats();
        let nothing = gettext("The clipboard holds no picture");
        // A clipboard read can finish after a newer paste, drop or clear.
        // Reserve its place before asking the clipboard for either format.
        let generation = self.next_example();
        glib::spawn_future_local(glib::clone!(
            #[weak(rename_to = win)]
            self,
            async move {
                if formats.contains_type(gdk::FileList::static_type())
                    && let Ok(value) =
                        clipboard.read_value_future(gdk::FileList::static_type(), glib::Priority::DEFAULT).await
                    && let Some(path) = value
                        .get::<gdk::FileList>()
                        .ok()
                        .and_then(|l| l.files().iter().find_map(gio::prelude::FileExt::path))
                {
                    if win.imp().example_generation.get() == generation {
                        win.set_example(path);
                    }
                    return;
                }
                let texture = clipboard.read_texture_future().await;
                if win.imp().example_generation.get() != generation {
                    return;
                }
                if let Ok(Some(texture)) = texture {
                    win.set_example_texture(texture);
                } else {
                    win.toast(&nothing);
                }
            }
        ));
    }

    /// shows `scope` (or every indexed folder) and searches it.
    pub fn set_scope(&self, scope: Option<PathBuf>) {
        let folders = crate::config::folders();
        // the only indexed folder is the same as "everywhere"
        let scope = scope.filter(|s| !(folders.len() == 1 && folders[0] == *s));
        self.imp().scope.replace(scope.clone());
        self.imp().scope_popover.popdown();
        self.update_scope();
        if let Some(dir) = scope
            && !Engine::covers(&folders, &dir)
        {
            self.refresh_index();
        }
        self.search_anew();
    }

    fn update_scope(&self) {
        let imp = self.imp();
        let folders = crate::config::folders();
        let current = imp.scope.borrow().clone();
        let mut entries: Vec<(Option<PathBuf>, String, Option<String>)> = Vec::new();
        if let [only] = folders.as_slice() {
            entries.push((None, folder_name(only), Some(shown(only))));
        } else {
            entries.push((None, gettext("All Folders"), None));
            entries.extend(folders.iter().map(|f| (Some(f.clone()), folder_name(f), Some(shown(f)))));
        }
        if let Some(c) = &current
            && !entries.iter().any(|(p, ..)| p.as_ref() == Some(c))
        {
            entries.push((Some(c.clone()), folder_name(c), Some(shown(c))));
        }

        let list = &imp.scope_list;
        list.remove_all();
        for (path, title, subtitle) in entries {
            let row = adw::ActionRow::builder().title(glib::markup_escape_text(&title)).activatable(true).build();
            if let Some(s) = subtitle {
                row.set_subtitle(&glib::markup_escape_text(&s));
            }
            if path == current {
                row.add_suffix(&gtk::Image::from_icon_name("object-select-symbolic"));
                imp.scope_content.set_label(&title);
            }
            row.set_action_name(Some("win.set-scope"));
            let target = path.as_deref().map(crate::config::encode_folder).unwrap_or_default();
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

    /// asks for a folder, keeps it among the indexed ones and indexes it. `added`
    /// runs once the folder is saved.
    pub fn add_folder(&self, added: impl Fn() + 'static) {
        let dialog = gtk::FileDialog::builder().title(gettext("Add Folder")).modal(true).build();
        dialog.select_folder(
            Some(self),
            gio::Cancellable::NONE,
            glib::clone!(
                #[weak(rename_to = win)]
                self,
                move |result| {
                    let Some(path) = result.ok().and_then(|f| f.path()) else { return };
                    let mut folders = crate::config::folders();
                    if !folders.contains(&path) {
                        folders.push(path);
                        crate::config::set_folders(&folders);
                        added();
                        win.refresh_index();
                        win.search();
                    }
                }
            ),
        );
    }

    /// a folder came off the list: its pictures leave the index and the results.
    pub fn forget_folder(&self, folder: PathBuf) {
        let in_folder = self.imp().scope.borrow().as_ref().is_some_and(|s| s.starts_with(&folder));
        if let Some(engine) = self.engine() {
            engine.forget(folder);
        }
        if in_folder {
            // searching inside it would index it again
            self.set_scope(None);
        } else {
            self.search();
        }
        self.refresh_index();
    }

    fn count(&self, engine: &Engine) -> usize {
        engine.count(self.imp().scope.borrow().as_ref())
    }

    /// brings the index up to date with the configured folders and the scope.
    pub fn refresh_index(&self) {
        let Some(engine) = self.engine() else { return };
        // the folders may have changed in preferences
        self.update_scope();
        let mut roots = crate::config::folders();
        if let Some(scope) = self.imp().scope.borrow().clone()
            && !Engine::covers(&roots, &scope)
        {
            roots.push(scope);
        }
        if self.count(&engine) == 0 {
            self.imp().results_stack.set_visible_child_name("first-run");
        }
        engine.refresh(roots);
    }

    fn on_indexing(&self, event: Indexing) {
        let imp = self.imp();
        let Some(engine) = self.engine() else { return };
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
                imp.indexed_at.set(Some(Instant::now()));
                if !engine.is_indexing() {
                    imp.progress_revealer.set_reveal_child(false);
                    imp.title_widget.set_subtitle("");
                }
                let first_run = imp.results_stack.visible_child_name().as_deref() == Some("first-run");
                match result {
                    Ok(stats) => {
                        // with no pictures left the page itself says so, and offers a folder
                        let n = self.count(&engine);
                        if stats.described > 0 && n > 0 {
                            let text = ngettext("%d picture ready to search", "%d pictures ready to search", n as u32)
                                .replace("%d", &n.to_string());
                            self.toast(&text);
                        }
                        // A drive can return without any rows being rewritten.
                        self.search();
                    }
                    Err(e) => {
                        let message = gettext("Indexing failed: %s").replace("%s", &e);
                        if first_run {
                            self.show_error(&message);
                        } else {
                            self.toast(&message);
                        }
                    }
                }
            }
        }
    }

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

/// how old the index may get before returning to the window refreshes it.
const STALE_AFTER: Duration = Duration::from_mins(5);

/// an empty library is either still being indexed or has no pictures to index.
fn empty_page(engine: &Engine) -> &'static str {
    if engine.is_indexing() { "first-run" } else { "no-pictures" }
}

fn shown(path: &Path) -> String {
    crate::portal::host_path(path).display().to_string()
}

fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

/// a sharp, upright copy of a picture for the query pane (the search itself uses a smaller one).
fn display_texture(path: &Path) -> Option<gdk::Texture> {
    use gtk::gdk_pixbuf::{InterpType, Pixbuf};
    let mut pixbuf = Pixbuf::from_file_at_scale(path, 1600, 1600, true).ok()?;
    pixbuf = pixbuf.apply_embedded_orientation().unwrap_or(pixbuf);
    let (w, h) = (pixbuf.width(), pixbuf.height());
    if pixbuf.has_alpha() {
        pixbuf = pixbuf.composite_color_simple(w, h, InterpType::Nearest, 255, 8, 0xff_ffff, 0xff_ffff)?;
    }
    let bytes = pixbuf.read_pixel_bytes();
    let texture = gdk::MemoryTexture::new(w, h, gdk::MemoryFormat::R8g8b8, &bytes, pixbuf.rowstride() as usize);
    Some(texture.upcast())
}

/// the texture over white, where the engine puts anything transparent.
fn on_paper(texture: &gdk::Texture) -> Option<RgbImage> {
    let (w, h) = (texture.width() as u32, texture.height() as u32);
    let mut downloader = gdk::TextureDownloader::new(texture);
    downloader.set_format(gdk::MemoryFormat::R8g8b8a8);
    let (bytes, stride) = downloader.download_bytes();
    let mut data = Vec::with_capacity(w as usize * h as usize * 4);
    for row in bytes.chunks(stride).take(h as usize) {
        data.extend_from_slice(&row[..w as usize * 4]);
    }
    Some(RgbaImage::from_raw(w, h, data)?.on_paper())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pasted_drawing_without_background_lies_on_white() {
        let ink = glib::Bytes::from_static(&[0, 0, 0, 0, 10, 20, 30, 255]);
        let texture = gdk::MemoryTexture::new(2, 1, gdk::MemoryFormat::R8g8b8a8, &ink, 8);
        assert_eq!(on_paper(texture.upcast_ref()).unwrap().as_raw(), [255, 255, 255, 10, 20, 30]);
    }

    #[test]
    fn a_busy_window_runs_only_the_latest_settled_input() {
        let mut state = SearchState::default();
        assert!(state.start());
        for _ in 0..5 {
            state.invalidate();
            assert_eq!(state, SearchState::Stale);
            assert!(!state.start());
        }
        assert_eq!(std::mem::take(&mut state), SearchState::Queued);
        assert!(state.start());
        assert_eq!(std::mem::take(&mut state), SearchState::Running);
    }

    #[test]
    fn clearing_a_pending_search_discards_the_running_result_too() {
        let mut state = SearchState::default();
        assert!(state.start());
        assert!(!state.start());
        state.invalidate();
        assert_eq!(std::mem::take(&mut state), SearchState::Stale);
        assert!(state.start());
    }
}
