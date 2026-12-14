//! Multi-cue ranking.
//!
//! Each cue (a semantic probe, the shape of the strokes, the painted colours)
//! scores every candidate. Raw scores live on unrelated scales, so each cue is
//! standardised over the candidate set (z-scores) before a weighted sum; the
//! fused ranking stays meaningful whichever cues a query happens to carry.

use crate::{color::ColorQuery, index::Index, kernels, semantic, shape::ShapeQuery};

/// A semantic probe: an embedding from a sketch, an example picture or text.
#[derive(Clone, Debug)]
pub struct Probe {
    /// Unit-length, centred embedding.
    pub embedding: Vec<f32>,
    pub weight: f32,
}

/// Everything known about what the user is looking for.
#[derive(Clone, Debug, Default)]
pub struct Query {
    pub probes: Vec<Probe>,
    pub shape: Option<(ShapeQuery, f32)>,
    pub color: Option<(ColorQuery, f32)>,
}

/// One ranked result.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// Position in the index.
    pub index: usize,
    /// Fused score; only meaningful relative to other hits of the same query.
    pub score: f32,
}

impl Query {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.probes.is_empty() && self.shape.is_none() && self.color.is_none()
    }

    /// Ranks `candidates` (all entries when `None`) and returns the best `k`.
    #[must_use]
    pub fn run<B: AsRef<[u8]> + Sync>(&self, index: &Index<B>, candidates: Option<&[u32]>, k: usize) -> Vec<Hit> {
        let all: Vec<u32>;
        let candidates = if let Some(c) = candidates {
            c
        } else {
            all = (0..index.len() as u32).collect();
            &all
        };
        if candidates.is_empty() || self.is_empty() || k == 0 {
            return Vec::new();
        }

        let mut total = vec![0.0f32; candidates.len()];
        for probe in &self.probes {
            let mut q = vec![0i8; probe.embedding.len()];
            semantic::quantize(&probe.embedding, &mut q);
            let raw = score_all(candidates, |i| {
                let (v, scale) = index.semantic(i);
                kernels::dot_i8(&q, v) as f32 * scale
            });
            accumulate(&mut total, &raw, probe.weight);
        }
        if let Some((shape, weight)) = &self.shape {
            let raw = score_all(candidates, |i| shape.score(index.shape(i)));
            accumulate(&mut total, &raw, *weight);
        }
        if let Some((color, weight)) = &self.color {
            let raw = score_all(candidates, |i| color.score(index.color(i)));
            accumulate(&mut total, &raw, *weight);
        }

        let mut hits: Vec<Hit> =
            candidates.iter().zip(total).map(|(&i, score)| Hit { index: i as usize, score }).collect();
        let k = k.min(hits.len());
        let by_score = |a: &Hit, b: &Hit| b.score.total_cmp(&a.score).then(a.index.cmp(&b.index));
        if k < hits.len() {
            hits.select_nth_unstable_by(k - 1, by_score);
            hits.truncate(k);
        }
        hits.sort_unstable_by(by_score);
        hits
    }
}

/// Adds `weight * zscore(raw)` to `total`.
fn accumulate(total: &mut [f32], raw: &[f32], weight: f32) {
    let n = raw.len() as f32;
    let mean = raw.iter().sum::<f32>() / n;
    let std = (raw.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / n).sqrt();
    if std < 1e-6 || weight == 0.0 {
        return; // a cue that cannot tell candidates apart only adds noise
    }
    for (t, r) in total.iter_mut().zip(raw) {
        *t += weight * (r - mean) / std;
    }
}

#[cfg(feature = "parallel")]
fn score_all(candidates: &[u32], f: impl Fn(usize) -> f32 + Sync) -> Vec<f32> {
    use rayon::prelude::*;
    candidates.par_iter().with_min_len(1024).map(|&i| f(i as usize)).collect()
}

#[cfg(not(feature = "parallel"))]
fn score_all(candidates: &[u32], f: impl Fn(usize) -> f32) -> Vec<f32> {
    candidates.iter().map(|&i| f(i as usize)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        color::ColorGrid,
        image::RgbImage,
        index::{AlignedBytes, IndexBuilder, Meta, Signature},
        shape::ShapeMap,
    };

    fn unit(v: &[f32]) -> Vec<f32> {
        let mut v = v.to_vec();
        semantic::normalize(&mut v);
        v
    }

    fn index(embeddings: &[[f32; 3]]) -> Index<AlignedBytes> {
        let mut b = IndexBuilder::new("m", 3);
        for (i, e) in embeddings.iter().enumerate() {
            let img = RgbImage::filled(8, 8, [i as u8 * 50, 0, 0]);
            let sig = Signature { semantic: unit(e), shape: ShapeMap::of_photo(&img), color: ColorGrid::of(&img) };
            b.push(format!("{i}").as_bytes(), Meta::default(), &sig);
        }
        let mut out = Vec::new();
        b.write(&mut out).unwrap();
        Index::open(AlignedBytes::copy_from(&out)).unwrap()
    }

    #[test]
    fn ranks_by_semantic_similarity() {
        let idx = index(&[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.7, 0.7, 0.0], [0.0, 0.0, 1.0]]);
        let query =
            Query { probes: vec![Probe { embedding: unit(&[1.0, 0.1, 0.0]), weight: 1.0 }], ..Query::default() };
        let hits = query.run(&idx, None, 2);
        let ids: Vec<&[u8]> = hits.iter().map(|h| idx.id(h.index)).collect();
        assert_eq!(ids, [b"0", b"2"]);
        assert!(hits[0].score > hits[1].score);
    }

    #[test]
    fn respects_candidate_subset_and_k() {
        let idx = index(&[[1.0, 0.0, 0.0], [0.9, 0.1, 0.0], [0.0, 1.0, 0.0]]);
        let query =
            Query { probes: vec![Probe { embedding: unit(&[1.0, 0.0, 0.0]), weight: 1.0 }], ..Query::default() };
        let hits = query.run(&idx, Some(&[1, 2]), 10);
        assert_eq!(hits.iter().map(|h| h.index).collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn empty_query_returns_nothing() {
        let idx = index(&[[1.0, 0.0, 0.0]]);
        assert_eq!(Query::default().run(&idx, None, 5), Vec::<Hit>::new());
    }

    #[test]
    fn zscore_ignores_flat_cues() {
        let mut total = vec![1.0, 2.0];
        accumulate(&mut total, &[5.0, 5.0], 3.0);
        assert_eq!(total, [1.0, 2.0]);
        accumulate(&mut total, &[0.0, 2.0], 1.0);
        assert_eq!(total, [0.0, 3.0]);
    }
}
