//! preferences: which folders to index, the paper, the gnome files menu items.

use std::path::PathBuf;

use adw::prelude::*;
use adw::subclass::prelude::*;
use gettextrs::{gettext, ngettext};
use gtk::{gio, glib};

use crate::window::Window;

mod imp {
    use super::*;

    #[derive(Default, gtk::CompositeTemplate)]
    #[template(resource = "/io/github/oyogi/Rabisco/preferences.ui")]
    pub struct Preferences {
        #[template_child]
        pub folders_list: TemplateChild<gtk::ListBox>,
        #[template_child]
        pub index_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub paper_row: TemplateChild<adw::ComboRow>,
        #[template_child]
        pub files_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub files_button: TemplateChild<gtk::Button>,
        #[template_child]
        pub files_icon: TemplateChild<gtk::Image>,
        #[template_child]
        pub requirement_row: TemplateChild<adw::ActionRow>,
        #[template_child]
        pub requirement_copy: TemplateChild<gtk::Button>,
        pub window: glib::WeakRef<Window>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Preferences {
        const NAME: &'static str = "RabiscoPreferences";
        type Type = super::Preferences;
        type ParentType = adw::PreferencesDialog;

        fn class_init(klass: &mut Self::Class) {
            klass.bind_template();
            klass.install_action("prefs.add-folder", None, |prefs, _, _| prefs.add_folder());
            klass.install_action("prefs.files", None, |prefs, _, _| prefs.toggle_files());
            klass.install_action("prefs.copy-requirement", None, |prefs, _, _| {
                if let Some(command) = crate::files::requirement_command() {
                    prefs.clipboard().set_text(command);
                    prefs.add_toast(adw::Toast::new(&gettext("Command copied")));
                }
            });
            klass.install_action("prefs.update", None, |prefs, _, _| {
                if let Some(window) = prefs.imp().window.upgrade() {
                    window.refresh_index();
                }
                prefs.close();
            });
        }

        fn instance_init(obj: &glib::subclass::InitializingObject<Self>) {
            obj.init_template();
        }
    }

    impl ObjectImpl for Preferences {}
    impl WidgetImpl for Preferences {}
    impl AdwDialogImpl for Preferences {}
    impl PreferencesDialogImpl for Preferences {}
}

glib::wrapper! {
    pub struct Preferences(ObjectSubclass<imp::Preferences>)
        @extends gtk::Widget, adw::Dialog, adw::PreferencesDialog,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::ShortcutManager;
}

impl Preferences {
    pub fn new(window: &Window, pictures: usize) -> Self {
        let prefs: Self = glib::Object::new();
        prefs.imp().window.set(Some(window));
        let count = ngettext("%d picture", "%d pictures", pictures as u32).replace("%d", &pictures.to_string());
        prefs.imp().index_row.set_subtitle(&count);
        prefs.bind_paper();
        prefs.rebuild();
        prefs.update_files();
        // gnome files may load the extension while the dialog is open
        glib::timeout_add_seconds_local(
            2,
            glib::clone!(
                #[weak]
                prefs,
                #[upgrade_or]
                glib::ControlFlow::Break,
                move || {
                    prefs.update_files();
                    glib::ControlFlow::Continue
                }
            ),
        );
        prefs
    }

    fn update_files(&self) {
        let imp = self.imp();
        let state = crate::files::state();
        imp.files_row.set_subtitle(&crate::files::describe(state));
        imp.files_icon.set_visible(false);
        for class in ["warning", "success"] {
            imp.files_icon.remove_css_class(class);
        }
        if let Some((name, class)) = crate::files::icon(state) {
            imp.files_icon.set_icon_name(Some(name));
            imp.files_icon.add_css_class(class);
            imp.files_icon.set_visible(true);
        }
        // the package matters until gnome files has loaded the extension
        let command = crate::files::requirement_command();
        imp.requirement_row.set_visible(state != crate::files::State::Active);
        imp.requirement_row.set_subtitle(
            &command.map_or_else(|| gettext("Install it with your distribution's software tools"), str::to_owned),
        );
        imp.requirement_copy.set_visible(command.is_some());
        let missing = state == crate::files::State::Missing;
        imp.files_button.set_label(&if missing { gettext("Add") } else { gettext("Remove") });
        if missing {
            imp.files_button.add_css_class("suggested-action");
        } else {
            imp.files_button.remove_css_class("suggested-action");
        }
    }

    fn toggle_files(&self) {
        let result = if crate::files::state() == crate::files::State::Missing {
            crate::files::install()
        } else {
            crate::files::remove()
        };
        if let Err(e) = result {
            tracing::warn!("gnome files extension: {e}");
            self.add_toast(adw::Toast::new(&gettext("Cannot change the GNOME Files menu items")));
        }
        self.update_files();
    }

    fn bind_paper(&self) {
        const CHOICES: [&str; 3] = ["auto", "light", "dark"];
        let row = &self.imp().paper_row;
        let Some(settings) = crate::config::settings() else {
            row.set_visible(false);
            return;
        };
        let current = settings.string("paper");
        row.set_selected(CHOICES.iter().position(|c| *c == current.as_str()).unwrap_or(0) as u32);
        row.connect_selected_notify(move |row| {
            if let Some(choice) = CHOICES.get(row.selected() as usize) {
                let _ = settings.set_string("paper", choice);
            }
        });
    }

    fn rebuild(&self) {
        let list = &self.imp().folders_list;
        list.remove_all();
        let folders = crate::config::folders();
        for folder in &folders {
            let name =
                folder.file_name().map_or_else(|| folder.display().to_string(), |n| n.to_string_lossy().into_owned());
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&name))
                .subtitle(glib::markup_escape_text(&crate::portal::host_path(folder).display().to_string()))
                .build();
            row.add_prefix(&gtk::Image::from_icon_name("folder-symbolic"));
            let remove = gtk::Button::builder()
                .icon_name("user-trash-symbolic")
                .tooltip_text(gettext("Stop Indexing This Folder"))
                .valign(gtk::Align::Center)
                .css_classes(["flat"])
                .sensitive(folders.len() > 1)
                .build();
            let target = folder.clone();
            remove.connect_clicked(glib::clone!(
                #[weak(rename_to = prefs)]
                self,
                move |_| {
                    let kept: Vec<PathBuf> = crate::config::folders().into_iter().filter(|f| *f != target).collect();
                    crate::config::set_folders(&kept);
                    prefs.rebuild();
                }
            ));
            row.add_suffix(&remove);
            list.append(&row);
        }
    }

    fn add_folder(&self) {
        let dialog = gtk::FileDialog::builder().title(gettext("Add Folder")).modal(true).build();
        let parent = self.root().and_downcast::<gtk::Window>();
        dialog.select_folder(
            parent.as_ref(),
            gio::Cancellable::NONE,
            glib::clone!(
                #[weak(rename_to = prefs)]
                self,
                move |result| {
                    let Some(path) = result.ok().and_then(|f| f.path()) else { return };
                    let mut folders = crate::config::folders();
                    if !folders.contains(&path) {
                        folders.push(path);
                        crate::config::set_folders(&folders);
                        prefs.rebuild();
                        if let Some(window) = prefs.imp().window.upgrade() {
                            window.refresh_index();
                        }
                    }
                }
            ),
        );
    }
}
