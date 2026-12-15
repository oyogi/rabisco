//! the search engine behind the ui: one library, one query model, and
//! background indexing that never blocks the main loop.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use gtk::{gio, glib};
use rabisco_core::RgbImage;
use rabisco_library::decode::Decoded;
use rabisco_library::{Found, Library, Progress, Request, Stats, xdg};
use rabisco_model::Model;

#[derive(Debug)]
pub enum Indexing {
    Progress(Progress),
    Done(Result<Stats, String>),
}

struct Inner {
    library: Library,
    model: Model,
    model_dir: PathBuf,
    indexing: AtomicBool,
    /// folders taken off the list, dropped by the next refresh
    forgotten: Mutex<Vec<PathBuf>>,
}

/// cheap to clone, since all clones share the same library and model.
#[derive(Clone)]
pub struct Engine(Arc<Inner>);

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Engine").field("pictures", &self.0.library.len()).finish()
    }
}

fn threads() -> usize {
    std::thread::available_parallelism().map_or(4, usize::from)
}

/// indexing yields to everything else on the desktop. linux keeps the nice
/// value per thread, and threads inherit it: the decoders and the runtime's
/// own pool, created from here, run at the same low priority.
fn yield_to_desktop() {
    #[cfg(target_os = "linux")]
    // SAFETY: setpriority with who = 0 only lowers the calling thread's priority.
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, 10);
    }
}

impl Engine {
    pub fn open() -> Result<Self, String> {
        let model_dir = xdg::model_dir(rabisco_library::DEFAULT_MODEL)
            .ok_or_else(|| "The image model is not installed.".to_owned())?;
        // interactive queries use a few threads, and indexing gets its own model.
        let model = Model::open(&model_dir, threads().min(4)).map_err(|e| e.to_string())?;
        let library = Library::open(xdg::cache_dir(), Some(xdg::thumbnails_dir()))
            .map_err(|e| e.to_string())?
            .with_decoder(Box::new(decode_with_gnome));
        Ok(Self(Arc::new(Inner {
            library,
            model,
            model_dir,
            indexing: AtomicBool::new(false),
            forgotten: Mutex::default(),
        })))
    }

    pub fn len(&self) -> usize {
        self.0.library.len()
    }

    pub fn is_empty_library(&self) -> bool {
        self.0.library.is_empty()
    }

    pub fn has_text(&self) -> bool {
        self.0.model.has_text()
    }

    pub fn is_indexing(&self) -> bool {
        self.0.indexing.load(Ordering::Relaxed)
    }

    /// stops searching the pictures under `folder`. the next refresh drops
    /// them, so this never races an indexing run.
    pub fn forget(&self, folder: PathBuf) {
        self.0.forgotten.lock().expect("forgotten lock").push(folder);
    }

    /// a folder was forgotten while indexing ran, and waits for the next refresh.
    pub fn has_forgotten(&self) -> bool {
        !self.0.forgotten.lock().expect("forgotten lock").is_empty()
    }

    pub async fn search(&self, request: Request, k: usize) -> Result<Vec<Found>, String> {
        let me = self.clone();
        gio::spawn_blocking(move || me.0.library.search(&me.0.model, &request, k).map_err(|e| e.to_string()))
            .await
            .unwrap_or_else(|_| Err("search thread panicked".to_owned()))
    }

    pub async fn preview(&self, path: PathBuf) -> Option<RgbImage> {
        let me = self.clone();
        gio::spawn_blocking(move || me.0.library.preview(&path).ok()).await.ok().flatten()
    }

    /// releases the inference sessions (they reload on the next search) and
    /// hands the freed memory back to the system.
    pub fn unload(&self) {
        self.0.model.unload();
        // glibc keeps freed blocks in its heap until asked to trim them.
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        // SAFETY: malloc_trim only returns unused pages and is thread-safe.
        unsafe {
            libc::malloc_trim(0);
        }
        tracing::debug!("encoders unloaded");
    }

    /// brings the index up to date with `roots` in the background. returns
    /// `None` if a refresh is already running.
    pub fn refresh(&self, roots: Vec<PathBuf>) -> Option<async_channel::Receiver<Indexing>> {
        if self.0.indexing.swap(true, Ordering::SeqCst) {
            return None;
        }
        let (tx, rx) = async_channel::unbounded();
        let me = self.clone();
        std::thread::Builder::new()
            .name("rabisco-index".into())
            .spawn(move || {
                yield_to_desktop();
                let result = (|| {
                    // a separate model, dropped when done, so indexing never
                    // queues behind interactive searches (and vice versa).
                    let model = Model::open(&me.0.model_dir, threads()).map_err(|e| e.to_string())?;
                    let pool = rayon::ThreadPoolBuilder::new()
                        .num_threads(threads())
                        .thread_name(|i| format!("rabisco-decode-{i}"))
                        .start_handler(|_| yield_to_desktop())
                        .build()
                        .map_err(|e| e.to_string())?;
                    let progress = |p: Progress| {
                        let _ = tx.send_blocking(Indexing::Progress(p));
                    };
                    let forgotten = std::mem::take(&mut *me.0.forgotten.lock().expect("forgotten lock"));
                    let mut dropped = 0;
                    for folder in &forgotten {
                        dropped += me.0.library.forget(folder, &roots).map_err(|e| e.to_string())?;
                    }
                    let mut stats = pool
                        .install(|| me.0.library.refresh(&model, &roots, &progress, &AtomicBool::new(false)))
                        .map_err(|e| e.to_string())?;
                    stats.removed += dropped;
                    Ok::<_, String>(stats)
                })();
                me.0.indexing.store(false, Ordering::SeqCst);
                let _ = tx.send_blocking(Indexing::Done(result));
            })
            .expect("spawn indexing thread");
        Some(rx)
    }

    pub fn covers(roots: &[PathBuf], path: &Path) -> bool {
        roots.iter().any(|r| path.starts_with(r))
    }
}

/// heic, avif and jpeg xl through the desktop's own image loaders (glycin runs
/// each one in a sandbox of its own), for pictures the desktop has not
/// thumbnailed yet.
pub fn decode_with_gnome(path: &Path) -> Option<Decoded> {
    use gtk::gdk_pixbuf::Pixbuf;
    let (_, w, h) = Pixbuf::file_info(path)?;
    let pixbuf = Pixbuf::from_file_at_scale(path, 512, 512, true).ok()?;
    let pixbuf = pixbuf.apply_embedded_orientation().unwrap_or(pixbuf);
    let (pw, ph) = (usize::try_from(pixbuf.width()).ok()?, usize::try_from(pixbuf.height()).ok()?);
    let channels = usize::try_from(pixbuf.n_channels()).ok()?;
    let stride = usize::try_from(pixbuf.rowstride()).ok()?;
    let bytes = pixbuf.read_pixel_bytes();
    let mut rgb = Vec::with_capacity(pw * ph * 3);
    for row in bytes.chunks(stride).take(ph) {
        for px in row.get(..pw * channels)?.chunks_exact(channels) {
            let a = if channels == 4 { u16::from(px[3]) } else { 255 };
            rgb.extend(px[..3].iter().map(|&c| ((u16::from(c) * a + 255 * (255 - a)) / 255) as u8));
        }
    }
    let image = RgbImage::from_raw(u32::try_from(pw).ok()?, u32::try_from(ph).ok()?, rgb)?;
    let (w, h) = (w.unsigned_abs(), h.unsigned_abs());
    // the original size, turned like the picture
    let (width, height) = if (pw > ph) == (w > h) { (w, h) } else { (h, w) };
    Some(Decoded { image, width, height })
}

/// runs `f` on the main loop once `rx` yields, for each event.
pub fn on_events<T: 'static>(rx: async_channel::Receiver<T>, f: impl Fn(T) + 'static) {
    glib::spawn_future_local(async move {
        while let Ok(event) = rx.recv().await {
            f(event);
        }
    });
}
