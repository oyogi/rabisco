//! `rabisco-cli`: index folders and search them from a terminal or a script.

mod bench;
mod mcp;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use rabisco_core::{RgbaImage, Sketch};
use rabisco_library::{Library, Progress, Request, Weights, xdg};
use rabisco_model::Model;

#[derive(Parser)]
#[command(version, about = "Find pictures by sketching what you remember")]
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
    /// Search the index; combine any of --sketch, --like and --text.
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
    Bench(bench::Args),
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_env("RABISCO_LOG").unwrap_or_else(|_| "warn".into()))
        .with_writer(std::io::stderr)
        .init();
    let cli = Cli::parse();
    let threads = cli.threads.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, usize::from));
    let model_dir = cli
        .model
        .clone()
        .or_else(|| xdg::model_dir(rabisco_library::DEFAULT_MODEL))
        .context("no model found; install one or pass --model")?;
    let open_model = || Model::open(&model_dir, threads).with_context(|| format!("loading {}", model_dir.display()));
    let cache = cli.cache.clone().unwrap_or_else(xdg::cache_dir);

    match cli.command {
        Command::Index { folders } => {
            let folders = if folders.is_empty() { vec![xdg::pictures_dir()] } else { absolute(&folders)? };
            let library = Library::open(&cache, Some(xdg::thumbnails_dir()))?;
            let started = Instant::now();
            let stats = library.refresh(&open_model()?, &folders, &report(started), &AtomicBool::new(false))?;
            eprintln!();
            println!(
                "{} pictures: {} new or changed, {} unchanged, {} removed, {} unreadable ({:.1}s)",
                stats.pictures,
                stats.described,
                stats.reused,
                stats.removed,
                stats.failed,
                started.elapsed().as_secs_f32()
            );
        }
        Command::Search { sketch, like, text, scope, n, json, weights } => {
            if sketch.is_none() && like.is_none() && text.is_none() {
                bail!("give at least one of --sketch, --like or --text");
            }
            if weights.as_ref().is_some_and(|w| w.len() != 4) {
                bail!("--weights takes four numbers: semantic,shape,colour,text");
            }
            let library = Library::open(&cache, Some(xdg::thumbnails_dir()))?;
            let request = Request {
                sketch: sketch.as_deref().map(load_sketch).transpose()?,
                example: like.as_deref().map(|p| library.preview(p)).transpose()?,
                example_path: like.as_deref().and_then(|p| std::fs::canonicalize(p).ok()),
                text,
                scope: scope.map(|s| absolute(&[s])).transpose()?.map(|mut v| v.remove(0)),
                weights: weights.map_or_else(Weights::default, |w| Weights {
                    semantic: w[0],
                    shape: w[1],
                    color: w[2],
                    text: w[3],
                }),
            };
            let started = Instant::now();
            let found = library.search(&open_model()?, &request, n)?;
            let mut out = std::io::stdout().lock();
            for f in &found {
                if json {
                    let line = serde_json::json!({ "path": f.path, "score": f.score, "similarity": f.similarity });
                    writeln!(out, "{line}")?;
                } else if let Some(s) = f.similarity {
                    writeln!(out, "{:>5.0}%  {}", s * 100.0, f.path.display())?;
                } else {
                    writeln!(out, "{:>6.2}  {}", f.score, f.path.display())?;
                }
            }
            if !json {
                eprintln!("{} results in {} ms", found.len(), started.elapsed().as_millis());
            }
        }
        Command::Info => {
            let library = Library::open(&cache, None)?;
            println!("index:    {}", cache.display());
            println!("pictures: {}", library.len());
            println!("size:     {:.1} MB", library.index_bytes() as f64 / 1e6);
            println!("model:    {}", model_dir.display());
        }
        Command::Bench(args) => bench::run(&args, &open_model()?)?,
        Command::Mcp => {
            let searcher = mcp::LibrarySearcher { cache, model_dir, threads, model: None };
            mcp::Server::new(searcher).serve(std::io::stdin().lock(), std::io::stdout().lock())?;
        }
    }
    Ok(())
}

/// a sketch from a vector `.json` file or a drawing on white paper.
fn load_sketch(path: &Path) -> Result<RgbaImage> {
    if path.extension().is_some_and(|e| e == "json") {
        let sketch: Sketch = serde_json::from_slice(&std::fs::read(path)?)?;
        let width = 512;
        let height = (width as f32 / sketch.aspect.max(0.1)).round() as u32;
        return Ok(sketch.render(width, height.clamp(64, 2048), 3.0));
    }
    let image = rabisco_library::decode::load(path)?.image;
    Ok(RgbaImage::from_paper(&image))
}

fn absolute(paths: &[PathBuf]) -> Result<Vec<PathBuf>> {
    paths.iter().map(|p| std::fs::canonicalize(p).with_context(|| format!("{} not found", p.display()))).collect()
}

fn report(started: Instant) -> impl Fn(Progress) + Sync {
    move |p: Progress| {
        if p.total == 0 {
            return;
        }
        let rate = p.done as f32 / started.elapsed().as_secs_f32().max(1e-3);
        eprint!("\rdescribing {}/{} pictures ({rate:.1}/s)   ", p.done, p.total);
    }
}
