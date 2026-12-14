//! The results grid: lazy thumbnails, drag and drop, and a context menu.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gettextrs::gettext;
use gtk::subclass::prelude::*;
use gtk::{gdk, gio, glib, prelude::*};
use rabisco_core::RgbImage;

use crate::engine::Engine;

/// Thumbnails kept in memory (each is at most ~320 px on its longest side).
const CACHE: usize = 120;
const TILE: (i32, i32) = (176, 132);

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct ResultObject {
        pub path: RefCell<PathBuf>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ResultObject {
        const NAME: &'static str = "RabiscoResult";
        type Type = super::ResultObject;
    }

    impl ObjectImpl for ResultObject {}
}

glib::wrapper! {
    /// One search result in the grid's model.
    pub struct ResultObject(ObjectSubclass<imp::ResultObject>);
}

impl ResultObject {
    pub fn new(path: PathBuf) -> Self {
        let obj: Self = glib::Object::new();
        obj.imp().path.replace(path);
        obj
    }

    pub fn path(&self) -> PathBuf {
        self.imp().path.borrow().clone()
    }

    pub fn uri(&self) -> String {
        gio::File::for_path(self.path()).uri().into()
    }
}

/// A small least-recently-inserted cache of thumbnail textures.
#[derive(Default)]
pub struct Thumbnails {
    textures: RefCell<HashMap<PathBuf, gdk::Texture>>,
    order: RefCell<VecDeque<PathBuf>>,
}

impl Thumbnails {
    fn get(&self, path: &Path) -> Option<gdk::Texture> {
        self.textures.borrow().get(path).cloned()
    }

    fn insert(&self, path: PathBuf, texture: gdk::Texture) {
        let mut order = self.order.borrow_mut();
        let mut textures = self.textures.borrow_mut();
        if textures.insert(path.clone(), texture).is_none() {
            order.push_back(path);
        }
        while order.len() > CACHE {
            if let Some(old) = order.pop_front() {
                textures.remove(&old);
            }
        }
    }
}

/// An RGB image as a GPU-ready texture, shrunk for display.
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

/// Builds the grid's item factory.
pub fn factory(engine: Engine, thumbnails: Rc<Thumbnails>) -> gtk::SignalListItemFactory {
    let factory = gtk::SignalListItemFactory::new();
    factory.connect_setup(|_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).can_shrink(true).build();
        let tile =
            gtk::Box::builder().width_request(TILE.0).height_request(TILE.1).css_classes(["result-tile"]).build();
        tile.set_overflow(gtk::Overflow::Hidden);
        picture.set_hexpand(true);
        tile.append(&picture);
        install_menu(&tile, item);
        install_drag(&tile, item);
        item.set_child(Some(&tile));
    });
    factory.connect_bind(move |_, item| {
        let Some(item) = item.downcast_ref::<gtk::ListItem>() else { return };
        let Some(result) = item.item().and_downcast::<ResultObject>() else { return };
        let Some(tile) = item.child() else { return };
        let Some(picture) = tile.first_child().and_downcast::<gtk::Picture>() else { return };
        let path = result.path();
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let folder = path.parent().map(|p| p.display().to_string()).unwrap_or_default();
        tile.set_tooltip_text(Some(&format!("{name}\n{folder}")));
        tile.update_property(&[gtk::accessible::Property::Label(&name)]);
        if let Some(texture) = thumbnails.get(&path) {
            picture.set_paintable(Some(&texture));
            return;
        }
        picture.set_paintable(None::<&gdk::Paintable>);
        let item = item.downgrade();
        let (engine, thumbnails) = (engine.clone(), thumbnails.clone());
        glib::spawn_future_local(async move {
            let Some(image) = engine.preview(path.clone()).await else { return };
            let texture = texture(&image);
            thumbnails.insert(path, texture.clone());
            // The widget may have been recycled for another result meanwhile.
            let Some(item) = item.upgrade() else { return };
            if item.item().as_ref() == Some(result.upcast_ref()) {
                picture.set_paintable(Some(&texture));
            }
        });
    });
    factory
}

/// Right-click (or long-press) opens a menu acting on this tile's picture.
fn install_menu(tile: &gtk::Box, item: &gtk::ListItem) {
    let click = gtk::GestureClick::builder().button(gdk::BUTTON_SECONDARY).build();
    let item = item.downgrade();
    let entries = [
        (gettext("_Open"), "win.open-result"),
        (gettext("Show in _Files"), "win.show-result"),
        (gettext("_Copy"), "win.copy-result"),
        (gettext("Find _Similar"), "win.similar-result"),
    ];
    click.connect_pressed(glib::clone!(
        #[weak]
        tile,
        move |_, _, x, y| {
            let Some(uri) = item.upgrade().and_then(|i| i.item()).and_downcast::<ResultObject>().map(|r| r.uri())
            else {
                return;
            };
            let menu = gio::Menu::new();
            let target = uri.to_variant();
            for (label, action) in &entries {
                let entry = gio::MenuItem::new(Some(label), None);
                entry.set_action_and_target_value(Some(*action), Some(&target));
                menu.append_item(&entry);
            }
            let popover = gtk::PopoverMenu::from_model(Some(&menu));
            popover.set_parent(&tile);
            popover.set_has_arrow(false);
            popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            popover.connect_closed(|p| {
                let p = p.clone();
                glib::idle_add_local_once(move || p.unparent());
            });
            popover.popup();
        }
    ));
    tile.add_controller(click);
}

/// Dragging a tile drags the picture file into other apps.
fn install_drag(tile: &gtk::Box, item: &gtk::ListItem) {
    let drag = gtk::DragSource::builder().actions(gdk::DragAction::COPY).build();
    let item = item.downgrade();
    drag.connect_prepare(move |source, _, _| {
        let result = item.upgrade()?.item().and_downcast::<ResultObject>()?;
        let file = gio::File::for_path(result.path());
        if let Some(picture) = source.widget().and_then(|w| w.first_child()).and_downcast::<gtk::Picture>()
            && let Some(paintable) = picture.paintable()
        {
            source.set_icon(Some(&paintable), 0, 0);
        }
        Some(gdk::ContentProvider::for_value(&gdk::FileList::from_array(&[file]).to_value()))
    });
    tile.add_controller(drag);
}
