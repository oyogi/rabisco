//! the command line: `rabisco index`, `rabisco search`, `rabisco mcp`. the app's
//! own binary hands these subcommands here before any window code runs, so the
//! command line works without a display.

mod bench;
mod mcp;

use std::ffi::OsString;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use rabisco_core::{RgbImage, RgbaImage, Sketch};
use rabisco_library::thumbnails::file_uri;
use rabisco_library::{Library, Progress, Request, Weights, xdg};
use rabisco_model::Model;
use serde_json::{Value, json};

#[derive(Parser)]
#[command(
    name = "rabisco",
    version,
    about = "Find pictures by sketching what you remember",
    after_help = "Without a command, Rabisco opens its window."
)]
struct Cli {
    /// Model directory (default: the installed model).
    #[arg(long, global = true, env = "RABISCO_MODEL_DIR")]
    model: Option<PathBuf>,
    /// Index directory (default: `$XDG_CACHE_HOME/rabisco`).
    #[arg(long, global = true)]
    cache: Option<PathBuf>,
    /// Threads for the encoder (default: all cores).
    #[arg(long, global = true)]
    threads: Option<usize>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Index (or update) the pictures under the given folders.
    Index {
        /// Folders to index (default: your Pictures folder).
        folders: Vec<PathBuf>,
    },
    /// Search the index with any mix of --sketch, --like and --text.
    Search {
        /// A drawing: a PNG on white paper, or a JSON vector sketch.
        #[arg(long)]
        sketch: Option<PathBuf>,
        /// A picture to find similar ones to.
        #[arg(long)]
        like: Option<PathBuf>,
        /// A description, in any language.
        #[arg(long)]
        text: Option<String>,
        /// Only search under this folder.
        #[arg(long = "in")]
        scope: Option<PathBuf>,
        /// Number of results.
        #[arg(short, default_value_t = 10)]
        n: usize,
        /// Print JSON lines instead of a table.
        #[arg(long)]
        json: bool,
        /// Cue weights: semantic,shape,colour,text.
        #[arg(long, value_delimiter = ',')]
        weights: Option<Vec<f32>>,
    },
    /// Show what is indexed.
    Info,
    /// Serve the Model Context Protocol on stdin and stdout, so agents can search.
    Mcp,
    /// Run the Sketchy memory-recall benchmark (see docs/benchmarks.md).
    #[command(hide = true)]
    Bench(bench::Args),
}

/// the subcommands, as they would follow the program name.
pub const COMMANDS: [&str; 6] = ["index", "search", "info", "mcp", "bench", "help"];
/// options that belong to the command line, not to the app's window.
const OPTIONS: [&str; 7] = ["--help", "-h", "--version", "-V", "--model", "--cache", "--threads"];

/// whether `args` (program name first) start with a subcommand or one of its
/// options. anything else belongs to the app, which opens the files given.
#[must_use]
pub fn is_command_line(args: &[OsString]) -> bool {
    let Some(first) = args.get(1).and_then(|a| a.to_str()) else { return false };
    COMMANDS.contains(&first)
        || OPTIONS.iter().any(|o| first == *o || first.strip_prefix(o).is_some_and(|rest| rest.starts_with('=')))
}

/// reads pictures the engine cannot (heic, avif, jpeg xl), lent by the app.
pub type Decoder = fn(&Path) -> Option<rabisco_library::decode::Decoded>;

#[derive(Clone, Copy, Debug)]
struct Desktop {
    decoder: Option<Decoder>,
    host_path: fn(&Path) -> PathBuf,
}

impl Desktop {
    fn open(self, cache: &Path) -> Result<Library> {
        let library = Library::open(cache, Some(xdg::thumbnails_dir()))?.with_host_paths(self.host_path);
        Ok(match self.decoder {
            Some(decode) => library.with_decoder(Box::new(decode)),
            None => library,
        })
    }
}

/// runs the command line if `args` ask for it, returning its exit code.
#[must_use]
pub fn dispatch(args: &[OsString], decoder: Option<Decoder>) -> Option<ExitCode> {
    dispatch_with_host_paths(args, decoder, Path::to_path_buf)
}

/// In a sandbox only the thumbnail key uses the host's name for a picture.
#[must_use]
pub fn dispatch_with_host_paths(
    args: &[OsString],
    decoder: Option<Decoder>,
    host_path: fn(&Path) -> PathBuf,
) -> Option<ExitCode> {
    is_command_line(args).then(|| start(args, Desktop { decoder, host_path }))
}

pub fn main_with(args: &[OsString], decoder: Option<Decoder>) -> ExitCode {
    start(args, Desktop { decoder, host_path: Path::to_path_buf })
}

fn start(args: &[OsString], desktop: Desktop) -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_env("RABISCO_LOG").unwrap_or_else(|_| "warn".into()))
        .with_writer(std::io::stderr)
        .init();
    match run(Cli::parse_from(args), desktop) {
        Ok(()) => ExitCode::SUCCESS,
        // whoever was reading has enough, as in `rabisco search … | head`
        Err(e) if e.downcast_ref().is_some_and(|e: &io::Error| e.kind() == io::ErrorKind::BrokenPipe) => {
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("rabisco: {e:#}");
            ExitCode::FAILURE
        }
    }
}

fn locate_model(directory: Option<&Path>) -> Option<PathBuf> {
    directory.map(Path::to_owned).or_else(|| xdg::model_dir(rabisco_library::DEFAULT_MODEL))
}

fn load_model(directory: Option<&Path>, threads: usize) -> Result<Model> {
    let path = locate_model(directory).context("no model found; install one or pass --model")?;
    Model::open(&path, threads).with_context(|| format!("loading {}", path.display()))
}

fn run(cli: Cli, desktop: Desktop) -> Result<()> {
    if let Command::Bench(args) = &cli.command
        && args.manifest
    {
        return bench::manifest(args, io::stdout().lock());
    }
    let threads = cli.threads.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, usize::from));
    let open_model = || load_model(cli.model.as_deref(), threads);
    let cache = cli.cache.unwrap_or_else(xdg::cache_dir);
    // the print macros panic when the other end of a pipe is gone
    let mut out = io::stdout().lock();
    match cli.command {
        Command::Index { folders } => {
            let library = desktop.open(&cache)?;
            let folders = if folders.is_empty() {
                vec![xdg::pictures_dir()]
            } else {
                folders.iter().map(|p| index_root(&library, p)).collect::<Result<_>>()?
            };
            let started = Instant::now();
            let stats = library.refresh(&open_model()?, &folders, &report(started), &AtomicBool::new(false))?;
            let _ = writeln!(io::stderr());
            writeln!(
                out,
                "{} pictures: {} new or changed, {} unchanged, {} removed, {} unreadable ({:.1}s)",
                stats.pictures,
                stats.described,
                stats.reused,
                stats.removed,
                stats.failed,
                started.elapsed().as_secs_f32()
            )?;
        }
        Command::Search { sketch, like, text, scope, n, json, weights } => {
            let text = text.filter(|t| rabisco_library::has_text_terms(t));
            if sketch.is_none() && like.is_none() && text.is_none() {
                bail!("give at least one of --sketch, --like or --text");
            }
            if weights.as_ref().is_some_and(|w| w.len() != 4 || w.iter().any(|v| !v.is_finite())) {
                bail!("--weights takes four finite numbers: semantic,shape,colour,text");
            }
            let weights = weights.map_or_else(Weights::default, |w| Weights {
                semantic: w[0],
                shape: w[1],
                color: w[2],
                text: w[3],
            });
            // Discard disabled inputs before opening any pictures or resolving their paths.
            let images = weights.semantic != 0.0 || weights.shape != 0.0 || weights.color != 0.0;
            let sketch = sketch.filter(|_| images);
            let like = like.filter(|_| images);
            let text = text.filter(|_| weights.text != 0.0);
            if sketch.is_none() && like.is_none() && text.is_none() {
                bail!("--weights disables every search cue supplied");
            }
            let library = desktop.open(&cache)?;
            if library.is_empty() {
                bail!(NOTHING_INDEXED);
            }
            let request = Request {
                sketch: sketch.as_deref().map(load_sketch).transpose()?,
                example: like.as_deref().map(|p| preview(&library, p)).transpose()?,
                example_path: like.as_deref().map(|p| as_indexed(&library, p)).transpose()?,
                text,
                scope: scope.as_deref().map(|p| indexed_folder(&library, p)).transpose()?,
                weights,
            };
            let started = Instant::now();
            let found = library.search(&open_model()?, &request, n)?;
            for f in &found {
                if json {
                    let mut line = result_json(&f.path, f.score);
                    line["similarity"] = json!(f.similarity);
                    writeln!(out, "{line}")?;
                } else if let Some(s) = f.similarity {
                    writeln!(out, "{:>5.0}%  {}", s * 100.0, f.path.display())?;
                } else {
                    writeln!(out, "{:>6.2}  {}", f.score, f.path.display())?;
                }
            }
            if !json {
                let _ = writeln!(io::stderr(), "{} results in {} ms", found.len(), started.elapsed().as_millis());
            }
        }
        Command::Info => {
            let library = Library::open(&cache, None)?;
            writeln!(out, "index:    {}", cache.display())?;
            writeln!(out, "pictures: {}", library.len())?;
            writeln!(out, "size:     {:.1} MB", library.index_bytes() as f64 / 1e6)?;
            match locate_model(cli.model.as_deref()) {
                Some(path) if path.join("model.json").is_file() => writeln!(out, "model:    {}", path.display())?,
                Some(path) => writeln!(out, "model:    {} (missing model.json)", path.display())?,
                None => writeln!(out, "model:    not installed")?,
            }
        }
        Command::Bench(args) => bench::run(&args, &open_model()?)?,
        Command::Mcp => {
            let searcher = mcp::LibrarySearcher { cache, model_dir: cli.model, threads, model: None, desktop };
            mcp::Server::new(searcher).serve(|| io::stdin().lock(), out)?;
        }
    }
    Ok(())
}

/// one result. json text is unicode but file names are bytes, so a name that
/// does not fit also gets the `uri` that opens it.
fn result_json(path: &Path, score: f32) -> Value {
    let mut result = json!({ "path": path.to_string_lossy(), "score": score });
    if path.to_str().is_none() {
        result["uri"] = json!(file_uri(path));
    }
    result
}

const NOTHING_INDEXED: &str = "no pictures are indexed yet: open Rabisco, or run `rabisco index <folder>`";

/// a sketch from a vector `.json` file or a drawing on white paper.
fn load_sketch(path: &Path) -> Result<RgbaImage> {
    let unreadable = || format!("cannot read {}", path.display());
    if path.extension().is_some_and(|e| e == "json") {
        let json = std::fs::read(path).with_context(unreadable)?;
        let sketch: Sketch = serde_json::from_slice(&json).with_context(unreadable)?;
        let width = 512;
        let height = (width as f32 / sketch.aspect.max(0.1)).round() as u32;
        return Ok(sketch.render(width, height.clamp(64, 2048), 3.0));
    }
    let image = rabisco_library::decode::load(path).with_context(unreadable)?.image;
    Ok(RgbaImage::from_paper(&image))
}

fn preview(library: &Library, path: &Path) -> Result<RgbImage> {
    library.preview(path).with_context(|| format!("cannot read {}", path.display()))
}

/// `path` as the index spells it: the window keeps the symbolic links in a
/// folder's name, `rabisco index` resolves them.
fn as_indexed(library: &Library, path: &Path) -> Result<PathBuf> {
    let resolved = std::fs::canonicalize(path).with_context(|| format!("{} not found", path.display()))?;
    let typed = std::path::absolute(path)?;
    let known = library.contains(&typed) || library.count_in(std::slice::from_ref(&typed)) > 0;
    Ok(if known { typed } else { resolved })
}

/// A file is a valid example, but using it as a folder silently matches nothing.
fn indexed_folder(library: &Library, path: &Path) -> Result<PathBuf> {
    let folder = as_indexed(library, path)?;
    if !folder.metadata()?.is_dir() {
        bail!("{} is not a directory", path.display());
    }
    Ok(folder)
}

/// An unplugged drive must reach the scanner so it can preserve the old rows
/// and process the other roots. Keep reporting misspelled paths as errors.
fn index_root(library: &Library, path: &Path) -> Result<PathBuf> {
    match std::fs::canonicalize(path) {
        Ok(root) => Ok(root),
        Err(error) => {
            let typed = std::path::absolute(path)?;
            if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::PermissionDenied)
                && library.count_in(std::slice::from_ref(&typed)) > 0
            {
                return Ok(typed);
            }
            Err(error).with_context(|| format!("cannot resolve {}", path.display()))
        }
    }
}

fn report(started: Instant) -> impl Fn(Progress) + Sync {
    move |p: Progress| {
        if p.total == 0 {
            return;
        }
        let rate = p.done as f32 / started.elapsed().as_secs_f32().max(1e-3);
        let _ = write!(io::stderr(), "\rdescribing {}/{} pictures ({rate:.1}/s)   ", p.done, p.total);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STANDALONE: Desktop = Desktop { decoder: None, host_path: Path::to_path_buf };

    fn args(list: &[&str]) -> Vec<OsString> {
        std::iter::once("rabisco").chain(list.iter().copied()).map(OsString::from).collect()
    }

    #[test]
    fn the_window_keeps_its_own_arguments() {
        for list in [&[][..], &["photo.jpg"], &["--gapplication-service"], &["./search"], &["--cached"]] {
            assert!(!is_command_line(&args(list)), "{list:?}");
        }
        for list in [&["search"][..], &["mcp"], &["--help"], &["--cache", "/tmp/x", "info"], &["--threads=2", "index"]]
        {
            assert!(is_command_line(&args(list)), "{list:?}");
        }
    }

    fn index_one(root: &Path, path: &Path) {
        use std::os::unix::ffi::OsStrExt;
        let image = RgbImage::filled(8, 8, [1, 2, 3]);
        let mut index = rabisco_core::IndexBuilder::new("test", 1);
        let signature = rabisco_core::Signature {
            semantic: vec![0.0],
            shape: rabisco_core::ShapeMap::of_photo(&image),
            color: rabisco_core::ColorGrid::of(&image),
        };
        index.push(path.as_os_str().as_bytes(), rabisco_core::Meta::default(), &signature);
        index.write(&mut std::fs::File::create(root.join("index.rbx")).unwrap()).unwrap();
    }

    #[test]
    fn a_known_offline_root_is_distinct_from_a_misspelled_path() {
        let dir = tempfile::tempdir().unwrap();
        let drive = dir.path().join("drive");
        index_one(dir.path(), &drive.join("photo.png"));
        let library = Library::open(dir.path(), None).unwrap();
        assert!(!drive.exists());
        assert_eq!(index_root(&library, &drive).unwrap(), drive);
        assert!(index_root(&library, &dir.path().join("driv")).is_err());
        assert!(index_root(&library, &drive.join("unknown")).is_err());
        assert_eq!(index_root(&library, dir.path()).unwrap(), dir.path().canonicalize().unwrap());
    }

    #[test]
    fn a_folder_is_found_as_the_window_or_the_command_line_indexed_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (real, link) = (root.join("real"), root.join("link"));
        std::fs::create_dir(&real).unwrap();
        std::fs::write(real.join("a.png"), b"").unwrap();
        std::os::unix::fs::symlink(&real, &link).unwrap();
        for (indexed, other) in [(&link, &real), (&real, &link)] {
            index_one(&root, &indexed.join("a.png"));
            let library = Library::open(&root, None).unwrap();
            assert_eq!(indexed_folder(&library, &link).unwrap(), *indexed);
            assert_eq!(as_indexed(&library, &link.join("a.png")).unwrap(), indexed.join("a.png"));
            assert!(indexed_folder(&library, &link.join("a.png")).unwrap_err().to_string().contains("not a directory"));
            assert_eq!(as_indexed(&library, other).unwrap(), real, "not indexed under that name");
        }
        assert!(as_indexed(&Library::open(&root, None).unwrap(), &root.join("missing")).is_err());
    }

    #[test]
    fn command_line_and_mcp_resolve_the_same_desktop_thumbnail_key() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static LOOKUPS: AtomicUsize = AtomicUsize::new(0);
        let desktop = Desktop {
            decoder: None,
            host_path: |path| {
                LOOKUPS.fetch_add(1, Ordering::Relaxed);
                Path::new("/home/ana").join(path.file_name().unwrap())
            },
        };
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("example.heic");
        std::fs::write(&file, b"no decoder").unwrap();
        index_one(dir.path(), &file);
        let mut options = args(&["search", "--like"]);
        options.push(file.clone().into());
        let mut cli = Cli::try_parse_from(options).unwrap();
        cli.cache = Some(dir.path().into());
        cli.model = Some(dir.path().into());
        assert!(run(cli, desktop).is_err());
        assert_eq!(LOOKUPS.load(Ordering::Relaxed), 1);
        let mut searcher = mcp::LibrarySearcher {
            cache: dir.path().into(),
            model_dir: Some(dir.path().into()),
            threads: 1,
            model: None,
            desktop,
        };
        let query = mcp::Query { example: Some(file), ..mcp::Query::default() };
        assert!(mcp::Searcher::search(&mut searcher, &query).is_err());
        assert_eq!(LOOKUPS.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn a_text_only_search_does_not_open_disabled_images() {
        let dir = tempfile::tempdir().unwrap();
        index_one(dir.path(), &dir.path().join("a.png"));
        for option in ["--sketch", "--like"] {
            for (weights, expected) in [("0,0,0,1", "loading"), ("1,0,0,1", "cannot read")] {
                let mut options = args(&["search", "--text", "blue", "--weights", weights, option]);
                options.push(dir.path().join("missing.png").into());
                let mut cli = Cli::try_parse_from(options).unwrap();
                cli.cache = Some(dir.path().into());
                // No model is installed here. Only the text-only search gets as far as loading it.
                cli.model = Some(dir.path().into());
                let error = run(cli, STANDALONE).unwrap_err().to_string();
                assert!(error.starts_with(expected), "{option} {weights}: {error}");
            }
        }
    }

    #[test]
    fn searches_need_at_least_one_active_cue() {
        for (options, message) in [
            (vec!["search", "--text", "!!!"], "give at least one"),
            (vec!["search", "--text", "blue square", "--weights", "1,0.3,1,0"], "disables every"),
            (vec!["search", "--like", "example.jpg", "--weights", "0,0,0,1"], "disables every"),
        ] {
            let mut cli = Cli::try_parse_from(args(&options)).unwrap();
            cli.model = Some("unused".into());
            assert!(run(cli, STANDALONE).unwrap_err().to_string().contains(message));
        }
    }

    #[test]
    fn commands_and_their_options_are_recognised() {
        assert!(Cli::try_parse_from(args(&["search", "--text", "a dog"])).is_ok());
        assert!(Cli::try_parse_from(args(&["--cache", "/tmp/x", "info"])).is_ok());
        assert!(Cli::try_parse_from(args(&["index"])).is_ok());
    }
}
