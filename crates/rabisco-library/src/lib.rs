//! a picture library on disk: incremental indexing and search.
//!
//! the index is a single memory-mapped file. refreshing never edits it in
//! place: unchanged pictures are copied over from the current snapshot, new
//! or modified ones are described, and the result atomically replaces the old
//! file. readers keep searching their snapshot the whole time.

pub mod decode;
pub mod scan;
pub mod thumbnails;
pub mod xdg;

use std::collections::HashMap;
use std::fs::File;
use std::io::BufWriter;
use std::ops::Range;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Instant;

use memmap2::Mmap;
use rabisco_core::{
    ColorGrid, ColorQuery, Hit, Index, IndexBuilder, IndexError, Meta, Probe, Query, RgbImage, RgbaImage, ShapeMap,
    ShapeQuery, Signature,
};
use rabisco_model::{Model, ModelError};
use rayon::prelude::*;
use tempfile::NamedTempFile;

/// the encoder shipped with rabisco (see `ml/` for how it is built).
pub const DEFAULT_MODEL: &str = "siglip2-b32-256-w8-t6";
/// The window displays this many matches and asks for one more to detect overflow.
pub const WINDOW_RESULTS: usize = 120;

const INDEX_FILE: &str = "index.rbx";
/// pictures described between progress reports (one encoder batch).
const BATCH: usize = 16;
/// during long runs, the least time between two checkpoints…
const CHECKPOINT_SECS: u64 = 20;
/// …and the share of new pictures that makes one worth it, as each rewrites the
/// whole index: 1 in 10 keeps all of them together near ten times its size.
const CHECKPOINT_SHARE: usize = 10;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Index(#[from] IndexError),
    #[error(transparent)]
    Model(#[from] ModelError),
    #[error(transparent)]
    Decode(#[from] decode::DecodeError),
    #[error(
        "image encoder changed: refresh all indexed folders together with readable pictures or use a separate index directory"
    )]
    PartialMigration,
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// how much each cue counts. defaults come from the benchmarks in `docs/`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weights {
    pub semantic: f32,
    pub shape: f32,
    pub color: f32,
    pub text: f32,
}

impl Default for Weights {
    fn default() -> Self {
        Self { semantic: 1.0, shape: 0.3, color: 1.0, text: 1.0 }
    }
}

/// what to look for. any combination works.
#[derive(Clone, Debug, Default)]
pub struct Request {
    /// a drawing with transparent paper (straight alpha).
    pub sketch: Option<RgbaImage>,
    pub example: Option<RgbImage>,
    /// the file `example` came from, when there is one.
    pub example_path: Option<PathBuf>,
    pub text: Option<String>,
    pub scope: Option<PathBuf>,
    pub weights: Weights,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub path: PathBuf,
    pub score: f32,
    /// how close to the example picture, `0..=1`, only for "more like this".
    pub similarity: Option<f32>,
    pub meta: Meta,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Rows in the published index, including pictures on disconnected drives.
    pub pictures: usize,
    pub described: usize,
    pub reused: usize,
    pub removed: usize,
    pub failed: usize,
}

type Snapshot = Arc<Index<Mmap>>;

/// reads formats this crate cannot (heic, avif, jpeg xl), lent by the app.
pub type Decoder = dyn Fn(&Path) -> Option<decode::Decoded> + Send + Sync;

pub struct Library {
    dir: PathBuf,
    thumbnails: Option<PathBuf>,
    host_path: fn(&Path) -> PathBuf,
    decoder: Option<Box<Decoder>>,
    /// Serialises reloads without blocking searches that already hold a snapshot.
    identity: Mutex<Option<(u64, u64)>>,
    snapshot: RwLock<Option<Snapshot>>,
}

impl std::fmt::Debug for Library {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Library").field("dir", &self.dir).field("pictures", &self.len()).finish_non_exhaustive()
    }
}

impl Library {
    /// opens (or prepares) the library stored in `dir`. desktop thumbnails are
    /// read from `thumbnails` (usually `$XDG_CACHE_HOME/thumbnails`).
    pub fn open(dir: impl Into<PathBuf>, thumbnails: Option<PathBuf>) -> Result<Self> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir)?;
        let library = Self {
            dir,
            thumbnails,
            host_path: Path::to_path_buf,
            decoder: None,
            identity: Mutex::new(None),
            snapshot: RwLock::new(None),
        };
        library.reload()?;
        Ok(library)
    }

    /// thumbnails are named after where the desktop sees a picture, which is not
    /// where a sandboxed app does.
    #[must_use]
    pub fn with_host_paths(mut self, host_path: fn(&Path) -> PathBuf) -> Self {
        self.host_path = host_path;
        self
    }

    /// reads the formats left to desktop thumbnails when there is none yet.
    #[must_use]
    pub fn with_decoder(mut self, decoder: Box<Decoder>) -> Self {
        self.decoder = Some(decoder);
        self
    }

    /// Pick up an atomic replacement by another process. Check the opened
    /// file itself so a concurrent rename cannot mislabel a mapping.
    pub fn reload(&self) -> Result<()> {
        let mut identity = self.identity.lock().expect("reload lock");
        let path = self.dir.join(INDEX_FILE);
        let (next, snapshot) = match File::open(&path) {
            Ok(file) => {
                let meta = file.metadata()?;
                let key = (meta.dev(), meta.ino());
                if *identity == Some(key) {
                    return Ok(());
                }
                // SAFETY: index files are only ever replaced by rename, never
                // modified in place, so the mapping stays valid and immutable.
                let map = unsafe { Mmap::map(&file)? };
                match Index::open(map) {
                    Ok(index) => (Some(key), Some(Arc::new(index))),
                    // A different release can still read these pictures.
                    // Treating its cache as empty would let even a one-folder
                    // refresh replace the entire library.
                    Err(e @ (IndexError::Version(_) | IndexError::Layout)) => return Err(e.into()),
                    Err(e) => {
                        tracing::warn!("discarding index {}: {e}", path.display());
                        (None, None)
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (None, None),
            Err(e) => return Err(e.into()),
        };
        *self.snapshot.write().expect("snapshot lock") = snapshot;
        *identity = next;
        Ok(())
    }

    fn snapshot(&self) -> Option<Snapshot> {
        self.snapshot.read().expect("snapshot lock").clone()
    }

    /// Serialise CLI and background writers on a stable inode. The index
    /// itself changes inode at every checkpoint. Readers never take the lock.
    fn begin_write(&self) -> Result<File> {
        let directory = File::open(&self.dir)?;
        directory.lock()?;
        self.reload()?;
        Ok(directory)
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.snapshot().map_or(0, |s| s.len())
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Count only the selected folders, even when the shared index also holds
    /// pictures from the command line or a one-off folder search.
    #[must_use]
    pub fn count_in(&self, folders: &[PathBuf]) -> usize {
        self.snapshot().map_or(0, |index| folder_ranges(&index, folders).map(|r| r.len()).sum())
    }

    #[must_use]
    pub fn contains(&self, path: &Path) -> bool {
        self.snapshot().is_some_and(|index| index.find(path.as_os_str().as_bytes()).is_some())
    }

    /// Whether this snapshot still describes the readable file at `path`.
    #[must_use]
    pub fn is_current(&self, path: &Path) -> bool {
        let Some(index) = self.snapshot() else { return false };
        index.find(path.as_os_str().as_bytes()).is_some_and(|i| scan::current(path, &index.meta(i)))
    }

    /// brings the index up to date with the pictures under `roots`.
    ///
    /// Only a successful walk can establish a deletion. Entries outside
    /// `roots` or under inaccessible paths stay indexed until refreshed or
    /// explicitly forgotten. `progress` is called after
    /// every batch. setting `cancel` stops early but keeps the work done so far.
    pub fn refresh(
        &self,
        model: &Model,
        roots: &[PathBuf],
        progress: &(dyn Fn(Progress) + Sync),
        cancel: &AtomicBool,
    ) -> Result<Stats> {
        let _writer = self.begin_write()?;
        let scan::Inventory { found, unavailable } = scan::inventory(roots);
        let keep =
            |path: &Path| !roots.iter().any(|r| path.starts_with(r)) || unavailable.iter().any(|r| path.starts_with(r));
        let mut stats = self.reconcile(model, found, &keep, progress, cancel)?;
        stats.failed += unavailable.len();
        Ok(stats)
    }

    /// drops the pictures under `folder` that no folder in `keep` covers, so a
    /// folder taken off the list leaves the results even while its files stay.
    /// reads no picture. returns how many were dropped.
    pub fn forget(&self, folder: &Path, keep: &[PathBuf]) -> Result<usize> {
        let _writer = self.begin_write()?;
        let Some(old) = self.snapshot() else { return Ok(0) };
        let within = |id: &[u8], dir: &Path| Path::new(std::ffi::OsStr::from_bytes(id)).starts_with(dir);
        let mut builder = IndexBuilder::new(old.model(), old.dim());
        let mut dropped = 0;
        for i in 0..old.len() {
            let id = old.id(i);
            if within(id, folder) && !keep.iter().any(|k| within(id, k)) {
                dropped += 1;
            } else {
                builder.push_existing(&old, i);
            }
        }
        if dropped > 0 {
            self.commit(builder)?;
        }
        Ok(dropped)
    }

    /// makes the index hold exactly `files` (used by benchmarks and tests).
    pub fn index_files(
        &self,
        model: &Model,
        files: &[PathBuf],
        progress: &(dyn Fn(Progress) + Sync),
        cancel: &AtomicBool,
    ) -> Result<Stats> {
        let _writer = self.begin_write()?;
        let found = files.iter().filter_map(|p| scan::stat(p).map(|m| (p.clone(), m))).collect();
        self.reconcile(model, found, &|_| false, progress, cancel)
    }

    /// `keep` tells which indexed pictures stay although they are not in `found`.
    fn reconcile(
        &self,
        model: &Model,
        found: Vec<(PathBuf, Meta)>,
        keep: &dyn Fn(&Path) -> bool,
        progress: &(dyn Fn(Progress) + Sync),
        cancel: &AtomicBool,
    ) -> Result<Stats> {
        let model_id = model.spec().index_id();
        let old = self.snapshot();
        let compatible = old.as_ref().is_some_and(|o| o.model() == model_id && o.dim() == model.spec().dim);
        let migrating = !compatible && old.as_ref().is_some_and(|o| !o.is_empty());

        let mut stats = Stats::default();
        // Keep old rows for changed pictures until their replacements are ready.
        // In particular, a checkpoint or cancellation must not erase the tail.
        let mut pending = HashMap::new();
        let mut kept = vec![false; old.as_ref().map_or(0, |o| o.len())];
        let mut reuse = Vec::with_capacity(kept.len());
        let mut todo = Vec::new();
        for (path, meta) in found {
            let id = path.as_os_str().as_bytes();
            let previous = old.as_ref().and_then(|o| o.find(id).map(|i| (o, i)));
            let mut use_thumbnail = true;
            if let Some((o, i)) = previous {
                kept[i] = true;
                let before = o.meta(i);
                if compatible && scan::unchanged(&before, &meta) {
                    reuse.push(i);
                    continue;
                }
                // A thumbnail cannot certify a second edit within the same
                // whole second, even if the two versions have equal sizes.
                use_thumbnail = before.mtime != meta.mtime || scan::same_version(&before, &meta);
                if migrating && File::open(&path).is_err() {
                    return Err(Error::PartialMigration);
                }
                pending.insert(o.id(i), i);
            }
            todo.push((path, meta, use_thumbnail));
        }
        if let Some(o) = &old {
            for (i, kept) in kept.iter_mut().enumerate() {
                if !*kept && keep(Path::new(std::ffi::OsStr::from_bytes(o.id(i)))) {
                    // A single index cannot mix vectors from different encoders.
                    if migrating {
                        return Err(Error::PartialMigration);
                    }
                    reuse.push(i);
                    *kept = true;
                }
            }
        }
        stats.removed = kept.iter().filter(|k| !**k).count();
        stats.reused = reuse.len();

        let total = todo.len();
        progress(Progress { done: 0, total });
        // Older versions wrote indexes readable by everyone.
        let private = compatible && self.dir.join(INDEX_FILE).metadata()?.mode() & 0o777 == 0o600;
        // copied into memory only once there is something to add or drop.
        let start = || {
            let mut builder = IndexBuilder::new(model_id, model.spec().dim);
            if let Some(o) = &old {
                for &i in &reuse {
                    builder.push_existing(o, i);
                }
            }
            builder
        };
        let include_pending = |rows: &mut IndexBuilder, pending: &HashMap<&[u8], usize>| {
            if let Some(o) = &old {
                for &i in pending.values() {
                    rows.push_existing(o, i);
                }
            }
        };
        let mut builder: Option<IndexBuilder> = None;
        let (mut checkpoint, mut saved) = (Instant::now(), 0);
        for (n, batch) in todo.chunks(BATCH).enumerate() {
            let decoded: Vec<_> = batch
                .par_iter()
                .map(|(path, meta, use_thumbnail)| {
                    (!cancel.load(Ordering::Relaxed)).then(|| {
                        let mut result = self.load(path, *use_thumbnail);
                        // The scan may have finished minutes ago. Never attach
                        // the bytes just decoded to a different file version.
                        if !scan::current(path, meta) {
                            result = Err(decode::DecodeError::Changed.into());
                        }
                        (path, meta, result)
                    })
                })
                .while_some()
                .collect();
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let ok: Vec<_> = decoded.iter().filter_map(|(p, m, d)| d.as_ref().ok().map(|d| (p, m, d))).collect();
            stats.failed += decoded.len() - ok.len();
            for (path, _, result) in &decoded {
                let id = path.as_os_str().as_bytes();
                if let Err(err) = result {
                    tracing::debug!("skipping {}: {err}", path.display());
                    if migrating && pending.contains_key(id) {
                        return Err(Error::PartialMigration);
                    }
                    if matches!(err, Error::Decode(e) if e.retryable()) {
                        continue;
                    }
                }
                if pending.remove(id).is_some() && result.is_err() {
                    stats.removed += 1;
                }
            }
            let images: Vec<&RgbImage> = ok.iter().map(|(_, _, d)| &d.image).collect();
            let embeddings = model.embed_photos(&images)?;
            if embeddings.len() != images.len() {
                return Err(ModelError::Invalid("wrong number of photo embeddings").into());
            }
            let described: Vec<_> = ok
                .par_iter()
                .zip(embeddings)
                .map(|((path, meta, d), semantic)| {
                    let sig =
                        Signature { semantic, shape: ShapeMap::of_photo(&d.image), color: ColorGrid::of(&d.image) };
                    let meta = Meta { width: d.width, height: d.height, ..***meta };
                    (path, meta, sig)
                })
                .collect();
            stats.described += described.len();
            progress(Progress { done: ((n + 1) * BATCH).min(total), total });
            if described.is_empty() {
                continue;
            }
            let rows = builder.get_or_insert_with(start);
            for (path, meta, sig) in &described {
                rows.push(path.as_os_str().as_bytes(), *meta, sig);
            }
            let grown = (stats.described - saved) * CHECKPOINT_SHARE >= rows.len();
            if !migrating && grown && checkpoint.elapsed().as_secs() >= CHECKPOINT_SECS && (n + 1) * BATCH < total {
                // let searches see partial results during a long first run.
                include_pending(rows, &pending);
                builder = builder.map(|b| self.commit_and_continue(b, &pending)).transpose()?;
                (checkpoint, saved) = (Instant::now(), stats.described);
            }
        }
        // unreadable pictures come back every time. alone, they change nothing.
        stats.reused += pending.len();
        if migrating && (stats.described == 0 || !pending.is_empty() || cancel.load(Ordering::Relaxed)) {
            // Keep the previous index intact until the entire migration is ready.
            return Err(Error::PartialMigration);
        }
        if builder.is_some() || stats.removed > 0 || !private {
            let mut rows = builder.unwrap_or_else(start);
            include_pending(&mut rows, &pending);
            self.commit(rows)?;
        }
        stats.pictures = self.len();
        Ok(stats)
    }

    fn commit_and_continue(&self, builder: IndexBuilder, pending: &HashMap<&[u8], usize>) -> Result<IndexBuilder> {
        let (model, dim) = (builder.model().to_owned(), builder.dim());
        self.commit(builder)?;
        let snapshot = self.snapshot().expect("just committed");
        let mut next = IndexBuilder::new(&model, dim);
        for i in 0..snapshot.len() {
            if !pending.contains_key(snapshot.id(i)) {
                next.push_existing(&snapshot, i);
            }
        }
        Ok(next)
    }

    fn commit(&self, builder: IndexBuilder) -> Result<()> {
        // Never share a temporary inode with another process. A rename by
        // either writer must leave every reader's mapping immutable.
        let tmp = NamedTempFile::new_in(&self.dir)?;
        builder.write(&mut BufWriter::new(tmp.as_file()))?;
        tmp.as_file().sync_all()?;
        tmp.persist(self.dir.join(INDEX_FILE)).map_err(|e| e.error)?;
        self.reload()
    }

    /// decodes a picture, preferring a fresh desktop thumbnail.
    fn load(&self, path: &Path, use_thumbnail: bool) -> Result<decode::Decoded> {
        if use_thumbnail
            && let Some(cache) = self.thumbnails.as_deref()
            && let Some((_, image)) = thumbnails::lookup(cache, path, &(self.host_path)(path))
        {
            let (width, height) = decode::dimensions(path).unwrap_or((image.width(), image.height()));
            return Ok(decode::Decoded { image, width, height });
        }
        if scan::needs_thumbnail(path) {
            // a phone photo is ~12 mp, so budget it like a full-size decode
            let _share = decode::Share::take(48_000_000)?;
            let decoded = self.decoder.as_ref().and_then(|d| d(path)).ok_or(decode::DecodeError::Unsupported)?;
            return Ok(decode::Decoded { image: decode::shrink(decoded.image), ..decoded });
        }
        Ok(decode::load(path)?)
    }

    /// a small upright copy of `path` for display (shortest side ≈ 256 px).
    pub fn preview(&self, path: &Path) -> Result<RgbImage> {
        Ok(self.load(path, true)?.image)
    }

    pub fn search(&self, model: &Model, request: &Request, k: usize) -> Result<Vec<Found>> {
        self.search_with_folders(model, request, None, k)
    }

    /// An explicit scope takes precedence over the default folders. Without
    /// either, the command line searches the entire index. The pictures of a
    /// folder that is not there wait in the index, out of the results.
    pub fn search_with_folders(
        &self,
        model: &Model,
        request: &Request,
        defaults: Option<&[PathBuf]>,
        k: usize,
    ) -> Result<Vec<Found>> {
        self.reload()?;
        let Some(index) = self.snapshot() else { return Ok(Vec::new()) };
        if index.model() != model.spec().index_id() || index.dim() != model.spec().dim {
            return Err(IndexError::Layout.into());
        }
        let folders = request.scope.as_ref().map(std::slice::from_ref).or(defaults);
        let candidates = folders.map_or_else(|| (0..index.len() as u32).collect(), |dirs| reachable(&index, dirs));
        if k == 0 || candidates.is_empty() {
            return Ok(Vec::new());
        }
        let mut query = build_query(model, request)?;
        // an indexed picture is its own 100%, even if a newer thumbnail now
        // decodes slightly differently from the one it was indexed from
        let original = if query.reference.is_some()
            && let Some(path) = request.example_path.as_deref()
            && let Some(own) = Self::indexed(&index, path)
        {
            query.reference = Some(own);
            Some(path)
        } else {
            None
        };
        let mut hits = Self::rank_current(&index, &query, candidates, k);
        // A one-photo folder or a tie has no score spread. Only the verified
        // original is known to match itself without dividing by its score.
        if let Some(path) = original
            && let Some(hit) = hits.iter_mut().find(|hit| hit.path == path)
        {
            hit.similarity.get_or_insert(1.0);
        }
        Ok(hits)
    }

    /// Each cue is normalised over all candidates. Even a stale row below
    /// the cutoff can change the order and percentages of the visible hits.
    fn rank_current(index: &Index<Mmap>, query: &Query, candidates: Vec<u32>, k: usize) -> Vec<Found> {
        if query.is_empty() || k == 0 {
            return Vec::new();
        }
        let current = |&id: &u32| {
            let i = id as usize;
            let path = Path::new(std::ffi::OsStr::from_bytes(index.id(i)));
            !path.components().any(|c| c == std::path::Component::ParentDir) && scan::current(path, &index.meta(i))
        };
        let mut live: Vec<_> = candidates.into_par_iter().with_min_len(128).filter(current).collect();
        let visible = |hit: &Found| scan::current(&hit.path, &hit.meta);
        let hits: Vec<_> = Self::rank(index, query, Some(&live), k).collect();
        if hits.iter().all(visible) {
            return hits;
        }
        // A file disappeared during ranking. Refill once, reusing the query
        // and recomputing the statistics without the missing pictures.
        live.retain(current);
        Self::rank(index, query, Some(&live), k).filter(visible).collect()
    }

    /// `path` as indexed, unless the file changed since.
    fn indexed(index: &Index<Mmap>, path: &Path) -> Option<Signature> {
        let i = index.find(path.as_os_str().as_bytes())?;
        let now = scan::stat(path)?;
        scan::unchanged(&index.meta(i), &now).then(|| index.signature(i))
    }

    /// Rank a fixed snapshot without filesystem checks (offline benchmarks).
    #[must_use]
    pub fn run(&self, query: &Query, scope: Option<&Path>, k: usize) -> Vec<Found> {
        let Some(index) = self.snapshot() else { return Vec::new() };
        let candidates = scope.map(|scope| scope_range(&index, scope).collect::<Vec<_>>());
        Self::rank(&index, query, candidates.as_deref(), k).collect()
    }

    fn rank(index: &Index<Mmap>, query: &Query, candidates: Option<&[u32]>, k: usize) -> impl Iterator<Item = Found> {
        let hits: Vec<Hit> = query.run(index, candidates, k);
        hits.into_iter().map(|h| Found {
            path: PathBuf::from(std::ffi::OsStr::from_bytes(index.id(h.index))),
            score: h.score,
            similarity: h.similarity,
            meta: index.meta(h.index),
        })
    }

    #[must_use]
    pub fn index_bytes(&self) -> u64 {
        std::fs::metadata(self.dir.join(INDEX_FILE)).map_or(0, |m| m.len())
    }
}

/// Reject text that the tokenizer would turn into just padding and EOS.
#[must_use]
pub fn has_text_terms(text: &str) -> bool {
    !rabisco_model::canonicalize(text).is_empty()
}

pub fn build_query(model: &Model, request: &Request) -> Result<Query> {
    let w = request.weights;
    let text = request.text.as_deref().filter(|t| w.text != 0.0 && has_text_terms(t));
    if text.is_some() && !model.has_text() {
        return Err(ModelError::NoText.into());
    }
    let mut query = Query::default();
    if let Some(sketch) = &request.sketch {
        let shape = ShapeMap::of_sketch(sketch);
        let color = ColorQuery::of_sketch(sketch);
        if w.semantic != 0.0 && (shape.is_some() || color.is_some()) {
            let embedding = model.embed_sketch(&sketch.on_paper())?;
            query.probes.push(Probe { embedding, weight: w.semantic });
        }
        query.shape = shape.filter(|_| w.shape != 0.0).map(|s| (ShapeQuery::new(s), w.shape));
        query.color = color.filter(|_| w.color != 0.0).map(|c| {
            // confidence grows with the painted area.
            let weight = w.color * (c.coverage() * 4.0).min(1.0);
            (c, weight)
        });
    }
    if let Some(example) = &request.example {
        let only_photo = query.is_empty() && text.is_none();
        let mut embedding = Vec::new();
        if w.semantic != 0.0 {
            embedding = model.embed_example(example)?;
            query.probes.push(Probe { embedding: embedding.clone(), weight: w.semantic * 2.0 });
        }
        let shape = ShapeMap::of_photo(example);
        if w.shape != 0.0 {
            query.shape.get_or_insert_with(|| (ShapeQuery::new(shape), w.shape * 0.5));
        }
        if w.color != 0.0 {
            query.color.get_or_insert_with(|| (ColorQuery::of_photo(example), w.color * 0.5));
        }
        // Disabled or empty cues must not suppress the picture's percentage.
        if only_photo && !query.is_empty() {
            query.reference = Some(Signature { semantic: embedding, shape, color: ColorGrid::of(example) });
        }
    }
    if let Some(text) = text {
        query.probes.push(Probe { embedding: model.embed_text(text)?, weight: w.text });
    }
    Ok(query)
}

/// candidates whose path lies under `scope` (ids are sorted, so it is a range).
fn scope_range<B: AsRef<[u8]>>(index: &Index<B>, scope: &Path) -> Range<u32> {
    let mut prefix = scope.as_os_str().as_bytes().to_vec();
    if prefix.last() != Some(&b'/') {
        prefix.push(b'/');
    }
    let start = partition(index, |id| id < prefix.as_slice());
    let end = partition(index, |id| id < prefix.as_slice() || id.starts_with(&prefix));
    start as u32..end as u32
}

/// the pictures under those of `folders` that are there now.
fn reachable<B: AsRef<[u8]>>(index: &Index<B>, folders: &[PathBuf]) -> Vec<u32> {
    folder_ranges(index, folders.iter().filter(|f| f.exists())).flatten().collect()
}

/// Disjoint ranges in index order, so nested folders never count twice.
fn folder_ranges<'a, B: AsRef<[u8]>>(
    index: &Index<B>,
    folders: impl IntoIterator<Item = &'a PathBuf>,
) -> impl Iterator<Item = Range<u32>> {
    let mut ranges: Vec<_> = folders.into_iter().map(|folder| scope_range(index, folder)).collect();
    ranges.sort_unstable_by_key(|r| r.start);
    let mut end = 0;
    ranges.into_iter().filter_map(move |r| {
        let start = r.start.max(end);
        end = end.max(r.end);
        (start < r.end).then_some(start..r.end)
    })
}

/// first index for which `before` is false (it must be monotonic).
fn partition<B: AsRef<[u8]>>(index: &Index<B>, before: impl Fn(&[u8]) -> bool) -> usize {
    let (mut lo, mut hi) = (0, index.len());
    while lo < hi {
        let mid = usize::midpoint(lo, hi);
        if before(index.id(mid)) { lo = mid + 1 } else { hi = mid }
    }
    lo
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_model(dir: &Path) -> Model {
        model_with_id(dir, "test")
    }

    fn model_with_id(dir: &Path, id: &str) -> Model {
        // A refresh with only unchanged pictures never needs an ONNX session.
        std::fs::write(
            dir.join("model.json"),
            r#"{"id":"$ID","dim":4,"means":{"sketch":[0,0,0,0],"text":[0,0,0,0]},
                "image":{"file":"unused","size":4,"mean":[0,0,0],"std":[1,1,1],
                         "interpolation":"bicubic","resize":"squash"}}"#
                .replace("$ID", id),
        )
        .unwrap();
        Model::open(dir, 1).unwrap()
    }

    #[test]
    fn refresh_keeps_siblings_and_search_counts_only_selected_folders() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path(), None).unwrap();
        let background = Library::open(dir.path(), None).unwrap();
        let model = test_model(dir.path());
        let image = RgbImage::filled(32, 32, [30, 40, 50]);
        let sig = Signature { semantic: vec![0.0; 4], shape: ShapeMap::of_photo(&image), color: ColorGrid::of(&image) };
        let mut builder = IndexBuilder::new("test", 4);
        for name in ["Pictures", "Pictures/trip", "Pictures-extra", "Downloads"] {
            let folder = dir.path().join(name);
            std::fs::create_dir_all(&folder).unwrap();
            let path = folder.join("a.png");
            std::fs::write(&path, b"unchanged").unwrap();
            builder.push(path.as_os_str().as_bytes(), scan::stat(&path).unwrap(), &sig);
        }
        library.commit(builder).unwrap();
        let file = dir.path().join(INDEX_FILE);
        let before = file.metadata().unwrap().ino();
        let pictures = dir.path().join("Pictures");
        let selected = [pictures.join("trip"), dir.path().join("Downloads"), pictures.clone()];
        let stats = background.refresh(&model, &[pictures], &|_| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!(background.len(), 4, "use the other writer's snapshot");
        assert_eq!(file.metadata().unwrap().ino(), before, "no rewrite if nothing changed");
        assert_eq!(stats.reused, 4);
        assert_eq!(stats.removed, 0);
        assert!(library.contains(&dir.path().join("Pictures-extra/a.png")));
        assert_eq!(library.count_in(&selected), 3);
        assert_eq!(library.count_in(&[]), 0);
        let index = library.snapshot().unwrap();
        let paths: Vec<_> = folder_ranges(&index, &selected)
            .flatten()
            .map(|i| Path::new(std::ffi::OsStr::from_bytes(index.id(i as usize))).strip_prefix(dir.path()).unwrap())
            .collect();
        assert_eq!(paths, ["Downloads/a.png", "Pictures/a.png", "Pictures/trip/a.png"].map(Path::new));
        background.forget(&dir.path().join("Downloads"), &[]).unwrap();
        library.forget(&dir.path().join("Pictures-extra"), &[]).unwrap();
        assert_eq!(library.len(), 2, "a second writer must not resurrect forgotten files");
    }

    /// a library holding a picture in each of `folders`, made under `dir`.
    fn library_with(dir: &Path, folders: &[&str]) -> Library {
        let library = Library::open(dir.join("index"), None).unwrap();
        let image = RgbImage::filled(32, 32, [30, 40, 50]);
        let sig = Signature { semantic: vec![0.0; 4], shape: ShapeMap::of_photo(&image), color: ColorGrid::of(&image) };
        let mut builder = IndexBuilder::new("test", 4);
        for folder in folders {
            let path = dir.join(folder).join("a.png");
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"unchanged").unwrap();
            builder.push(path.as_os_str().as_bytes(), scan::stat(&path).unwrap(), &sig);
        }
        library.commit(builder).unwrap();
        library
    }

    #[test]
    fn only_the_indexed_example_gets_a_percentage_when_scores_are_constant() {
        let dir = tempfile::tempdir().unwrap();
        let library = library_with(dir.path(), &["a", "b"]);
        let model = test_model(dir.path());
        let mut request = Request {
            example: Some(RgbImage::filled(32, 32, [30, 40, 50])),
            example_path: Some(dir.path().join("b/a.png")),
            scope: Some(dir.path().join("b")),
            weights: Weights { semantic: 0.0, shape: 0.0, color: 1.0, text: 0.0 },
            ..Request::default()
        };
        let search = |request: &Request| {
            library.search(&model, request, 2).unwrap().into_iter().map(|hit| hit.similarity).collect::<Vec<_>>()
        };
        assert_eq!(search(&request), [Some(1.0)]);
        request.scope = Some(dir.path().join("a"));
        assert_eq!(search(&request), [None]);
        request.scope = None;
        assert_eq!(search(&request), [None, Some(1.0)]);
        request.example_path = None;
        assert_eq!(search(&request), [None, None]);
    }

    #[test]
    fn only_current_pictures_contribute_to_scores_even_below_the_cutoff() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path().join("index"), None).unwrap();
        let mut builder = IndexBuilder::new("test", 2);
        let image = RgbImage::filled(32, 32, [10, 20, 30]);
        let reference =
            Signature { semantic: vec![1.0, 0.0], shape: ShapeMap::of_photo(&image), color: ColorGrid::of(&image) };
        let paths = ["a", "b", "c", "d"].map(|name| dir.path().join(name));
        for (path, x) in paths.iter().zip([0.8_f32, 0.6, 1.0, -1.0]) {
            std::fs::write(path, b"photo").unwrap();
            let sig = Signature { semantic: vec![x, (1.0 - x * x).sqrt()], ..reference.clone() };
            builder.push(path.as_os_str().as_bytes(), scan::stat(path).unwrap(), &sig);
        }
        library.commit(builder).unwrap();
        let index = library.snapshot().unwrap();
        let query = Query {
            probes: vec![Probe { embedding: vec![1.0, 0.0], weight: 1.0 }],
            reference: Some(reference),
            ..Query::default()
        };
        std::fs::remove_file(&paths[2]).unwrap();
        std::fs::write(&paths[3], b"edited").unwrap();
        let expected = Library::rank(&index, &query, Some(&[0, 1]), 1).next().unwrap();
        let hits = Library::rank_current(&index, &query, vec![0, 1, 2, 3], 1);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].path, paths[0]);
        assert_eq!(hits[0].similarity, expected.similarity);
        assert_eq!(hits[0].score.to_bits(), expected.score.to_bits());
        assert_eq!(library.len(), 4, "a query never removes disconnected entries");
    }

    #[test]
    fn an_unplugged_folder_waits_in_the_index_out_of_the_results() {
        let dir = tempfile::tempdir().unwrap();
        let model = test_model(dir.path());
        let library = library_with(dir.path(), &["Pictures", "Drive"]);
        let roots = ["Pictures", "Drive"].map(|f| dir.path().join(f));
        let refresh = || library.refresh(&model, &roots, &|_| {}, &AtomicBool::new(false)).unwrap();
        let results = || reachable(&library.snapshot().unwrap(), &roots).len();
        assert_eq!(results(), 2);

        let unplugged = dir.path().join("unplugged");
        std::fs::rename(&roots[1], &unplugged).unwrap();
        assert_eq!((refresh().removed, library.len(), results()), (0, 2, 1));

        std::fs::rename(&unplugged, &roots[1]).unwrap();
        let stats = refresh();
        assert_eq!((stats.reused, stats.described, results()), (2, 0, 2), "nothing to describe again");

        std::fs::remove_file(roots[1].join("a.png")).unwrap();
        assert_eq!((refresh().removed, library.len()), (1, 1), "deleted from a folder that is there");
    }

    #[test]
    fn refreshing_one_folder_leaves_an_unplugged_sibling_alone() {
        let dir = tempfile::tempdir().unwrap();
        let model = test_model(dir.path());
        let library = library_with(dir.path(), &["Pictures", "Drive"]);
        let drive = dir.path().join("Drive");
        let unplugged = dir.path().join("unplugged");
        std::fs::rename(&drive, &unplugged).unwrap();
        let stats = library.refresh(&model, &[dir.path().join("Pictures")], &|_| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!((stats.pictures, stats.reused, stats.removed), (2, 2, 0));
        std::fs::rename(unplugged, &drive).unwrap();
        assert!(library.contains(&drive.join("a.png")));
    }

    #[test]
    fn an_unavailable_nested_root_does_not_hide_a_real_deletion_next_door() {
        let dir = tempfile::tempdir().unwrap();
        let model = test_model(dir.path());
        let library = library_with(dir.path(), &["Pictures", "Pictures/Drive"]);
        let root = dir.path().join("Pictures");
        let drive = root.join("Drive");
        std::fs::rename(&drive, dir.path().join("unplugged")).unwrap();
        std::fs::remove_file(root.join("a.png")).unwrap();
        let stats = library.refresh(&model, &[root, drive.clone()], &|_| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!((stats.pictures, stats.removed, stats.failed), (1, 1, 1));
        assert!(library.contains(&drive.join("a.png")));
    }

    #[test]
    fn a_failed_walk_preserves_only_the_inaccessible_subtree() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let model = test_model(dir.path());
        let library = library_with(dir.path(), &["Pictures", "Pictures/trip"]);
        let root = dir.path().join("Pictures");
        let trip = root.join("trip");
        let photo = trip.join("a.png");
        std::fs::remove_file(root.join("a.png")).unwrap();
        let permissions = trip.metadata().unwrap().permissions();
        std::fs::set_permissions(&trip, std::fs::Permissions::from_mode(0o000)).unwrap();
        let can_read = std::fs::read_dir(&trip).is_ok(); // privileged test runners
        let available = library.is_current(&photo);
        let stats = library.refresh(&model, &[root], &|_| {}, &AtomicBool::new(false));
        std::fs::set_permissions(&trip, permissions).unwrap();
        let stats = stats.unwrap();
        assert_eq!((stats.pictures, stats.removed), (1, 1));
        if !can_read {
            assert_eq!(stats.failed, 1);
            assert!(!available);
        }
        assert!(library.is_current(&photo));
    }

    #[test]
    fn a_reader_follows_replacements_and_removal_without_invalidating_old_views() {
        let dir = tempfile::tempdir().unwrap();
        let model = test_model(dir.path());
        let writer = library_with(dir.path(), &["Pictures", "Drive"]);
        let reader = Library::open(&writer.dir, None).unwrap();
        let original = reader.snapshot().unwrap();
        reader.reload().unwrap();
        assert!(Arc::ptr_eq(&original, &reader.snapshot().unwrap()));
        writer.forget(&dir.path().join("Drive"), &[]).unwrap();
        reader.search(&model, &Request::default(), 1).unwrap();
        assert_eq!((reader.len(), original.len()), (1, 2));
        std::fs::remove_file(writer.dir.join(INDEX_FILE)).unwrap();
        reader.reload().unwrap();
        assert!(reader.is_empty());
    }

    #[test]
    fn a_same_size_edit_within_one_second_invalidates_both_lookups() {
        let dir = tempfile::tempdir().unwrap();
        let model = test_model(dir.path());
        let library = library_with(dir.path(), &["Pictures"]);
        let pictures = dir.path().join("Pictures");
        let path = pictures.join("a.png");
        let index = library.snapshot().unwrap();
        assert!(Library::indexed(&index, &path).is_some());

        let before = index.meta(0);
        let nanos = (before.mtime_nsec + 500_000_000) % 1_000_000_000;
        let edited = std::time::Duration::new(before.mtime as u64, nanos as u32);
        std::fs::write(&path, b"rewritten").unwrap();
        File::open(&path).unwrap().set_modified(std::time::UNIX_EPOCH + edited).unwrap();
        let after = scan::stat(&path).unwrap();
        assert_eq!((before.size, before.mtime), (after.size, after.mtime));
        assert!(!library.is_current(&path));
        assert!(Library::indexed(&index, &path).is_none());
        let stats = library.refresh(&model, &[pictures], &|_| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!((stats.reused, stats.failed, library.len()), (0, 1, 0));
        assert_eq!((stats.pictures, stats.removed), (0, 1));
    }

    #[test]
    fn a_replacement_preserving_size_and_modification_time_does_not_inherit_a_match() {
        let dir = tempfile::tempdir().unwrap();
        let model = test_model(dir.path());
        let library = library_with(dir.path(), &["Pictures"]);
        let pictures = dir.path().join("Pictures");
        let path = pictures.join("a.png");
        let old = library.snapshot().unwrap();
        let replacement = dir.path().join("new.png");
        std::fs::write(&replacement, b"rewritten").unwrap();
        File::open(&replacement).unwrap().set_modified(path.metadata().unwrap().modified().unwrap()).unwrap();
        std::fs::rename(replacement, &path).unwrap();
        let (a, b) = (old.meta(0), scan::stat(&path).unwrap());
        assert_eq!((a.size, a.mtime, a.mtime_nsec), (b.size, b.mtime, b.mtime_nsec));
        assert!(!library.is_current(&path));
        assert!(Library::indexed(&old, &path).is_none());
        let stats = library.refresh(&model, &[pictures], &|_| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!((stats.reused, stats.failed, stats.removed), (0, 1, 1));
    }

    #[test]
    fn a_file_rewritten_during_decode_keeps_its_previous_row_for_retry() {
        let dir = tempfile::tempdir().unwrap();
        let library = library_with(dir.path(), &["Pictures"]);
        let model = test_model(dir.path());
        let pictures = dir.path().join("Pictures");
        let photo = pictures.join("a.png");
        let index = library.dir.join(INDEX_FILE);
        let before = std::fs::read(&index).unwrap();
        std::fs::write(&photo, b"new contents").unwrap();
        let rewrite = |progress: Progress| {
            if progress.done == 0 {
                std::fs::write(&photo, b"part of another update").unwrap();
            }
        };
        let stats = library.refresh(&model, &[pictures], &rewrite, &AtomicBool::new(false)).unwrap();
        assert_eq!((stats.described, stats.failed, stats.removed, stats.reused), (0, 1, 0, 1));
        assert_eq!(std::fs::read(index).unwrap(), before);
        assert!(!library.is_current(&photo));
    }

    #[test]
    fn a_decode_that_outlives_its_file_is_not_sent_to_the_encoder() {
        let dir = tempfile::tempdir().unwrap();
        let photo = dir.path().join("a.heic");
        std::fs::write(&photo, b"first").unwrap();
        let library = Library::open(dir.path().join("index"), None).unwrap().with_decoder(Box::new(|path| {
            std::fs::write(path, b"a newer picture").unwrap();
            Some(decode::Decoded { image: RgbImage::filled(16, 16, [0; 3]), width: 16, height: 16 })
        }));
        let model = test_model(dir.path());
        let stats = library.index_files(&model, &[photo], &|_| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!((stats.pictures, stats.described, stats.failed), (0, 0, 1));
    }

    #[test]
    fn a_matching_thumbnail_cannot_mask_a_known_same_second_edit() {
        let dir = tempfile::tempdir().unwrap();
        let model = test_model(dir.path());
        let mut library = library_with(dir.path(), &["Pictures"]);
        library.thumbnails = Some(dir.path().to_owned());
        let pictures = dir.path().join("Pictures");
        let photo = pictures.join("a.png");
        let before = scan::stat(&photo).unwrap();
        let nanos = (before.mtime_nsec + 500_000_000) % 1_000_000_000;
        let changed = std::time::Duration::new(before.mtime as u64, nanos as u32);
        std::fs::write(&photo, b"rewritten").unwrap();
        File::open(&photo).unwrap().set_modified(std::time::UNIX_EPOCH + changed).unwrap();
        let thumb = thumbnails::tests::write_thumbnail(
            dir.path(),
            &photo,
            2,
            &[("Thumb::MTime", &before.mtime.to_string()), ("Thumb::Size", &before.size.to_string())],
        );
        let newer = std::time::UNIX_EPOCH + changed + std::time::Duration::from_secs(1);
        File::open(thumb).unwrap().set_modified(newer).unwrap();
        assert!(thumbnails::lookup(dir.path(), &photo, &photo).is_some());
        let stats = library.refresh(&model, &[pictures], &|_| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!((stats.described, stats.removed, stats.failed), (0, 1, 1), "the new original cannot decode");
    }

    #[test]
    fn migration_requires_original_access_even_with_a_thumbnail() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let mut library = library_with(dir.path(), &["Pictures"]);
        library.thumbnails = Some(dir.path().to_owned());
        let pictures = dir.path().join("Pictures");
        let photo = pictures.join("a.png");
        let file = library.dir.join(INDEX_FILE);
        let previous = std::fs::read(&file).unwrap();
        let mtime = scan::stat(&photo).unwrap().mtime.to_string();
        std::fs::set_permissions(&photo, std::fs::Permissions::from_mode(0o000)).unwrap();
        if File::open(&photo).is_ok() {
            return; // privileged runners
        }
        thumbnails::tests::write_thumbnail(dir.path(), &photo, 2, &[("Thumb::MTime", &mtime)]);
        let other = model_with_id(dir.path(), "new");
        let result = library.refresh(&other, &[pictures], &|_| {}, &AtomicBool::new(false));
        assert!(matches!(result, Err(Error::PartialMigration)));
        assert_eq!(std::fs::read(file).unwrap(), previous);
    }

    #[test]
    fn an_unreadable_picture_never_rewrites_the_index() {
        let dir = tempfile::tempdir().unwrap();
        let model = test_model(dir.path());
        let library = library_with(dir.path(), &["Pictures"]);
        let pictures = dir.path().join("Pictures");
        std::fs::write(pictures.join("broken.png"), b"not a picture").unwrap();
        let inode = || library.dir.join(INDEX_FILE).metadata().unwrap().ino();
        let before = inode();
        let refresh =
            || library.refresh(&model, std::slice::from_ref(&pictures), &|_| {}, &AtomicBool::new(false)).unwrap();
        let stats = refresh();
        assert_eq!((stats.failed, stats.reused, inode()), (1, 1, before));
        std::fs::write(pictures.join("a.png"), b"no longer a picture").unwrap();
        assert_eq!((refresh().failed, library.len()), (2, 0), "a picture that breaks leaves the index");
    }

    #[test]
    fn a_cancelled_refresh_reads_no_picture() {
        let dir = tempfile::tempdir().unwrap();
        let model = test_model(dir.path());
        let library = library_with(dir.path(), &["Pictures"]).with_decoder(Box::new(|_| panic!("read a picture")));
        let pictures = dir.path().join("Pictures");
        std::fs::write(pictures.join("phone.heic"), b"").unwrap();
        let stats = library.refresh(&model, &[pictures], &|_| {}, &AtomicBool::new(true)).unwrap();
        assert_eq!((stats.described, stats.failed, stats.reused, library.len()), (0, 0, 1, 1));
    }

    #[test]
    fn cancellation_keeps_unprocessed_edits_even_when_another_picture_was_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let model = test_model(dir.path());
        let library = library_with(dir.path(), &["Pictures", "Pictures/trip"]);
        let root = dir.path().join("Pictures");
        let edited = root.join("a.png");
        std::fs::write(&edited, b"changed").unwrap();
        std::fs::remove_file(root.join("trip/a.png")).unwrap();
        let stats = library.refresh(&model, &[root], &|_| {}, &AtomicBool::new(true)).unwrap();
        assert_eq!((stats.pictures, stats.reused, stats.removed), (1, 1, 1));
        assert!(library.contains(&edited));
        assert!(Library::indexed(&library.snapshot().unwrap(), &edited).is_none(), "retry on next refresh");
    }

    #[test]
    fn an_incompatible_index_is_never_replaced_by_a_partial_refresh() {
        let dir = tempfile::tempdir().unwrap();
        let library = library_with(dir.path(), &["Pictures", "Drive"]);
        let model = test_model(dir.path());
        let file = library.dir.join(INDEX_FILE);
        let original = std::fs::read(&file).unwrap();
        let replace = |bytes: &[u8]| {
            let next = library.dir.join("next.rbx");
            std::fs::write(&next, bytes).unwrap();
            std::fs::rename(next, &file).unwrap();
        };
        for offset in [8, 16] {
            let mut other = original.clone();
            other[offset..offset + 4].copy_from_slice(&999_u32.to_ne_bytes());
            replace(&other);
            assert!(matches!(Library::open(&library.dir, None), Err(Error::Index(_))));
            let roots = [dir.path().join("Pictures")];
            let update = library.refresh(&model, &roots, &|_| {}, &AtomicBool::new(false));
            assert!(matches!(update, Err(Error::Index(_))));
            assert!(matches!(library.forget(&roots[0], &[]), Err(Error::Index(_))));
            assert_eq!(std::fs::read(&file).unwrap(), other);
        }
        replace(&original);
        library.reload().unwrap();
        assert_eq!(library.len(), 2);
    }

    #[test]
    fn refresh_creates_an_empty_index_and_upgrades_insecure_permissions_once() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path(), None).unwrap();
        let model = test_model(dir.path());
        let refresh = || library.refresh(&model, &[], &|_| {}, &AtomicBool::new(false)).unwrap();
        assert_eq!(refresh(), Stats::default());
        let file = dir.path().join(INDEX_FILE);
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
        refresh();
        let private = file.metadata().unwrap();
        assert_eq!(private.mode() & 0o077, 0);
        refresh();
        assert_eq!(file.metadata().unwrap().ino(), private.ino());
    }

    #[test]
    fn a_partial_encoder_change_keeps_the_entire_old_index() {
        let dir = tempfile::tempdir().unwrap();
        let library = library_with(dir.path(), &["Pictures", "Drive"]);
        let other = model_with_id(dir.path(), "new");
        let roots = ["Pictures", "Drive"].map(|name| dir.path().join(name));
        let file = library.dir.join(INDEX_FILE);
        let previous = std::fs::read(&file).unwrap();
        let refresh = |paths: &[PathBuf], stop| library.refresh(&other, paths, &|_| {}, &AtomicBool::new(stop));
        assert!(matches!(refresh(&roots[..1], false), Err(Error::PartialMigration)));
        assert!(matches!(refresh(&roots, true), Err(Error::PartialMigration)));
        // Neither fixture file decodes. Even a complete walk must preserve
        // the original rows if we cannot re-encode them.
        assert!(matches!(refresh(&roots, false), Err(Error::PartialMigration)));
        std::fs::rename(&roots[1], dir.path().join("unplugged")).unwrap();
        assert!(matches!(refresh(&roots, false), Err(Error::PartialMigration)));
        assert_eq!(std::fs::read(file).unwrap(), previous);
    }

    #[test]
    fn empty_or_disabled_cues_do_not_run_encoders_or_hide_similarity() {
        let dir = tempfile::tempdir().unwrap();
        let model = test_model(dir.path());
        assert!(has_text_terms("Pôr-do-sol"));
        assert!(has_text_terms("猫"));
        let mut request = Request { text: Some(" ! ... ".into()), ..Request::default() };
        assert!(build_query(&model, &request).unwrap().is_empty());
        request.example = Some(RgbImage::filled(32, 32, [90, 130, 200]));
        request.weights = Weights { semantic: 0.0, shape: 0.0, color: 1.0, text: 1.0 };
        let query = build_query(&model, &request).unwrap();
        assert!(query.reference.is_some());
        assert!(query.color.is_some() && query.shape.is_none() && query.probes.is_empty());
        request.text = Some("dog".into());
        request.weights.text = 0.0;
        assert!(build_query(&model, &request).unwrap().reference.is_some());
        request.weights.color = 0.0;
        assert!(build_query(&model, &request).unwrap().is_empty());
    }

    #[test]
    fn a_vision_only_model_does_not_silently_discard_a_text_request() {
        let dir = tempfile::tempdir().unwrap();
        let model = test_model(dir.path());
        let mut request = Request { text: Some("blue sky".into()), ..Request::default() };
        assert!(matches!(build_query(&model, &request), Err(Error::Model(ModelError::NoText))));
        request.example = Some(RgbImage::filled(8, 8, [30, 40, 50]));
        assert!(matches!(build_query(&model, &request), Err(Error::Model(ModelError::NoText))));
    }

    #[test]
    fn a_new_model_never_searches_an_incompatible_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path(), None).unwrap();
        let model = test_model(dir.path());
        for builder in [IndexBuilder::new("previous", 4), IndexBuilder::new("test", 8)] {
            library.commit(builder).unwrap();
            assert!(matches!(library.search(&model, &Request::default(), 1), Err(Error::Index(IndexError::Layout))));
        }
    }

    #[test]
    fn replacing_an_index_keeps_old_mappings_and_private_files_intact() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path(), None).unwrap();
        let other = dir.path().join("index.rbx.tmp");
        std::fs::write(&other, b"another writer").unwrap();
        let image = RgbImage::filled(16, 16, [10, 20, 30]);
        let sig = Signature { semantic: vec![0.0; 4], shape: ShapeMap::of_photo(&image), color: ColorGrid::of(&image) };
        let mut builder = IndexBuilder::new("first", 4);
        builder.push(b"old.png", Meta::default(), &sig);
        library.commit(builder).unwrap();
        let first = library.snapshot().unwrap();
        library.commit(IndexBuilder::new("second", 4)).unwrap();
        assert_eq!(first.id(0), b"old.png");
        assert_eq!(library.snapshot().unwrap().model(), "second");
        assert_eq!(std::fs::read(other).unwrap(), b"another writer");
        assert_eq!(dir.path().join(INDEX_FILE).metadata().unwrap().permissions().mode() & 0o077, 0);
    }

    #[test]
    fn unthumbnailed_heic_goes_to_the_lent_decoder() {
        let dir = tempfile::tempdir().unwrap();
        let photo = dir.path().join("phone.heic");
        std::fs::write(&photo, b"not decodable here").unwrap();
        let bare = Library::open(dir.path().join("index"), None).unwrap();
        assert!(bare.preview(&photo).is_err(), "no decoder, no thumbnail");

        let lent = Library::open(dir.path().join("index"), None).unwrap().with_decoder(Box::new(|_| {
            Some(decode::Decoded { image: RgbImage::filled(1024, 768, [10, 20, 30]), width: 4032, height: 3024 })
        }));
        let image = lent.preview(&photo).unwrap();
        assert_eq!(image.height(), decode::TARGET, "shrunk like any other picture");
    }

    #[test]
    fn thumbnails_are_looked_up_where_the_desktop_sees_the_picture() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("photo.heic");
        std::fs::write(&shared, b"not decodable here").unwrap();
        let mtime = scan::stat(&shared).unwrap().mtime.to_string();
        let place: fn(&Path) -> PathBuf = |path| Path::new("/home/ana").join(path.file_name().unwrap());
        let thumb = dir.path().join("large").join(format!("{}.png", thumbnails::digest(&place(&shared))));
        std::fs::create_dir(thumb.parent().unwrap()).unwrap();
        let mut png = png::Encoder::new(File::create(&thumb).unwrap(), 1, 1);
        png.set_color(png::ColorType::Rgb);
        png.add_text_chunk("Thumb::MTime".into(), mtime).unwrap();
        png.write_header().unwrap().write_image_data(&[1, 2, 3]).unwrap();

        let library = Library::open(dir.path().join("index"), Some(dir.path().into())).unwrap();
        assert!(library.preview(&shared).is_err());
        assert_eq!(library.with_host_paths(place).preview(&shared).unwrap().pixel(0, 0), [1, 2, 3]);
    }

    #[test]
    fn a_forgotten_folder_leaves_only_what_another_folder_keeps() {
        let dir = tempfile::tempdir().unwrap();
        let library = Library::open(dir.path(), None).unwrap();
        let image = RgbImage::filled(64, 64, [200, 120, 40]);
        let sig = Signature { semantic: vec![0.0; 4], shape: ShapeMap::of_photo(&image), color: ColorGrid::of(&image) };
        let mut builder = IndexBuilder::new("test", 4);
        for id in ["/a/1.jpg", "/a/b/2.jpg", "/ab/3.jpg", "/c/4.jpg"] {
            builder.push(id.as_bytes(), Meta::default(), &sig);
        }
        library.commit(builder).unwrap();

        let dropped = library.forget(Path::new("/a"), &[PathBuf::from("/a/b")]).unwrap();
        assert_eq!(dropped, 1, "only /a/1.jpg: /a/b is still listed, /ab is another folder");
        let snapshot = library.snapshot().unwrap();
        let left: Vec<&[u8]> = (0..snapshot.len()).map(|i| snapshot.id(i)).collect();
        assert_eq!(left, [&b"/a/b/2.jpg"[..], &b"/ab/3.jpg"[..], &b"/c/4.jpg"[..]]);
        assert_eq!(library.forget(Path::new("/a"), &[PathBuf::from("/a/b")]).unwrap(), 0, "nothing left to drop");
    }
}
