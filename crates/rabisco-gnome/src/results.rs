//! the results grid: lazy thumbnails, drag and drop, a context menu, similarity.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gettextrs::gettext;
use gtk::subclass::prelude::*;
use gtk::{gdk, gio, glib, prelude::*};
use rabisco_core::{Meta, RgbImage};
use rabisco_library::Found;

use crate::engine::Engine;

/// thumbnails kept in memory, each at most ~320 px.
const CACHE: usize = 120;
const TILE: (i32, i32) = (176, 132);

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct ResultObject {
        pub path: RefCell<PathBuf>,
        pub meta: Cell<Meta>,
        pub similarity: Cell<Option<f32>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ResultObject {
        const NAME: &'static str = "RabiscoResult";
        type Type = super::ResultObject;
    }

    impl ObjectImpl for ResultObject {}

    #[derive(Default)]
    pub struct Tile {
        pub item: glib::WeakRef<gtk::ListItem>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Tile {
        const NAME: &'static str = "RabiscoTile";
        type Type = super::Tile;
        type ParentType = gtk::Box;
    }

    impl ObjectImpl for Tile {}
    impl WidgetImpl for Tile {}
    impl BoxImpl for Tile {}
}

glib::wrapper! {
    pub struct ResultObject(ObjectSubclass<imp::ResultObject>);
}

impl ResultObject {
    pub fn new(found: Found) -> Self {
        let obj: Self = glib::Object::new();
        obj.imp().path.replace(found.path);
        obj.imp().meta.set(found.meta);
        obj.imp().similarity.set(found.similarity);
        obj
    }

    pub fn path(&self) -> PathBuf {
        self.imp().path.borrow().clone()
    }

    pub fn uri(&self) -> String {
        gio::File::for_path(self.path()).uri().into()
    }

    /// whole percent, when the search started from a picture.
    pub fn percent(&self) -> Option<u32> {
        self.imp().similarity.get().map(|s| (s * 100.0).round() as u32)
    }
}

glib::wrapper! {
    /// one cell of the grid, which knows the list item it shows.
    pub struct Tile(ObjectSubclass<imp::Tile>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl Tile {
    fn new(item: &gtk::ListItem, overlay: &gtk::Overlay) -> Self {
        let tile: Self = glib::Object::builder()
            .property("width-request", TILE.0)
            .property("height-request", TILE.1)
            .property("overflow", gtk::Overflow::Hidden)
            .build();
        tile.add_css_class("result-tile");
        tile.imp().item.set(Some(item));
        overlay.set_hexpand(true);
        tile.append(overlay);
        tile
    }

    fn result(&self) -> Option<ResultObject> {
        self.imp().item.upgrade()?.item().and_downcast()
    }

    fn overlay(&self) -> Option<gtk::Overlay> {
        self.first_child().and_downcast()
    }
}

#[derive(Default)]
pub struct Thumbnails {
    textures: RefCell<HashMap<PathBuf, (Meta, gdk::Texture)>>,
    order: RefCell<VecDeque<PathBuf>>,
}

impl Thumbnails {
    fn get(&self, path: &Path, meta: Meta) -> Option<gdk::Texture> {
        self.textures.borrow().get(path).filter(|(old, _)| *old == meta).map(|(_, texture)| texture.clone())
    }

    fn insert(&self, path: PathBuf, meta: Meta, texture: gdk::Texture) {
        let mut order = self.order.borrow_mut();
        let mut textures = self.textures.borrow_mut();
        if textures.insert(path.clone(), (meta, texture)).is_none() {
            order.push_back(path);
        }
        while order.len() > CACHE {
            if let Some(old) = order.pop_front() {
                textures.remove(&old);
            }
        }
    }
}

pub fn texture(image: &RgbImage) -> gdk::Texture {
    let image = shrink(image, 320);
    let (w, h) = (image.width(), image.height());
    let bytes = glib::Bytes::from_owned(image.into_raw());
    gdk::MemoryTexture::new(w as i32, h as i32, gdk::MemoryFormat::R8g8b8, &bytes, (w * 3) as usize).upcast()
}

fn shrink(image: &RgbImage, longest: u32) -> RgbImage {
    let (w, h) = (image.width(), image.height());
    if w.max(h) <= longest {
        return image.clone();
    }
    let (nw, nh) = if w >= h { (longest, (h * longest).div_ceil(w)) } else { ((w * longest).div_ceil(h), longest) };
    let data = image.resample(nw, nh).iter().map(|&v| v.round() as u8).collect();
    RgbImage::from_raw(nw, nh, data).expect("resample size")
}

pub fn factory(engine: Engine, thumbnails: Rc<Thumbnails>) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let picture = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Cover)
            .can_shrink(true)
            .accessible_role(gtk::AccessibleRole::Presentation)
            .build();
        let percent = gtk::Label::builder()
            .halign(gtk::Align::End)
            .valign(gtk::Align::End)
            .margin_end(6)
            .margin_bottom(6)
            .css_classes(["similarity", "numeric"])
            .accessible_role(gtk::AccessibleRole::Presentation)
            .visible(false)
            .build();
        let overlay = gtk::Overlay::builder().child(&picture).build();
        overlay.add_overlay(&percent);
        let tile = Tile::new(item, &overlay);
        install_menu(&tile);
        install_drag(&tile);
        item.set_child(Some(&tile));
    });
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let Some(result) = item.item().and_downcast::<ResultObject>() else { return };
        let Some(overlay) = item.child().and_downcast::<Tile>().and_then(|t| t.overlay()) else { return };
        let Some(picture) = overlay.child().and_downcast::<gtk::Picture>() else { return };
        let Some(percent) = overlay.last_child().and_downcast::<gtk::Label>() else { return };
        let path = result.path();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let folder = path.parent().map(|p| p.display().to_string()).unwrap_or_default();
        overlay.set_tooltip_text(Some(&format!("{name}\n{folder}")));
        let label = if let Some(p) = result.percent() {
            percent.set_label(&gettext("%d%%").replace("%d", &p.to_string()).replace("%%", "%"));
            gettext("%s, %d%% similar").replace("%s", &name).replace("%d", &p.to_string()).replace("%%", "%")
        } else {
            name
        };
        percent.set_visible(result.percent().is_some());
        item.set_accessible_label(&label);
        let meta = result.imp().meta.get();
        if let Some(texture) = thumbnails.get(&path, meta) {
            picture.set_paintable(Some(&texture));
            return;
        }
        picture.set_paintable(None::<&gdk::Paintable>);
        let item = item.downgrade();
        let (engine, thumbnails) = (engine.clone(), thumbnails.clone());
        glib::spawn_future_local(async move {
            // Scrolling or a new search can recycle the tile before its
            // worker starts, or while a large picture is decoding.
            if item.upgrade().and_then(|i| i.item()).as_ref() != Some(result.upcast_ref()) {
                return;
            }
            let file = path.clone();
            let preview = gio::spawn_blocking(move || engine.load_preview(&file).map(|image| texture(&image)));
            let Ok(Some(texture)) = preview.await else { return };
            let Some(item) = item.upgrade() else { return };
            if item.item().as_ref() == Some(result.upcast_ref()) {
                thumbnails.insert(path, meta, texture.clone());
                picture.set_paintable(Some(&texture));
            }
        });
    });
    factory
}

/// right click or long press on a result.
fn install_menu(tile: &Tile) {
    let click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
    click.connect_pressed(glib::clone!(
        #[weak]
        tile,
        move |_, _, x, y| show_menu(&tile, x, y)
    ));
    tile.add_controller(click);

    let press = gtk::GestureLongPress::builder().touch_only(true).build();
    press.connect_pressed(glib::clone!(
        #[weak]
        tile,
        move |_, x, y| show_menu(&tile, x, y)
    ));
    tile.add_controller(press);
}

/// the menu key or shift+f10 open the focused result's menu.
pub fn install_keyboard_menu(grid: &gtk::GridView) {
    let keys = gtk::EventControllerKey::new();
    keys.connect_key_pressed(glib::clone!(
        #[weak]
        grid,
        #[upgrade_or]
        glib::Propagation::Proceed,
        move |_, key, _, modifiers| {
            let menu = key == gdk::Key::Menu || (key == gdk::Key::F10 && modifiers == gdk::ModifierType::SHIFT_MASK);
            match grid.focus_child().and_then(|cell| cell.first_child()).and_downcast::<Tile>() {
                Some(tile) if menu => {
                    show_menu(&tile, f64::from(tile.width()) / 2.0, f64::from(tile.height()) / 2.0);
                    glib::Propagation::Stop
                }
                _ => glib::Propagation::Proceed,
            }
        }
    ));
    grid.add_controller(keys);
}

fn show_menu(tile: &Tile, x: f64, y: f64) {
    let Some(uri) = tile.result().map(|r| r.uri()) else { return };
    let entries = [
        (gettext("_Open"), "win.open-result"),
        (gettext("Show in _Files"), "win.show-result"),
        (gettext("_Copy"), "win.copy-result"),
        (gettext("Find _Similar"), "win.similar-result"),
    ];
    let menu = gio::Menu::new();
    let target = uri.to_variant();
    for (label, action) in &entries {
        let entry = gio::MenuItem::new(Some(label), None);
        entry.set_action_and_target_value(Some(*action), Some(&target));
        menu.append_item(&entry);
    }
    let popover = gtk::PopoverMenu::from_model(Some(&menu));
    popover.set_parent(tile);
    popover.set_has_arrow(false);
    popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
    popover.connect_closed(|p| {
        let p = p.clone();
        glib::idle_add_local_once(move || p.unparent());
    });
    popover.popup();
}

/// dragging a tile drags the picture file into other apps.
fn install_drag(tile: &Tile) {
    let drag = gtk::DragSource::builder().actions(gdk::DragAction::COPY).build();
    drag.connect_prepare(|source, _, _| {
        let tile = source.widget().and_downcast::<Tile>()?;
        let file = gio::File::for_path(tile.result()?.path());
        if let Some(paintable) =
            tile.overlay().and_then(|o| o.child()).and_downcast::<gtk::Picture>().and_then(|p| p.paintable())
        {
            source.set_icon(Some(&paintable), 0, 0);
        }
        Some(gdk::ContentProvider::for_value(&gdk::FileList::from_array(&[file]).to_value()))
    });
    tile.add_controller(drag);
}
