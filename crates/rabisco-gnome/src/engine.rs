//! The search engine behind the UI: one library, one query model, and
//! background indexing that never blocks the main loop.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use gtk::{gio, glib};
use rabisco_core::RgbImage;
use rabisco_library::{Found, Library, Progress, Request, Stats, xdg};
use rabisco_model::Model;

/// Events from a background refresh.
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
}

/// Cheap to clone; all clones share the same library and model.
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

impl Engine {
    pub fn open() -> Result<Self, String> {
        let model_dir = xdg::model_dir(rabisco_library::DEFAULT_MODEL)
            .ok_or_else(|| "The image model is not installed.".to_owned())?;
        // Interactive queries use a few threads; indexing gets its own model.
        let model = Model::open(&model_dir, threads().min(4)).map_err(|e| e.to_string())?;
        let library = Library::open(xdg::cache_dir(), Some(xdg::thumbnails_dir())).map_err(|e| e.to_string())?;
        Ok(Self(Arc::new(Inner { library, model, model_dir, indexing: AtomicBool::new(false) })))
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

    /// Searches on a worker thread.
    pub async fn search(&self, request: Request, k: usize) -> Result<Vec<Found>, String> {
        let me = self.clone();
        gio::spawn_blocking(move || me.0.library.search(&me.0.model, &request, k).map_err(|e| e.to_string()))
            .await
            .unwrap_or_else(|_| Err("search thread panicked".to_owned()))
    }

    /// A small upright copy of a picture, decoded on a worker thread.
    pub async fn preview(&self, path: PathBuf) -> Option<RgbImage> {
        let me = self.clone();
        gio::spawn_blocking(move || me.0.library.preview(&path).ok()).await.ok().flatten()
    }

    /// Releases the inference sessions (they reload on the next search) and
    /// hands the freed memory back to the system.
    pub fn unload(&self) {
        self.0.model.unload();
        // glibc keeps freed blocks in its heap until asked to trim them.
        #[cfg(all(target_os = "linux", target_env = "gnu"))]
        // SAFETY: malloc_trim only returns unused pages; it is thread-safe.
        unsafe {
            libc::malloc_trim(0);
        }
        tracing::debug!("encoders unloaded");
    }

    /// Brings the index up to date with `roots` in the background. Returns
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
                let result = (|| {
                    // A separate model, dropped when done, so indexing never
                    // queues behind interactive searches (and vice versa).
                    let model = Model::open(&me.0.model_dir, threads()).map_err(|e| e.to_string())?;
                    let progress = |p: Progress| {
                        let _ = tx.send_blocking(Indexing::Progress(p));
                    };
                    me.0.library.refresh(&model, &roots, &progress, &AtomicBool::new(false)).map_err(|e| e.to_string())
                })();
                me.0.indexing.store(false, Ordering::SeqCst);
                let _ = tx.send_blocking(Indexing::Done(result));
            })
            .expect("spawn indexing thread");
        Some(rx)
    }

    /// Whether `path` is inside one of `roots`.
    pub fn covers(roots: &[PathBuf], path: &Path) -> bool {
        roots.iter().any(|r| path.starts_with(r))
    }
}

/// Runs `f` on the main loop once `rx` yields, for each event.
pub fn on_events<T: 'static>(rx: async_channel::Receiver<T>, f: impl Fn(T) + 'static) {
    glib::spawn_future_local(async move {
        while let Ok(event) = rx.recv().await {
            f(event);
        }
    });
}
