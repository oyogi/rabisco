//! the getting started tour, shown on the first launch and from the main menu.

use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::gettext;
use gtk::glib;

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/io/github/oyogi/Rabisco/welcome-dialog.ui")]
    pub struct Welcome {
        #[template_child]
        pub carousel: TemplateChild<adw::Carousel>,
        #[template_child]
        pub next_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub draw_art: TemplateChild<gtk::Image>,
        #[template_child]
        pub words_art: TemplateChild<gtk::Image>,
        #[template_child]
        pub files_page: TemplateChild<gtk::Box>,
        #[template_child]
        pub files_art: TemplateChild<gtk::Image>,
        #[template_child]
        pub activities_art: TemplateChild<gtk::Image>,
        #[template_child]
        pub files_row: TemplateChild<adw::SwitchRow>,
        pub files_updating: std::cell::Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Welcome {
        const NAME: &'static str = "RabiscoWelcome";
        type Type = super::Welcome;
        type ParentType = adw::Dialog;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.install_action("welcome.next", None, |dialog, _, _| dialog.next());
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for Welcome {
        fn constructed(&self) {
            self.parent_constructed();
            let obj = self.obj();
            obj.update_art();
            if crate::files::available() {
                obj.update_files();
                self.files_row.connect_active_notify(glib::clone!(
                    #[weak]
                    obj,
                    move |row| obj.set_files(row.is_active())
                ));
            } else {
                self.carousel.remove(&*self.files_page);
            }
            self.carousel.connect_page_changed(glib::clone!(
                #[weak]
                obj,
                move |_, _| obj.update_button()
            ));
            adw::StyleManager::default().connect_dark_notify(glib::clone!(
                #[weak]
                obj,
                move |_| obj.update_art()
            ));
        }
    }

    impl WidgetImpl for Welcome {}
    impl AdwDialogImpl for Welcome {}
}

glib::wrapper! {
    pub struct Welcome(ObjectSubclass<imp::Welcome>)
        @extends gtk::Widget, adw::Dialog,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
}

impl Default for Welcome {
    fn default() -> Self {
        glib::Object::new()
    }
}

impl Welcome {
    fn page(&self) -> u32 {
        self.imp().carousel.position().round() as u32
    }

    fn next(&self) {
        let carousel = &self.imp().carousel;
        let page = self.page() + 1;
        if page < carousel.n_pages() {
            carousel.scroll_to(&carousel.nth_page(page), true);
        } else {
            self.close();
        }
    }

    fn update_files(&self) {
        let imp = self.imp();
        let state = crate::files::state();
        // shown as it is, without acting on it
        imp.files_updating.set(true);
        imp.files_row.set_active(state != crate::files::State::Missing);
        imp.files_updating.set(false);
        imp.files_row.set_subtitle(&crate::files::describe(state));
    }

    fn set_files(&self, on: bool) {
        if self.imp().files_updating.get() || on == (crate::files::state() != crate::files::State::Missing) {
            return;
        }
        let result = if on { crate::files::install() } else { crate::files::remove() };
        if let Err(e) = result {
            tracing::warn!("gnome files extension: {e}");
        }
        self.update_files();
    }

    fn update_button(&self) {
        let last = self.page() + 1 >= self.imp().carousel.n_pages();
        self.imp().next_button.set_label(&if last { gettext("_Start") } else { gettext("_Next") });
    }

    fn update_art(&self) {
        let imp = self.imp();
        let dark = if adw::StyleManager::default().is_dark() { "-dark" } else { "" };
        for (art, name) in [
            (&imp.draw_art, "draw"),
            (&imp.words_art, "words"),
            (&imp.files_art, "files"),
            (&imp.activities_art, "activities"),
        ] {
            art.set_icon_name(Some(&format!("rabisco-tour-{name}{dark}")));
        }
    }
}
