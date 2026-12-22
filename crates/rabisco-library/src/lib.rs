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

use std::fs::File;
use std::io::BufWriter;
use std::ops::Range;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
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

const INDEX_FILE: &str = "index.rbx";
/// pictures described between progress reports (one encoder batch).
const BATCH: usize = 16;
/// write a checkpoint at least this often during long first runs.
const CHECKPOINT_SECS: u64 = 20;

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
    decoder: Option<Box<Decoder>>,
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
        let library = Self { dir, thumbnails, decoder: None, snapshot: RwLock::new(None) };
        library.reload()?;
        Ok(library)
    }

    /// reads the formats left to desktop thumbnails when there is none yet.
    #[must_use]
    pub fn with_decoder(mut self, decoder: Box<Decoder>) -> Self {
        self.decoder = Some(decoder);
        self
    }

    fn reload(&self) -> Result<()> {
        let path = self.dir.join(INDEX_FILE);
        let snapshot = match File::open(&path) {
            Ok(file) => {
                // SAFETY: index files are only ever replaced by rename, never
                // modified in place, so the mapping stays valid and immutable.
                let map = unsafe { Mmap::map(&file)? };
                match Index::open(map) {
                    Ok(index) => Some(Arc::new(index)),
                    Err(e) => {
                        tracing::warn!("discarding index {}: {e}", path.display());
                        None
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(e.into()),
        };
        *self.snapshot.write().expect("snapshot lock") = snapshot;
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

    /// brings the index up to date with the pictures under `roots`.
    ///
    /// entries outside `roots` are kept while their file still exists, so
    /// folders searched once stay indexed. `progress` is called after every
    /// batch. setting `cancel` stops early but keeps the work done so far.
    pub fn refresh(
        &self,
        model: &Model,
        roots: &[PathBuf],
        progress: &(dyn Fn(Progress) + Sync),
        cancel: &AtomicBool,
    ) -> Result<Stats> {
        let _writer = self.begin_write()?;
        let under_roots = |p: &[u8]| roots.iter().any(|r| Path::new(std::ffi::OsStr::from_bytes(p)).starts_with(r));
        self.reconcile(model, scan::pictures(roots), &under_roots, progress, cancel)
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
        self.reconcile(model, found, &|_| true, progress, cancel)
    }

    fn reconcile(
        &self,
        model: &Model,
        found: Vec<(PathBuf, Meta)>,
        under_roots: &dyn Fn(&[u8]) -> bool,
        progress: &(dyn Fn(Progress) + Sync),
        cancel: &AtomicBool,
    ) -> Result<Stats> {
        let model_id = model.spec().index_id();
        let old = self.snapshot().filter(|s| s.model() == model_id && s.dim() == model.spec().dim);

        let mut stats = Stats { pictures: found.len(), ..Stats::default() };
        let mut kept = vec![false; old.as_ref().map_or(0, |o| o.len())];
        let mut reuse = Vec::with_capacity(kept.len());
        let mut todo = Vec::new();
        for (path, meta) in found {
            let id = path.as_os_str().as_bytes();
            let previous = old.as_ref().and_then(|o| o.find(id).map(|i| (o, i)));
            if let Some((_, i)) = previous {
                kept[i] = true;
            }
            match previous {
                Some((o, i)) if o.meta(i).mtime == meta.mtime && o.meta(i).size == meta.size => {
                    reuse.push(i);
                }
                _ => todo.push((path, meta)),
            }
        }
        if let Some(o) = &old {
            for (i, kept) in kept.iter_mut().enumerate() {
                let id = o.id(i);
                if !*kept && !under_roots(id) && scan::stat(Path::new(std::ffi::OsStr::from_bytes(id))).is_some() {
                    reuse.push(i);
                    *kept = true;
                    stats.pictures += 1;
                }
            }
        }
        stats.removed = kept.iter().filter(|k| !**k).count();
        stats.reused = reuse.len();

        let total = todo.len();
        progress(Progress { done: 0, total });
        let mut builder = IndexBuilder::new(model_id, model.spec().dim);
        if let Some(o) = &old {
            // A normal startup should neither copy the descriptors into RAM
            // nor rewrite the file. Upgrade older, non-private files once.
            if total == 0 && stats.removed == 0 && self.dir.join(INDEX_FILE).metadata()?.mode() & 0o777 == 0o600 {
                return Ok(stats);
            }
            for i in reuse {
                builder.push_existing(o, i);
            }
        }
        let mut checkpoint = Instant::now();
        for (n, batch) in todo.chunks(BATCH).enumerate() {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let decoded: Vec<_> =
                batch.par_iter().map(|(path, meta)| (path, meta, self.load(path, meta.mtime))).collect();
            let ok: Vec<_> = decoded.iter().filter_map(|(p, m, d)| d.as_ref().ok().map(|d| (p, m, d))).collect();
            stats.failed += decoded.len() - ok.len();
            for (path, _, err) in decoded.iter().filter_map(|(p, m, d)| d.as_ref().err().map(|e| (p, m, e))) {
                tracing::debug!("skipping {}: {err}", path.display());
            }
            let images: Vec<&RgbImage> = ok.iter().map(|(_, _, d)| &d.image).collect();
            let embeddings = model.embed_photos(&images)?;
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
            for (path, meta, sig) in &described {
                builder.push(path.as_os_str().as_bytes(), *meta, sig);
            }
            stats.described += described.len();
            progress(Progress { done: ((n + 1) * BATCH).min(total), total });
            if checkpoint.elapsed().as_secs() >= CHECKPOINT_SECS && (n + 1) * BATCH < total {
                // let searches see partial results during a long first run.
                builder = self.commit_and_continue(builder)?;
                checkpoint = Instant::now();
            }
        }
        self.commit(builder)?;
        Ok(stats)
    }

    fn commit_and_continue(&self, builder: IndexBuilder) -> Result<IndexBuilder> {
        let (model, dim) = (builder.model().to_owned(), builder.dim());
        self.commit(builder)?;
        let snapshot = self.snapshot().expect("just committed");
        let mut next = IndexBuilder::new(&model, dim);
        for i in 0..snapshot.len() {
            next.push_existing(&snapshot, i);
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
    fn load(&self, path: &Path, mtime: i64) -> Result<decode::Decoded> {
        if let Some(image) = self.thumbnails.as_deref().and_then(|t| thumbnails::load(t, path, mtime)) {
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
        let mtime = scan::stat(path).map_or(0, |m| m.mtime);
        Ok(self.load(path, mtime)?.image)
    }

    pub fn search(&self, model: &Model, request: &Request, k: usize) -> Result<Vec<Found>> {
        self.search_with_folders(model, request, None, k)
    }

    /// An explicit scope takes precedence over the default folders. Without
    /// either, the command line searches the entire index.
    pub fn search_with_folders(
        &self,
        model: &Model,
        request: &Request,
        defaults: Option<&[PathBuf]>,
        k: usize,
    ) -> Result<Vec<Found>> {
        let Some(index) = self.snapshot() else { return Ok(Vec::new()) };
        if index.model() != model.spec().index_id() || index.dim() != model.spec().dim {
            return Err(IndexError::Layout.into());
        }
        let candidates = match &request.scope {
            Some(scope) => Some(scope_range(&index, scope).collect::<Vec<_>>()),
            None => defaults.map(|folders| folder_ranges(&index, folders).flatten().collect()),
        };
        if index.is_empty() || candidates.as_ref().is_some_and(Vec::is_empty) {
            return Ok(Vec::new());
        }
        let mut query = build_query(model, request)?;
        // an indexed picture is its own 100%, even if a newer thumbnail now
        // decodes slightly differently from the one it was indexed from
        if query.reference.is_some()
            && let Some(own) = request.example_path.as_deref().and_then(|p| Self::indexed(&index, p))
        {
            query.reference = Some(own);
        }
        Ok(Self::rank(&index, &query, candidates.as_deref(), k))
    }

    /// `path` as indexed, unless the file changed since.
    fn indexed(index: &Index<Mmap>, path: &Path) -> Option<Signature> {
        let i = index.find(path.as_os_str().as_bytes())?;
        let now = scan::stat(path)?;
        let then = index.meta(i);
        (now.mtime == then.mtime && now.size == then.size).then(|| index.signature(i))
    }

    #[must_use]
    pub fn run(&self, query: &Query, scope: Option<&Path>, k: usize) -> Vec<Found> {
        let Some(index) = self.snapshot() else { return Vec::new() };
        let candidates = scope.map(|scope| scope_range(&index, scope).collect::<Vec<_>>());
        Self::rank(&index, query, candidates.as_deref(), k)
    }

    fn rank(index: &Index<Mmap>, query: &Query, candidates: Option<&[u32]>, k: usize) -> Vec<Found> {
        let hits: Vec<Hit> = query.run(index, candidates, k);
        hits.into_iter()
            .map(|h| Found {
                path: PathBuf::from(std::ffi::OsStr::from_bytes(index.id(h.index))),
                score: h.score,
                similarity: h.similarity,
                meta: index.meta(h.index),
            })
            .collect()
    }

    #[must_use]
    pub fn index_bytes(&self) -> u64 {
        std::fs::metadata(self.dir.join(INDEX_FILE)).map_or(0, |m| m.len())
    }
}

pub fn build_query(model: &Model, request: &Request) -> Result<Query> {
    let w = request.weights;
    let mut query = Query::default();
    if let Some(sketch) = &request.sketch {
        let shape = ShapeMap::of_sketch(sketch);
        let color = ColorQuery::of_sketch(sketch);
        if shape.is_some() || color.is_some() {
            let embedding = model.embed_sketch(&sketch.on_paper())?;
            query.probes.push(Probe { embedding, weight: w.semantic });
        }
        query.shape = shape.map(|s| (ShapeQuery::new(s), w.shape));
        query.color = color.map(|c| {
            // confidence grows with the painted area.
            let weight = w.color * (c.coverage() * 4.0).min(1.0);
            (c, weight)
        });
    }
    let text = request.text.as_deref().map(str::trim).filter(|t| !t.is_empty() && model.has_text());
    if let Some(example) = &request.example {
        let embedding = model.embed_example(example)?;
        let shape = ShapeMap::of_photo(example);
        query.probes.push(Probe { embedding: embedding.clone(), weight: w.semantic * 2.0 });
        query.shape.get_or_insert_with(|| (ShapeQuery::new(shape), w.shape * 0.5));
        query.color.get_or_insert_with(|| (ColorQuery::of_photo(example), w.color * 0.5));
        // a percentage only means something when the picture is the whole query
        if request.sketch.is_none() && text.is_none() {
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

/// Disjoint ranges in index order, so nested folders never count twice.
fn folder_ranges<B: AsRef<[u8]>>(index: &Index<B>, folders: &[PathBuf]) -> impl Iterator<Item = Range<u32>> {
    let mut ranges: Vec<_> = folders.iter().map(|folder| scope_range(index, folder)).collect();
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
        // A refresh with only unchanged pictures never needs an ONNX session.
        std::fs::write(
            dir.join("model.json"),
            r#"{"id":"test","dim":4,"means":{"sketch":[0,0,0,0],"text":[0,0,0,0]},
                "image":{"file":"unused","size":4,"mean":[0,0,0],"std":[1,1,1],
                         "interpolation":"bicubic","resize":"squash"}}"#,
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
