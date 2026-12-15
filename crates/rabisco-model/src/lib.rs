//! encoders: photos, sketches and text in, unit embeddings out.
//!
//! a model is a directory holding `model.json` (see [`Spec`]) and the files it
//! names. graphs run on onnx runtime, loaded at run time (`ORT_DYLIB_PATH`,
//! else the system's `libonnxruntime.so.1`), so one binary works with whichever
//! runtime the platform ships. sessions are created on first use and can be
//! dropped with [`Model::unload`] to give the memory back.
//!
//! sketches and descriptions are centred on their modality's mean before
//! comparison with photos; see `rabisco_core::semantic`.

mod preprocess;
mod tokenizer;

use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use memmap2::Mmap;
use ort::environment::Environment;
use ort::session::Session;
use ort::session::builder::GraphOptimizationLevel;
use ort::value::Tensor;
use rabisco_core::RgbImage;
use serde::Deserialize;

pub use preprocess::{Interpolation, ResizeMode};
pub use tokenizer::canonicalize;

#[derive(Clone, Debug, Deserialize)]
pub struct Spec {
    /// stable identifier, stored in indexes to detect model changes.
    pub id: String,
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
    /// token embedding table (`RBTOKENS`, int8 rows).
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

struct Text {
    session: Mutex<Session>,
    tokenizer: tokenizer::Tokenizer,
    table: Table,
}

/// a loaded model. cheap to create: graphs load on first use.
pub struct Model {
    spec: Spec,
    dir: PathBuf,
    threads: usize,
    image: Mutex<Option<Session>>,
    text: Mutex<Option<std::sync::Arc<Text>>>,
}

impl std::fmt::Debug for Model {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Model").field("id", &self.spec.id).field("dir", &self.dir).finish_non_exhaustive()
    }
}

impl Model {
    /// reads `dir/model.json`. `threads` caps the runtime's intra-op threads.
    pub fn open(dir: impl AsRef<Path>, threads: usize) -> Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        let spec: Spec = serde_json::from_slice(&std::fs::read(dir.join("model.json"))?)?;
        if spec.means.sketch.len() != spec.dim || spec.means.text.len() != spec.dim {
            return Err(ModelError::Invalid("mean vectors must have `dim` entries"));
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

    /// drops the inference sessions; the next call reloads them.
    pub fn unload(&self) {
        self.image.lock().expect("lock").take();
        self.text.lock().expect("lock").take();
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
    /// are not centred.
    pub fn embed_photos(&self, photos: &[&RgbImage]) -> Result<Vec<Vec<f32>>> {
        self.embed_images(photos)
    }

    /// embeds a drawing rendered on white paper, centred with the sketch mean.
    pub fn embed_sketch(&self, sketch: &RgbImage) -> Result<Vec<f32>> {
        let raw = self.embed_images(&[sketch])?;
        Ok(rabisco_core::semantic::center(&raw[0], &self.spec.means.sketch))
    }

    fn embed_images(&self, images: &[&RgbImage]) -> Result<Vec<Vec<f32>>> {
        if images.is_empty() {
            return Ok(Vec::new());
        }
        let spec = &self.spec.image;
        let s = spec.size as usize;
        let mut pixels = Vec::with_capacity(images.len() * 3 * s * s);
        for image in images {
            preprocess::tensor(image, spec, &mut pixels);
        }
        let input = tensor([images.len(), 3, s, s], pixels)?;
        let mut guard = self.image.lock().expect("lock");
        if guard.is_none() {
            *guard = Some(self.session(&spec.file)?);
        }
        let session = guard.as_mut().expect("just loaded");
        let outputs = session.run(ort::inputs!["pixels" => input])?;
        let (_, values) = outputs["embedding"].try_extract_tensor::<f32>()?;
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
            session: Mutex::new(self.session(&spec.file)?),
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
        let encoder = self.text_encoder()?;
        let context = self.spec.text.as_ref().ok_or(ModelError::NoText)?.context;
        let ids = encoder.tokenizer.encode(text, context);
        let dim = self.spec.dim;
        let mut embeddings = vec![0.0f32; context * dim];
        for (row, &id) in embeddings.chunks_exact_mut(dim).zip(&ids) {
            encoder.table.row(id as usize, row);
        }
        let input = tensor([1, context, dim], embeddings)?;
        let mut session = encoder.session.lock().expect("lock");
        let outputs = session.run(ort::inputs!["embeddings" => input])?;
        let (_, values) = outputs["embedding"].try_extract_tensor::<f32>()?;
        Ok(rabisco_core::semantic::center(values, &self.spec.means.text))
    }
}

/// the token embedding table, int8 rows with one scale each, memory-mapped so
/// only the rows of the words actually typed are ever read.
struct Table {
    map: Mmap,
    rows: usize,
    dim: usize,
    data: usize,
}

impl Table {
    fn open(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        // SAFETY: model files are read-only assets replaced only by reinstalling.
        let map = unsafe { Mmap::map(&file)? };
        if map.len() < 64 || &map[..8] != b"RBTOKENS" {
            return Err(ModelError::Invalid("not a token table"));
        }
        let rows = u32::from_le_bytes(map[8..12].try_into().expect("4 bytes")) as usize;
        let dim = u32::from_le_bytes(map[12..16].try_into().expect("4 bytes")) as usize;
        let data = (64 + rows * 4).next_multiple_of(64);
        if map.len() != data + rows * dim {
            return Err(ModelError::Invalid("token table size mismatch"));
        }
        Ok(Self { map, rows, dim, data })
    }

    fn row(&self, id: usize, out: &mut [f32]) {
        let id = id.min(self.rows - 1);
        let scale = f32::from_le_bytes(self.map[64 + id * 4..68 + id * 4].try_into().expect("4 bytes"));
        let row = &self.map[self.data + id * self.dim..self.data + (id + 1) * self.dim];
        for (o, &q) in out.iter_mut().zip(row) {
            *o = f32::from(q as i8) * scale;
        }
    }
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
