//! encoders: photos, sketches and text in, unit embeddings out.
//!
//! a model is a directory holding `model.json` (see [`Spec`]) and the files it
//! names. graphs run on onnx runtime, loaded at run time (`ORT_DYLIB_PATH`,
//! else the system's `libonnxruntime.so.1`), so one binary works with whichever
//! runtime the platform ships. sessions are created on first use and can be
//! dropped with [`Model::unload`] to give the memory back.
//!
//! sketches and descriptions are centred on their modality's mean before
//! comparison with photos (see `rabisco_core::semantic`).

mod preprocess;
mod tokenizer;

use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use memmap2::Mmap;
use ort::environment::Environment;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::{Session, SessionOutputs};
use ort::value::Tensor;
use rabisco_core::RgbImage;
use serde::Deserialize;

pub use preprocess::{Interpolation, ResizeMode};
pub use tokenizer::canonicalize;

#[derive(Clone, Debug, Deserialize)]
pub struct Spec {
    /// the bundle's identifier.
    pub id: String,
    /// what indexes record to detect a change of image encoder, when the bundle
    /// changed only its text side. defaults to `id`.
    #[serde(default)]
    pub index: Option<String>,
    pub dim: usize,
    pub image: ImageSpec,
    pub text: Option<TextSpec>,
    pub means: Means,
}

#[derive(Clone, Debug, Deserialize)]
pub struct ImageSpec {
    pub file: String,
    pub size: u32,
    pub mean: [f32; 3],
    pub std: [f32; 3],
    pub interpolation: Interpolation,
    pub resize: ResizeMode,
}

#[derive(Clone, Debug, Deserialize)]
pub struct TextSpec {
    /// graph from token embeddings to the pooled, normalised embedding.
    pub file: String,
    /// token embedding table (int8 rows, 6-bit groups or indexed 6-bit groups).
    pub tokens: String,
    /// tokenizer tables (`RBTOKENZ`).
    pub tokenizer: String,
    pub context: usize,
}

/// mean raw embedding of each query modality.
#[derive(Clone, Debug, Deserialize)]
pub struct Means {
    pub sketch: Vec<f32>,
    pub text: Vec<f32>,
}

#[derive(Debug, thiserror::Error)]
pub enum ModelError {
    #[error("cannot read model: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid model.json: {0}")]
    Spec(#[from] serde_json::Error),
    #[error("inference failed: {0}")]
    Runtime(#[from] ort::Error),
    #[error("ONNX Runtime is not available: {0}")]
    NoRuntime(String),
    #[error("this model has no text encoder")]
    NoText,
    #[error("model files are inconsistent: {0}")]
    Invalid(&'static str),
}

pub type Result<T, E = ModelError> = std::result::Result<T, E>;

/// Keep one exact input per interactive encoder. Reusing a sketch while
/// typing (or the text while drawing) skips a full forward pass. Unloading
/// the session also drops the input and its embedding.
struct Encoder<K> {
    session: Session,
    last: Option<(K, Vec<f32>)>,
}

impl<K: Eq> Encoder<K> {
    fn cached(&self, input: &K) -> Option<Vec<f32>> {
        self.last.as_ref().filter(|(key, _)| key == input).map(|(_, result)| result.clone())
    }
}

struct Text {
    encoder: Mutex<Encoder<Vec<i64>>>,
    tokenizer: tokenizer::Tokenizer,
    table: Table,
}

/// a loaded model. cheap to create: graphs load on first use.
pub struct Model {
    spec: Spec,
    dir: PathBuf,
    threads: usize,
    image: Mutex<Option<Encoder<RgbImage>>>,
    text: Mutex<Option<std::sync::Arc<Text>>>,
}

impl std::fmt::Debug for Model {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Model").field("id", &self.spec.id).field("dir", &self.dir).finish_non_exhaustive()
    }
}

impl Spec {
    /// the identifier stored in indexes: pictures embedded with one bundle stay
    /// valid with another that shares it.
    #[must_use]
    pub fn index_id(&self) -> &str {
        self.index.as_deref().unwrap_or(&self.id)
    }
}

impl Model {
    /// reads `dir/model.json`. `threads` caps the runtime's intra-op threads.
    pub fn open(dir: impl AsRef<Path>, threads: usize) -> Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        let spec: Spec = serde_json::from_slice(&std::fs::read(dir.join("model.json"))?)?;
        if spec.dim == 0 || spec.means.sketch.len() != spec.dim || spec.means.text.len() != spec.dim {
            return Err(ModelError::Invalid("mean vectors must have `dim` entries"));
        }
        if spec.index_id().is_empty() || spec.index_id().len() > 32 || spec.index_id().contains('\0') {
            return Err(ModelError::Invalid("index identifier must fit in 32 bytes without NUL"));
        }
        if spec.image.size == 0 || spec.image.std.iter().any(|&s| s <= 0.0 || !s.is_finite()) {
            return Err(ModelError::Invalid("image size and standard deviations must be positive"));
        }
        if spec.text.as_ref().is_some_and(|t| t.context == 0) {
            return Err(ModelError::Invalid("text context must include the end token"));
        }
        Ok(Self { spec, dir, threads: threads.max(1), image: Mutex::new(None), text: Mutex::new(None) })
    }

    #[must_use]
    pub fn spec(&self) -> &Spec {
        &self.spec
    }

    #[must_use]
    pub fn has_text(&self) -> bool {
        self.spec.text.is_some()
    }

    /// drops the inference sessions, which the next call reloads.
    pub fn unload(&self) {
        self.image.lock().expect("lock").take();
        self.text.lock().expect("lock").take();
        release_memory();
        tracing::debug!("encoders unloaded");
    }

    fn session(&self, file: &str) -> Result<Session> {
        Ok(Session::builder(environment()?)?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(ort::Error::from)?
            .with_intra_threads(self.threads)
            .map_err(ort::Error::from)?
            // idle threads sleep instead of spinning: a busy-wait would burn
            // every core while pictures decode between batches.
            .with_intra_op_spinning(false)
            .map_err(ort::Error::from)?
            .commit_from_file(self.dir.join(file))?)
    }

    /// embeds photographs (batched). photos are the reference modality and
    /// are not centred. Indexing never retains photos in the query cache.
    pub fn embed_photos(&self, photos: &[&RgbImage]) -> Result<Vec<Vec<f32>>> {
        if photos.is_empty() {
            return Ok(Vec::new());
        }
        self.with_image_encoder(|encoder| self.embed_images(&mut encoder.session, photos))
    }

    /// Embeds the picture used as a search example.
    pub fn embed_example(&self, image: &RgbImage) -> Result<Vec<f32>> {
        self.with_image_encoder(|encoder| {
            if let Some(result) = encoder.cached(image) {
                return Ok(result);
            }
            let result = self
                .embed_images(&mut encoder.session, &[image])?
                .pop()
                .ok_or(ModelError::Invalid("missing image embedding"))?;
            // An unusually wide panorama or a large clipboard image can
            // otherwise keep tens of megabytes alive between searches.
            encoder.last = (image.as_raw().len() <= 1024 * 1024).then(|| (image.clone(), result.clone()));
            Ok(result)
        })
    }

    /// embeds a drawing rendered on white paper, centred with the sketch mean.
    pub fn embed_sketch(&self, sketch: &RgbImage) -> Result<Vec<f32>> {
        let raw = self.embed_example(sketch)?;
        Ok(rabisco_core::semantic::center(&raw, &self.spec.means.sketch))
    }

    fn with_image_encoder<T>(&self, run: impl FnOnce(&mut Encoder<RgbImage>) -> Result<T>) -> Result<T> {
        let mut guard = self.image.lock().expect("lock");
        if guard.is_none() {
            *guard = Some(Encoder { session: self.session(&self.spec.image.file)?, last: None });
        }
        run(guard.as_mut().expect("just loaded"))
    }

    fn embed_images(&self, session: &mut Session, images: &[&RgbImage]) -> Result<Vec<Vec<f32>>> {
        let spec = &self.spec.image;
        let s = spec.size as usize;
        let mut pixels = Vec::with_capacity(images.len() * 3 * s * s);
        for image in images {
            preprocess::tensor(image, spec, &mut pixels);
        }
        let input = tensor([images.len(), 3, s, s], pixels)?;
        let outputs = session.run(ort::inputs!["pixels" => input])?;
        let values = embedding(&outputs, images.len(), self.spec.dim)?;
        Ok(values.chunks_exact(self.spec.dim).map(<[f32]>::to_vec).collect())
    }

    fn text_encoder(&self) -> Result<std::sync::Arc<Text>> {
        let spec = self.spec.text.as_ref().ok_or(ModelError::NoText)?;
        let mut guard = self.text.lock().expect("lock");
        if let Some(text) = guard.as_ref() {
            return Ok(text.clone());
        }
        let table = Table::open(&self.dir.join(&spec.tokens))?;
        if table.dim != self.spec.dim {
            return Err(ModelError::Invalid("token table width differs from `dim`"));
        }
        let text = std::sync::Arc::new(Text {
            encoder: Mutex::new(Encoder { session: self.session(&spec.file)?, last: None }),
            tokenizer: tokenizer::Tokenizer::open(&self.dir.join(&spec.tokenizer))?,
            table,
        });
        *guard = Some(text.clone());
        Ok(text)
    }

    pub fn tokenize(&self, text: &str) -> Result<Vec<i64>> {
        let context = self.spec.text.as_ref().ok_or(ModelError::NoText)?.context;
        Ok(self.text_encoder()?.tokenizer.encode(text, context))
    }

    /// embeds a description (any language), centred with the text mean.
    pub fn embed_text(&self, text: &str) -> Result<Vec<f32>> {
        let text_model = self.text_encoder()?;
        let context = self.spec.text.as_ref().ok_or(ModelError::NoText)?.context;
        let ids = text_model.tokenizer.encode(text, context);
        let mut state = text_model.encoder.lock().expect("lock");
        if let Some(result) = state.cached(&ids) {
            return Ok(result);
        }
        let dim = self.spec.dim;
        let mut embeddings = vec![0.0f32; context * dim];
        for (row, &id) in embeddings.chunks_exact_mut(dim).zip(&ids) {
            text_model.table.row(id as usize, row)?;
        }
        let input = tensor([1, context, dim], embeddings)?;
        let result = {
            let outputs = state.session.run(ort::inputs!["embeddings" => input])?;
            let values = embedding(&outputs, 1, dim)?;
            rabisco_core::semantic::center(values, &self.spec.means.text)
        };
        state.last = Some((ids, result.clone()));
        Ok(result)
    }
}

fn embedding<'a>(outputs: &'a SessionOutputs<'_>, batch: usize, dim: usize) -> Result<&'a [f32]> {
    let output = outputs.get("embedding").ok_or(ModelError::Invalid("missing embedding output"))?;
    let (shape, values) =
        output.try_extract_tensor::<f32>().map_err(|_| ModelError::Invalid("embedding must be a float32 tensor"))?;
    validate_embedding(shape, values, batch, dim)?;
    Ok(values)
}

fn validate_embedding(shape: &[i64], values: &[f32], batch: usize, dim: usize) -> Result<()> {
    if shape != [batch as i64, dim as i64] || batch.checked_mul(dim) != Some(values.len()) {
        return Err(ModelError::Invalid("expected one embedding of width `dim` per input"));
    }
    if !values.iter().all(|x| x.is_finite()) {
        return Err(ModelError::Invalid("non-finite embedding"));
    }
    Ok(())
}

/// hands freed memory back to the system: glibc keeps it until asked.
pub fn release_memory() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    // SAFETY: malloc_trim only returns unused pages and is thread-safe.
    unsafe {
        libc::malloc_trim(0);
    }
}

/// the token embedding table, memory-mapped so only the rows of the words
/// actually typed are ever read: int8 rows with one scale each (`RBTOKENS`),
/// or 6-bit groups with one half-float scale each (`RBTOKIN6`). The installed
/// copy (`RBTOK6IX`) maps the same token IDs to a dense subset of those rows.
struct Table {
    map: Mmap,
    rows: usize,
    dim: usize,
    data: usize,
    /// 6-bit columns per scale, or `None` for int8 rows.
    group: Option<usize>,
    /// Start of the optional little-endian u32 ID-to-row map.
    lookup: Option<usize>,
}

impl Table {
    fn open(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        // SAFETY: model files are read-only assets replaced only by reinstalling.
        let map = unsafe { Mmap::map(&file)? };
        let field = |at: usize| u32::from_le_bytes(map[at..at + 4].try_into().expect("4 bytes")) as usize;
        if map.len() < 64 {
            return Err(ModelError::Invalid("not a token table"));
        }
        let (rows, dim) = (field(8), field(12));
        let invalid = ModelError::Invalid("token table size mismatch");
        if rows == 0 || dim == 0 {
            return Err(invalid);
        }
        let (scale_bytes, row_bytes, group) = match &map[..8] {
            b"RBTOKENS" => (4, dim, None),
            b"RBTOKIN6" | b"RBTOK6IX" => {
                let group = field(16);
                if group == 0 || group % 4 != 0 || dim % group != 0 {
                    return Err(ModelError::Invalid("6-bit groups must hold a multiple of 4 and divide the width"));
                }
                (dim / group * 2, dim / 4 * 3, Some(group))
            }
            _ => return Err(ModelError::Invalid("not a token table")),
        };
        let data =
            rows.checked_mul(scale_bytes).and_then(|n| n.checked_add(64)).and_then(|n| n.checked_next_multiple_of(64));
        let end = data.and_then(|at| rows.checked_mul(row_bytes)?.checked_add(at));
        let (Some(data), Some(end)) = (data, end) else { return Err(invalid) };
        let lookup = (&map[..8] == b"RBTOK6IX").then_some(end);
        let ids = if lookup.is_some() { field(20) } else { 0 };
        if (lookup.is_some() && ids < rows) || ids.checked_mul(4).and_then(|n| end.checked_add(n)) != Some(map.len()) {
            return Err(invalid);
        }
        Ok(Self { map, rows, dim, data, group, lookup })
    }

    fn row(&self, id: usize, out: &mut [f32]) -> Result<()> {
        let invalid = ModelError::Invalid("token ID missing from embedding table");
        let id = if let Some(at) = self.lookup {
            let Some(bytes) = self.map[at..].as_chunks::<4>().0.get(id) else { return Err(invalid) };
            u32::from_le_bytes(*bytes) as usize
        } else {
            id
        };
        if id >= self.rows {
            return Err(invalid);
        }
        match self.group {
            None => {
                let scale = f32::from_le_bytes(self.map[64 + id * 4..68 + id * 4].try_into().expect("4 bytes"));
                let row = &self.map[self.data + id * self.dim..self.data + (id + 1) * self.dim];
                for (o, &q) in out.iter_mut().zip(row) {
                    *o = f32::from(q as i8) * scale;
                }
            }
            Some(group) => {
                let groups = self.dim / group;
                let scales = &self.map[64 + id * groups * 2..64 + (id + 1) * groups * 2];
                let bytes = self.dim / 4 * 3;
                let row = &self.map[self.data + id * bytes..self.data + (id + 1) * bytes];
                for ((out, packed), scale) in
                    out.chunks_mut(group).zip(row.chunks(group * 3 / 4)).zip(scales.as_chunks::<2>().0)
                {
                    let scale = half_to_f32(u16::from_le_bytes(*scale));
                    // four values in three bytes, low bits first, each stored as q + 31
                    for (four, three) in out.chunks_mut(4).zip(packed.as_chunks::<3>().0) {
                        let bits = u32::from(three[0]) | u32::from(three[1]) << 8 | u32::from(three[2]) << 16;
                        for (k, o) in four.iter_mut().enumerate() {
                            let q = ((bits >> (6 * k)) & 0x3f) as i32 - 31;
                            *o = q as f32 * scale;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// an ieee 754 half-precision float, widened.
fn half_to_f32(h: u16) -> f32 {
    let negative = h >> 15 == 1;
    let exponent = u32::from((h >> 10) & 0x1f);
    let mantissa = u32::from(h & 0x3ff);
    let magnitude = match (exponent, mantissa) {
        (0, m) => m as f32 * f32::powi(2.0, -24),
        (0x1f, 0) => f32::INFINITY,
        (0x1f, _) => f32::NAN,
        (e, m) => f32::from_bits(((e + 112) << 23) | (m << 13)),
    };
    if negative { -magnitude } else { magnitude }
}

/// runtime libraries tried when `ORT_DYLIB_PATH` is unset: the name runtime
/// packages install, then the symlink development packages add.
const RUNTIME_NAMES: [&str; 2] = ["libonnxruntime.so.1", "libonnxruntime.so"];

fn bind() -> Result<Environment, String> {
    let names: Vec<OsString> = match std::env::var_os("ORT_DYLIB_PATH") {
        Some(path) if !path.is_empty() => vec![path],
        _ => RUNTIME_NAMES.into_iter().map(OsString::from).collect(),
    };
    let mut errors = Vec::new();
    for name in &names {
        match ort::init_from(name) {
            Ok(builder) => return builder.with_name("rabisco").build().map_err(|e| e.to_string()),
            Err(e) => errors.push(format!("{}: {e}", Path::new(name).display())),
        }
    }
    Err(errors.join("; "))
}

/// the process-wide runtime, bound on first use. every other `ort` call must
/// come after it: unbound, `ort` loads `libonnxruntime.so` by itself, and
/// runtime packages do not install that name.
fn environment() -> Result<&'static Environment> {
    static ENV: OnceLock<Result<Environment, String>> = OnceLock::new();
    ENV.get_or_init(|| bind().inspect_err(|e| tracing::error!("cannot load ONNX Runtime: {e}")))
        .as_ref()
        .map_err(|e| ModelError::NoRuntime(e.clone()))
}

/// an input tensor, created once the runtime is bound.
fn tensor<const N: usize>(shape: [usize; N], data: Vec<f32>) -> Result<Tensor<f32>> {
    environment()?;
    Ok(Tensor::from_array((shape, data))?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_single_and_batched_embedding_outputs_before_using_them() {
        validate_embedding(&[1, 4], &[0.0; 4], 1, 4).unwrap();
        validate_embedding(&[2, 4], &[0.0; 8], 2, 4).unwrap();
        assert!(validate_embedding(&[4], &[0.0; 4], 1, 4).is_err());
        assert!(validate_embedding(&[2, 4], &[0.0; 8], 1, 8).is_err());
        assert!(validate_embedding(&[2, 4], &[0.0; 7], 2, 4).is_err());
        assert!(validate_embedding(&[1, 4], &[f32::NAN; 4], 1, 4).is_err());
    }

    #[test]
    fn half_floats_widen_exactly() {
        assert_eq!(half_to_f32(0x3c00), 1.0);
        assert_eq!(half_to_f32(0xc000), -2.0);
        assert_eq!(half_to_f32(0x3555), 0.333_251_95);
        assert_eq!(half_to_f32(0x0001), f32::powi(2.0, -24));
        assert_eq!(half_to_f32(0x0000), 0.0);
    }

    #[test]
    fn six_bit_rows_read_back() {
        // two rows of eight columns in one group each: row 1 holds q * 0.5
        let mut bytes = b"RBTOKIN6".to_vec();
        for v in [2u32, 8, 8] {
            bytes.extend(v.to_le_bytes());
        }
        bytes.resize(64, 0);
        for h in [0x3c00u16, 0x3800] {
            bytes.extend(h.to_le_bytes());
        }
        bytes.resize(128, 0);
        let pack = |q: [i32; 4]| {
            let bits = q.iter().enumerate().fold(0u32, |b, (k, &v)| b | (((v + 31) as u32) << (6 * k)));
            [bits as u8, (bits >> 8) as u8, (bits >> 16) as u8]
        };
        for q in [[0; 4], [0; 4], [-31, -2, 0, 1], [2, 4, 30, 31]] {
            bytes.extend(pack(q));
        }
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), &bytes).unwrap();
        let table = Table::open(file.path()).unwrap();
        let mut row = [9.0f32; 8];
        table.row(1, &mut row).unwrap();
        assert_eq!(row, [-15.5, -1.0, 0.0, 0.5, 1.0, 2.0, 15.0, 15.5]);
        table.row(0, &mut row).unwrap();
        assert_eq!(row, [0.0; 8]);

        // Same two rows stored for original IDs 0 and 2, with ID 1 omitted.
        bytes[..8].copy_from_slice(b"RBTOK6IX");
        bytes[20..24].copy_from_slice(&3u32.to_le_bytes());
        for id in [0, u32::MAX, 1] {
            bytes.extend(id.to_le_bytes());
        }
        let packed = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(packed.path(), &bytes).unwrap();
        let compact = Table::open(packed.path()).unwrap();
        compact.row(2, &mut row).unwrap();
        assert_eq!(row, [-15.5, -1.0, 0.0, 0.5, 1.0, 2.0, 15.0, 15.5]);
        assert!(compact.row(1, &mut row).is_err());
        assert!(compact.row(3, &mut row).is_err());
        let truncated = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(truncated.path(), &bytes[..bytes.len() - 1]).unwrap();
        assert!(Table::open(truncated.path()).is_err());
    }
}
