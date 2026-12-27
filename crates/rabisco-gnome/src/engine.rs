//! the search engine behind the ui: one library, one query model, and
//! background indexing that never blocks the main loop.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use gettextrs::gettext;
use gtk::{gio, glib};
use rabisco_core::RgbImage;
use rabisco_library::decode::Decoded;
use rabisco_library::{Found, Library, Progress, Request, Stats, xdg};
use rabisco_model::Model;

use crate::canvas::Drawing;

/// idle time after which the encoders' memory goes back to the system.
const UNLOAD_AFTER: Duration = Duration::from_secs(90);
/// how long closing may wait for the pictures described so far to be saved.
const SAVE_WITHIN: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub enum Indexing {
    Progress(Progress),
    Done(Result<Stats, String>),
}

struct Inner {
    library: Library,
    model: Model,
    model_dir: PathBuf,
    indexing: Mutex<IndexQueue>,
    /// signalled when no run is left.
    idle: Condvar,
    closing: AtomicBool,
    listener: Mutex<Option<async_channel::Sender<Indexing>>>,
    unload: Mutex<Option<glib::SourceId>>,
}

struct Refresh {
    roots: Vec<PathBuf>,
    forgotten: Vec<PathBuf>,
}

#[derive(Default)]
struct IndexQueue {
    running: bool,
    pending: Option<Refresh>,
    forgotten: Vec<PathBuf>,
}

impl IndexQueue {
    /// Keep the newest folder selection, including removals made while busy.
    fn submit(&mut self, roots: Vec<PathBuf>) -> Option<Refresh> {
        self.pending = Some(Refresh { roots, forgotten: Vec::new() });
        if self.running { None } else { self.next() }
    }

    fn next(&mut self) -> Option<Refresh> {
        self.running = self.pending.is_some();
        let mut job = self.pending.take()?;
        job.forgotten = std::mem::take(&mut self.forgotten);
        Some(job)
    }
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
            .ok_or_else(|| gettext("The image model is not installed."))?;
        // interactive queries use a few threads, and indexing gets its own model.
        let model = Model::open(&model_dir, threads().min(4)).map_err(|e| e.to_string())?;
        let library = Library::open(xdg::cache_dir(), Some(xdg::thumbnails_dir()))
            .map_err(|e| e.to_string())?
            .with_host_paths(crate::portal::host_path)
            .with_decoder(Box::new(decode_with_gnome));
        Ok(Self(Arc::new(Inner {
            library,
            model,
            model_dir,
            indexing: Mutex::default(),
            idle: Condvar::new(),
            closing: AtomicBool::new(false),
            listener: Mutex::default(),
            unload: Mutex::default(),
        })))
    }

    fn queue(&self) -> MutexGuard<'_, IndexQueue> {
        self.0.indexing.lock().expect("index queue")
    }

    pub fn count(&self, scope: Option<&PathBuf>) -> usize {
        match scope {
            Some(folder) => self.0.library.count_in(std::slice::from_ref(folder)),
            None => self.0.library.count_in(&crate::config::folders()),
        }
    }

    pub fn is_searchable(&self, path: &Path) -> bool {
        Self::covers(&crate::config::folders(), path) && self.0.library.contains(path)
    }

    /// A Shell metadata or activation request can arrive after a rename or
    /// another writer's refresh. Keep filesystem work off the main loop.
    pub async fn verify(&self, mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
        let me = self.clone();
        let folders = crate::config::folders();
        let mut valid = gio::spawn_blocking(move || {
            if let Err(e) = me.0.library.reload() {
                tracing::warn!("cannot reload index: {e}");
                return Vec::new();
            }
            paths.retain(|path| {
                Self::covers(&folders, path) && me.0.library.contains(path) && rabisco_library::scan::available(path)
            });
            paths
        })
        .await
        .unwrap_or_default();
        valid.retain(|path| self.is_searchable(path));
        valid
    }

    pub fn has_text(&self) -> bool {
        self.0.model.has_text()
    }

    pub fn is_indexing(&self) -> bool {
        self.queue().running
    }

    /// stops searching the pictures under `folder`. the next refresh drops
    /// them, so this never races an indexing run.
    pub fn forget(&self, folder: PathBuf) {
        self.queue().forgotten.push(folder);
    }

    pub async fn search(&self, mut request: Request, drawing: Option<Drawing>, k: usize) -> Result<Vec<Found>, String> {
        self.unload_later(false);
        let me = self.clone();
        let folders = crate::config::folders();
        let found = gio::spawn_blocking(move || {
            request.sketch = drawing.map(Drawing::render);
            me.0.library.search_with_folders(&me.0.model, &request, Some(&folders), k).map_err(|e| e.to_string())
        })
        .await
        .unwrap_or_else(|_| Err("search thread panicked".to_owned()));
        self.unload_later(true);
        found
    }

    /// (re)starts the wait after which the inference sessions give their memory
    /// back, whoever searched: the window or the shell. they reload on use.
    fn unload_later(&self, start: bool) {
        let mut timer = self.0.unload.lock().expect("unload timer");
        if let Some(id) = timer.take() {
            id.remove();
        }
        if start {
            let me = self.clone();
            *timer = Some(glib::timeout_add_local_once(UNLOAD_AFTER, move || {
                me.0.unload.lock().expect("unload timer").take();
                drop(gio::spawn_blocking(move || me.0.model.unload()));
            }));
        }
    }

    /// Decode on a worker so the caller can also resize off the main loop.
    pub fn load_preview(&self, path: &Path) -> Option<RgbImage> {
        self.0.library.preview(path).ok()
    }

    /// what indexing reports from now on, whichever request started it. only the
    /// last caller hears it.
    pub fn events(&self) -> async_channel::Receiver<Indexing> {
        let (tx, rx) = async_channel::unbounded();
        self.0.listener.lock().expect("listener").replace(tx);
        rx
    }

    fn report(&self, event: Indexing) {
        if let Some(listener) = &*self.0.listener.lock().expect("listener") {
            let _ = listener.send_blocking(event);
        }
    }

    /// Index in the background. A new request during a scan gets the next turn.
    pub fn refresh(&self, roots: Vec<PathBuf>) {
        let Some(mut job) = self.queue().submit(roots) else { return };
        let me = self.clone();
        std::thread::Builder::new()
            .name("rabisco-index".into())
            .spawn(move || {
                yield_to_desktop();
                loop {
                    let result = me.index(&job);
                    let next = me.queue().next();
                    me.report(Indexing::Done(result));
                    let Some(next) = next else { break };
                    job = next;
                }
                me.0.idle.notify_all();
                rabisco_model::release_memory();
            })
            .expect("spawn indexing thread");
    }

    /// stops indexing and waits until the pictures described so far are saved.
    pub fn close(&self) {
        self.0.closing.store(true, Ordering::Relaxed);
        drop(self.0.idle.wait_timeout_while(self.queue(), SAVE_WITHIN, |queue| queue.running));
    }

    fn index(&self, job: &Refresh) -> Result<Stats, String> {
        let mut dropped = 0;
        for folder in &job.forgotten {
            dropped += self.0.library.forget(folder, &job.roots).map_err(|e| e.to_string())?;
        }
        if self.0.closing.load(Ordering::Relaxed) {
            return Ok(Stats::default());
        }
        // A separate model keeps interactive queries independent of indexing.
        let model = Model::open(&self.0.model_dir, threads()).map_err(|e| e.to_string())?;
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads())
            .thread_name(|i| format!("rabisco-decode-{i}"))
            .start_handler(|_| yield_to_desktop())
            .build()
            .map_err(|e| e.to_string())?;
        let progress = |p: Progress| self.report(Indexing::Progress(p));
        let mut stats = pool
            .install(|| self.0.library.refresh(&model, &job.roots, &progress, &self.0.closing))
            .map_err(|e| e.to_string())?;
        stats.removed += dropped;
        Ok(stats)
    }

    pub fn covers(roots: &[PathBuf], path: &Path) -> bool {
        roots.iter().any(|r| path.starts_with(r))
    }
}

/// Read additional formats through the desktop's sandboxed image loaders
/// when there is no thumbnail yet.
pub fn decode_with_gnome(path: &Path) -> Option<Decoded> {
    use gtk::gdk_pixbuf::Pixbuf;
    let (_, w, h) = Pixbuf::file_info(path)?;
    if u64::from(w.unsigned_abs()) * u64::from(h.unsigned_abs()) > rabisco_library::decode::MAX_PIXELS {
        return None;
    }
    let pixbuf = Pixbuf::from_file_at_scale(path, 512, 512, true)
        .inspect_err(|e| tracing::debug!("GNOME image loader: {e}"))
        .ok()?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_busy_indexer_keeps_the_latest_selection_and_all_removals() {
        let mut queue = IndexQueue::default();
        let first = queue.submit(vec!["/a".into()]).unwrap();
        queue.forgotten.push("/a".into());
        assert!(queue.submit(vec!["/b".into()]).is_none());
        queue.forgotten.push("/b".into());
        assert!(queue.submit(vec!["/c".into()]).is_none());
        assert_eq!(first.forgotten, Vec::<PathBuf>::new());
        let next = queue.next().unwrap();
        assert_eq!(next.roots, [PathBuf::from("/c")]);
        assert_eq!(next.forgotten, [PathBuf::from("/a"), PathBuf::from("/b")]);
        assert!(queue.next().is_none());
        assert!(!queue.running);
    }
}
