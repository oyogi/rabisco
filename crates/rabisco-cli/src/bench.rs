//! the sketchy memory-recall benchmark, run through the shipped engine.
//!
//! sketchy (sangkloy et al., siggraph 2016) asked people to draw a photo
//! *from memory* right after it was hidden: exactly what rabisco users do.
//! each query is one such drawing, and success means finding its photo.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use anyhow::{Context, Result};
use rabisco_core::{Probe, Query, RgbaImage, ShapeMap, ShapeQuery};
use rabisco_library::{Library, Weights};
use rabisco_model::Model;

mod text;

#[derive(clap::Args)]
pub struct Args {
    /// Sketchy root, holding `photo/` and `sketch/`.
    #[arg(long, env = "SKETCHY_ROOT")]
    root: Option<PathBuf>,
    /// Gallery size: the test and validation photos (2,500) or all 12,500.
    #[arg(long, value_enum, default_value = "small")]
    gallery: GallerySize,
    /// Which photos' sketches, or which categories' names, are the queries.
    #[arg(long, value_enum, default_value = "test")]
    split: Split,
    /// Sketches per photo used as queries.
    #[arg(long, default_value_t = 1)]
    per_photo: usize,
    /// Also report a range of weights, or of prompts for text (for tuning on `--split val`).
    #[arg(long)]
    sweep: bool,
    /// Query with the human sketches, with colour paintings made from the
    /// photos themselves (a synthetic stand-in for painting from memory), or
    /// with the category names typed in five languages.
    #[arg(long, value_enum, default_value = "sketches")]
    queries: Queries,
}

#[derive(Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
enum Queries {
    Sketches,
    Paintings,
    Text,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum GallerySize {
    Small,
    Full,
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum Split {
    Test,
    Val,
}

struct Dataset {
    gallery: Vec<PathBuf>,
    queries: Vec<(PathBuf, PathBuf)>, // (sketch, photo)
}

fn dataset(root: &Path, args: &Args) -> Result<Dataset> {
    let photos = root.join("photo/tx_000000000000");
    let sketches = root.join("sketch/tx_000000000000");
    let mut categories: Vec<PathBuf> = std::fs::read_dir(&photos)
        .with_context(|| format!("{} not found", photos.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    categories.sort();
    let wanted = match args.split {
        Split::Test => 0,
        Split::Val => 1,
    };
    let (mut gallery, mut queries) = (Vec::new(), Vec::new());
    for category in categories {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&category)?.filter_map(|e| e.ok().map(|e| e.path())).collect();
        files.sort();
        for (i, photo) in files.into_iter().enumerate() {
            if matches!(args.gallery, GallerySize::Full) || i % 10 <= 1 {
                gallery.push(photo.clone());
            }
            if i % 10 != wanted {
                continue;
            }
            let stem = photo.file_stem().and_then(|s| s.to_str()).unwrap_or_default().to_owned();
            let dir = sketches.join(category.file_name().unwrap_or_default());
            let mut drawn: Vec<PathBuf> = std::fs::read_dir(&dir)?
                .filter_map(|e| e.ok().map(|e| e.path()))
                .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(&format!("{stem}-"))))
                .collect();
            drawn.sort();
            queries.extend(drawn.into_iter().take(args.per_photo).map(|s| (s, photo.clone())));
        }
    }
    Ok(Dataset { gallery, queries })
}

#[derive(Default)]
struct Score {
    ranks: Vec<usize>,
}

impl Score {
    fn line(&self, label: &str) -> String {
        let n = self.ranks.len() as f32;
        let at = |k: usize| self.ranks.iter().filter(|&&r| r < k).count() as f32 / n * 100.0;
        let mut sorted = self.ranks.clone();
        sorted.sort_unstable();
        let median = sorted.get(sorted.len() / 2).map_or(0, |r| r + 1);
        format!("| {label:<28} | {:>5.1} | {:>6.1} | {:>6.1} | {median:>5} |", at(1), at(10), at(50))
    }
}

struct Gallery {
    data: Dataset,
    library: Library,
    label: &'static str,
    per_second: f32,
}

fn open_gallery(args: &Args, model: &Model) -> Result<Gallery> {
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let root = args.root.clone().unwrap_or_else(|| home.join(".cache/rabisco-dev/datasets/sketchy/sketchy"));
    let data = dataset(&root, args)?;
    let label = match args.gallery {
        GallerySize::Small => "small",
        GallerySize::Full => "full",
    };
    let cache = rabisco_library::xdg::cache_dir().with_file_name("rabisco-bench").join(label);
    let library = Library::open(&cache, None)?;
    let started = Instant::now();
    let stats = library.index_files(model, &data.gallery, &crate::report(started), &AtomicBool::new(false))?;
    eprintln!();
    let index_secs = started.elapsed().as_secs_f32();
    let per_second = if stats.described > 0 { stats.described as f32 / index_secs } else { f32::NAN };
    Ok(Gallery { data, library, label, per_second })
}

pub fn run(args: &Args, model: &Model) -> Result<()> {
    if args.queries == Queries::Text {
        return text::run(args, model, &open_gallery(args, model)?);
    }
    let Gallery { data, library, label, per_second } = open_gallery(args, model)?;

    let gallery_rank = |q: &Query, target: &Path| -> usize {
        let found = library.run(q, None, data.gallery.len());
        found.iter().position(|f| f.path == target).unwrap_or(found.len())
    };
    let weights = Weights::default();
    let sweep: Vec<f32> = if args.sweep { vec![0.0, 0.1, 0.2, 0.3, 0.5, 0.75, 1.0] } else { vec![weights.shape] };
    let mut raw = Score::default();
    let mut centred = Score::default();
    let mut fused: Vec<Score> = sweep.iter().map(|_| Score::default()).collect();
    let mut latencies = Vec::with_capacity(data.queries.len());

    let colour_sweep = [0.0, 0.3, 0.6, 1.0, 1.5];
    let mut coloured: Vec<Score> = colour_sweep.iter().map(|_| Score::default()).collect();
    for (n, (sketch, photo)) in data.queries.iter().enumerate() {
        let drawing = match args.queries {
            Queries::Sketches | Queries::Text => RgbaImage::from_paper(&rabisco_library::decode::load(sketch)?.image),
            Queries::Paintings => paint(&rabisco_library::decode::load(photo)?.image, n as u64),
        };
        let t = Instant::now();
        let paper = drawing.on_paper();
        let embedding = model.embed_photos(&[&paper])?.remove(0);
        let shape = ShapeMap::of_sketch(&drawing).map(ShapeQuery::new);
        let probe = |e: Vec<f32>| Query { probes: vec![Probe { embedding: e, weight: 1.0 }], ..Query::default() };
        // the app's own path, so the benchmark measures what users run
        let centred_probe = model.embed_sketch(&paper)?;
        let mut query = probe(centred_probe.clone());
        query.shape = shape.clone().map(|s| (s, weights.shape));
        let _ = library.run(&query, None, 50);
        latencies.push(t.elapsed().as_secs_f64() * 1000.0);

        raw.ranks.push(gallery_rank(&probe(embedding), photo));
        centred.ranks.push(gallery_rank(&probe(centred_probe.clone()), photo));
        for (score, &w) in fused.iter_mut().zip(&sweep) {
            let mut q = probe(centred_probe.clone());
            q.shape = shape.clone().map(|s| (s, w));
            score.ranks.push(gallery_rank(&q, photo));
        }
        if args.queries == Queries::Paintings {
            let colour = rabisco_core::ColorQuery::of_sketch(&drawing);
            for (score, &w) in coloured.iter_mut().zip(&colour_sweep) {
                let mut q = probe(centred_probe.clone());
                q.shape = shape.clone().map(|s| (s, weights.shape));
                q.color = colour.clone().map(|c| (c, w));
                score.ranks.push(gallery_rank(&q, photo));
            }
        }
        if n % 50 == 0 {
            eprint!("\rquery {}/{}   ", n + 1, data.queries.len());
        }
    }
    eprintln!();

    latencies.sort_by(f64::total_cmp);
    let pct = |p: f64| latencies[((latencies.len() - 1) as f64 * p) as usize];
    println!(
        "Sketchy memory recall: {} queries, {} photos ({label} gallery)\n",
        data.queries.len(),
        data.gallery.len()
    );
    println!("| {:<28} | {:>5} | {:>6} | {:>6} | {:>5} |", "cues", "@1 %", "@10 %", "@50 %", "medR");
    println!("|{:-<30}|{:-<7}|{:-<8}|{:-<8}|{:-<7}|", "", "", "", "", "");
    println!("{}", raw.line("semantic"));
    println!("{}", centred.line("semantic, gap-corrected"));
    for (score, w) in fused.iter().zip(&sweep) {
        println!("{}", score.line(&format!("+ shape (w = {w})")));
    }
    if args.queries == Queries::Paintings {
        for (score, w) in coloured.iter().zip(&colour_sweep) {
            println!("{}", score.line(&format!("+ shape + colour (w = {w})")));
        }
    }
    println!();
    println!("query latency  median {:.0} ms, p95 {:.0} ms (encode + rank)", pct(0.5), pct(0.95));
    println!("index          {:.0} bytes/picture", library.index_bytes() as f64 / data.gallery.len() as f64);
    if per_second.is_finite() {
        println!("indexing       {per_second:.1} pictures/s");
    }
    println!("peak memory    {} MB", peak_rss_mb());
    Ok(())
}

/// the palette of the gnome app.
const PALETTE: [[u8; 3]; 9] = [
    [0, 0, 0],
    [0x35, 0x84, 0xe4],
    [0x33, 0xd1, 0x7a],
    [0xf6, 0xd3, 0x2d],
    [0xff, 0x78, 0x00],
    [0xe0, 0x1b, 0x24],
    [0x91, 0x41, 0xac],
    [0x98, 0x6a, 0x44],
    [0xff, 0xff, 0xff],
];

/// a crude painting of `photo`, as someone might make from memory: a 4x4
/// grid of blobs, each in the palette colour nearest to that region,
/// slightly misplaced and with paper showing between them.
fn paint(photo: &rabisco_core::RgbImage, seed: u64) -> RgbaImage {
    const SIZE: u32 = 256;
    const CELLS: u32 = 4;
    let means = photo.resample(CELLS, CELLS);
    let lab = |c: [f32; 3]| rabisco_core::image::srgb_to_lab(c);
    let mut data = vec![0u8; (SIZE * SIZE * 4) as usize];
    let mut rng = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut next = || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng % 1000) as f32 / 1000.0 - 0.5
    };
    let cell = (SIZE / CELLS) as f32;
    for (i, c) in means.as_chunks::<3>().0.iter().enumerate() {
        let target = lab(*c);
        let colour = PALETTE
            .iter()
            .min_by(|a, b| {
                let d = |p: &[u8; 3]| {
                    let q = lab(p.map(f32::from));
                    (q[0] - target[0]).powi(2) + (q[1] - target[1]).powi(2) + (q[2] - target[2]).powi(2)
                };
                d(a).total_cmp(&d(b))
            })
            .copied()
            .unwrap_or([0; 3]);
        let (cx, cy) = (
            ((i as u32 % CELLS) as f32 + 0.5 + 0.3 * next()) * cell,
            ((i as u32 / CELLS) as f32 + 0.5 + 0.3 * next()) * cell,
        );
        let radius = cell * (0.55 + 0.1 * next());
        for y in 0..SIZE {
            for x in 0..SIZE {
                if (x as f32 - cx).hypot(y as f32 - cy) < radius {
                    let o = ((y * SIZE + x) * 4) as usize;
                    data[o..o + 4].copy_from_slice(&[colour[0], colour[1], colour[2], 255]);
                }
            }
        }
    }
    RgbaImage::from_raw(SIZE, SIZE, data).expect("painting size")
}

fn peak_rss_mb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| s.lines().find(|l| l.starts_with("VmHWM:"))?.split_whitespace().nth(1)?.parse::<u64>().ok())
        .map_or(0, |kb| kb / 1024)
}
