//! text queries: each sketchy category name, as a person would type it in
//! several languages, should bring up that category's photos. even categories
//! are the test split, odd ones validation, so prompts are never tuned on the
//! words they are scored with.

use anyhow::{Result, ensure};
use rabisco_core::{Probe, Query, semantic};
use rabisco_library::Request;
use rabisco_model::Model;

use super::{Args, Gallery, Split};

/// hand-written names: the sketchy folder, then one column per language.
const NAMES: &str = include_str!("categories.tsv");

enum Prompt {
    /// the query the app builds from the typed text.
    Shipped,
    /// the text with punctuation deleted, as siglip's own canonicalisation does.
    Glued,
    /// embeddings of these templates, averaged.
    Templates(fn(&str) -> Vec<&'static str>),
}

const VARIANTS: [(&str, Prompt); 5] = [
    ("default", Prompt::Shipped),
    ("punctuation deleted", Prompt::Glued),
    ("a photo of a {}.", Prompt::Templates(|_| vec!["a photo of a {}."])),
    ("in the query's language", Prompt::Templates(|lang| vec![native(lang)])),
    ("mean of {} and a photo of a {}.", Prompt::Templates(|_| vec!["{}", "a photo of a {}."])),
];

fn native(lang: &str) -> &'static str {
    match lang {
        "pt" => "uma foto de {}.",
        "es" => "una foto de {}.",
        "fr" => "une photo de {}.",
        "de" => "ein Foto von {}.",
        _ => "a photo of a {}.",
    }
}

#[derive(Default)]
struct Score {
    top1: f32,
    top10: f32,
    ap: f32,
    n: usize,
}

impl Score {
    /// `relevant[i]`: whether the i-th result belongs to the category.
    fn add(&mut self, relevant: &[bool]) {
        let total = relevant.iter().filter(|&&r| r).count().max(1) as f32;
        let (mut hits, mut ap) = (0.0, 0.0);
        for (i, _) in relevant.iter().enumerate().filter(|(_, r)| **r) {
            hits += 1.0;
            ap += hits / (i + 1) as f32;
        }
        self.top1 += f32::from(u8::from(relevant.first() == Some(&true)));
        self.top10 += relevant.iter().take(10).filter(|&&r| r).count() as f32 / 10.0;
        self.ap += ap / total;
        self.n += 1;
    }

    fn cells(&self) -> String {
        let n = self.n.max(1) as f32 / 100.0;
        format!("{:>5.1} | {:>5.1} | {:>5.1}", self.top1 / n, self.top10 / n, self.ap / n)
    }
}

fn query(model: &Model, variant: &Prompt, lang: &str, name: &str) -> Result<Query> {
    let typed = |text: String| Request { text: Some(text), ..Request::default() };
    Ok(match variant {
        Prompt::Shipped => rabisco_library::build_query(model, &typed(name.to_owned()))?,
        Prompt::Glued => {
            let glued = name.chars().filter(|c| !c.is_ascii_punctuation()).collect();
            rabisco_library::build_query(model, &typed(glued))?
        }
        Prompt::Templates(templates) => {
            let mut sum = vec![0.0f32; model.spec().dim];
            for template in templates(lang) {
                let e = model.embed_text(&template.replace("{}", name))?;
                sum.iter_mut().zip(&e).for_each(|(s, x)| *s += x);
            }
            semantic::normalize(&mut sum);
            Query { probes: vec![Probe { embedding: sum, weight: 1.0 }], ..Query::default() }
        }
    })
}

pub fn run(args: &Args, model: &Model, gallery: &Gallery) -> Result<()> {
    let mut lines = NAMES.lines();
    let languages: Vec<&str> = lines.next().unwrap_or_default().split('\t').skip(1).collect();
    let wanted = match args.split {
        Split::Test => 0,
        Split::Val => 1,
    };
    let rows: Vec<Vec<&str>> =
        lines.enumerate().filter(|(i, _)| i % 2 == wanted).map(|(_, l)| l.split('\t').collect()).collect();
    let variants = if args.sweep { &VARIANTS[..] } else { &VARIANTS[..1] };
    let n = gallery.data.gallery.len();
    let mut scores: Vec<Vec<Score>> =
        variants.iter().map(|_| languages.iter().map(|_| Score::default()).collect()).collect();
    for (q, row) in rows.iter().enumerate() {
        eprint!("\rcategory {}/{}   ", q + 1, rows.len());
        for ((lang, name), l) in languages.iter().zip(&row[1..]).zip(0..) {
            for ((_, variant), score) in variants.iter().zip(&mut scores) {
                let found = gallery.library.run(&query(model, variant, lang, name)?, None, n);
                let relevant: Vec<bool> = found
                    .iter()
                    .map(|f| f.path.parent().and_then(|p| p.file_name()).is_some_and(|c| c == row[0]))
                    .collect();
                ensure!(relevant.iter().any(|&r| r), "missing text target category {}", row[0]);
                score[l].add(&relevant);
            }
        }
    }
    eprintln!();

    println!("Sketchy category names as text: {} per language, {} photos ({} gallery)", rows.len(), n, gallery.label);
    println!("@1: first result from the category; @10: share of the first 10; AP: mean average precision\n");
    print!("| {:<31} |", "prompt");
    for lang in &languages {
        print!(" {lang} @1 |   @10 |    AP |");
    }
    println!();
    print!("|{:-<33}|", "");
    for _ in &languages {
        print!("{:-<7}|{:-<7}|{:-<7}|", "", "", "");
    }
    println!();
    for ((label, _), row) in variants.iter().zip(&scores) {
        print!("| {label:<31} |");
        for s in row {
            print!(" {} |", s.cells());
        }
        println!();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_precision_and_average_precision() {
        let mut s = Score::default();
        s.add(&[false, true, false, true]);
        assert!((s.ap - 0.5).abs() < 1e-6, "hits at ranks 2 and 4: precisions 1/2 and 2/4");
        assert!((s.top10 - 0.2).abs() < 1e-6);
        assert!(s.top1.abs() < 1e-6);
    }

    #[test]
    fn every_category_has_a_name_in_every_language() {
        let width = NAMES.lines().next().unwrap().split('\t').count();
        assert!(NAMES.lines().all(|l| l.split('\t').count() == width && !l.contains("\t\t")));
        assert_eq!(NAMES.lines().count(), 126);
    }
}
