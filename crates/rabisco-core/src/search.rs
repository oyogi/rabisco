//! multi-cue ranking.
//!
//! each cue (a semantic probe, the shape of the strokes, the painted colours)
//! scores every candidate on its own scale, so scores become z-scores over the
//! candidate set before the weighted sum.

use crate::{color::ColorQuery, index::Index, index::Signature, kernels, semantic, shape::ShapeQuery};

#[derive(Clone, Debug)]
pub struct Probe {
    /// unit length, centred unless it comes from a photo.
    pub embedding: Vec<f32>,
    pub weight: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Query {
    pub probes: Vec<Probe>,
    pub shape: Option<(ShapeQuery, f32)>,
    pub color: Option<(ColorQuery, f32)>,
    /// the picture a "more like this" query was made from. scored like any
    /// candidate, it gives the fused score of an identical picture: 100%.
    pub reference: Option<Signature>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub index: usize,
    /// only comparable with hits of the same query.
    pub score: f32,
    /// share of the reference picture's own score, in `0..=1`.
    pub similarity: Option<f32>,
}

impl Query {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.probes.is_empty() && self.shape.is_none() && self.color.is_none()
    }

    /// ranks `candidates` (every entry when `None`) and returns the best `k`.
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

        let reference = self.reference.as_ref();
        let mut total = vec![0.0f32; candidates.len()];
        let mut ideal = 0.0f32;
        for probe in &self.probes {
            let mut q = vec![0i8; probe.embedding.len()];
            semantic::quantize(&probe.embedding, &mut q);
            let raw = score_all(candidates, |i| {
                let (v, scale) = index.semantic(i);
                kernels::dot_i8(&q, v) as f32 * scale
            });
            let own = reference.map(|r| {
                let mut v = vec![0i8; r.semantic.len()];
                let scale = semantic::quantize(&r.semantic, &mut v);
                kernels::dot_i8(&q, &v) as f32 * scale
            });
            ideal += accumulate(&mut total, &raw, probe.weight, own);
        }
        if let Some((shape, weight)) = &self.shape {
            let raw = score_all(candidates, |i| shape.score(index.shape(i)));
            ideal += accumulate(&mut total, &raw, *weight, reference.map(|r| shape.score(&r.shape.0)));
        }
        if let Some((color, weight)) = &self.color {
            let raw = score_all(candidates, |i| color.score(index.color(i)));
            ideal += accumulate(&mut total, &raw, *weight, reference.map(|r| color.score(&r.color.0)));
        }
        let ideal = reference.is_some().then_some(ideal).filter(|&i| i > 1e-6);

        let mut hits: Vec<Hit> = candidates
            .iter()
            .zip(total)
            .map(|(&i, score)| Hit { index: i as usize, score, similarity: ideal.map(|m| (score / m).clamp(0.0, 1.0)) })
            .collect();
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

/// adds `weight * zscore(raw)` to `total` and returns the same for `own`.
fn accumulate(total: &mut [f32], raw: &[f32], weight: f32, own: Option<f32>) -> f32 {
    let n = raw.len() as f32;
    let mean = raw.iter().sum::<f32>() / n;
    let std = (raw.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / n).sqrt();
    if std < 1e-6 || weight == 0.0 {
        return 0.0; // a cue that cannot tell candidates apart only adds noise
    }
    for (t, r) in total.iter_mut().zip(raw) {
        *t += weight * (r - mean) / std;
    }
    own.map_or(0.0, |o| weight * (o - mean) / std)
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
        index::{AlignedBytes, IndexBuilder, Meta},
        shape::ShapeMap,
    };

    fn unit(v: &[f32]) -> Vec<f32> {
        let mut v = v.to_vec();
        semantic::normalize(&mut v);
        v
    }

    fn signature(embedding: &[f32], shade: u8) -> Signature {
        let img = RgbImage::filled(8, 8, [shade, 0, 0]);
        Signature { semantic: unit(embedding), shape: ShapeMap::of_photo(&img), color: ColorGrid::of(&img) }
    }

    fn index(embeddings: &[[f32; 3]]) -> Index<AlignedBytes> {
        let mut b = IndexBuilder::new("m", 3);
        for (i, e) in embeddings.iter().enumerate() {
            b.push(format!("{i}").as_bytes(), Meta::default(), &signature(e, i as u8 * 50));
        }
        let mut out = Vec::new();
        b.write(&mut out).unwrap();
        Index::open(AlignedBytes::copy_from(&out)).unwrap()
    }

    fn probe(v: &[f32]) -> Query {
        Query { probes: vec![Probe { embedding: unit(v), weight: 1.0 }], ..Query::default() }
    }

    #[test]
    fn ranks_by_semantic_similarity() {
        let idx = index(&[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.7, 0.7, 0.0], [0.0, 0.0, 1.0]]);
        let hits = probe(&[1.0, 0.1, 0.0]).run(&idx, None, 2);
        let ids: Vec<&[u8]> = hits.iter().map(|h| idx.id(h.index)).collect();
        assert_eq!(ids, [b"0", b"2"]);
        assert!(hits[0].score > hits[1].score);
        assert!(hits.iter().all(|h| h.similarity.is_none()));
    }

    #[test]
    fn respects_candidate_subset_and_k() {
        let idx = index(&[[1.0, 0.0, 0.0], [0.9, 0.1, 0.0], [0.0, 1.0, 0.0]]);
        let hits = probe(&[1.0, 0.0, 0.0]).run(&idx, Some(&[1, 2]), 10);
        assert_eq!(hits.iter().map(|h| h.index).collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn empty_query_returns_nothing() {
        let idx = index(&[[1.0, 0.0, 0.0]]);
        assert_eq!(Query::default().run(&idx, None, 5), Vec::<Hit>::new());
    }

    #[test]
    fn identical_picture_is_fully_similar() {
        let idx = index(&[[1.0, 0.0, 0.0], [0.8, 0.6, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
        let mut query = probe(&[1.0, 0.0, 0.0]);
        query.reference = Some(signature(&[1.0, 0.0, 0.0], 0));
        let hits = query.run(&idx, None, 4);
        let similarity: Vec<f32> = hits.iter().map(|h| h.similarity.unwrap()).collect();
        assert_eq!(hits[0].index, 0);
        assert!(similarity[0] > 0.99, "{similarity:?}");
        assert!(similarity.windows(2).all(|w| w[0] >= w[1]), "follows the ranking: {similarity:?}");
        assert!(similarity[1] < 0.9 && similarity[3] == 0.0, "{similarity:?}");
    }

    #[test]
    fn indexed_reference_scores_itself_exactly() {
        // the query comes from a slightly different decode of picture 1
        let idx = index(&[[1.0, 0.0, 0.0], [0.8, 0.6, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
        let mut query = probe(&[0.78, 0.62, 0.01]);
        query.shape = Some((ShapeQuery::new(signature(&[0.0; 3], 60).shape), 0.5));
        query.reference = Some(idx.signature(1));
        let hits = query.run(&idx, None, 4);
        let own = hits.iter().find(|h| h.index == 1).unwrap();
        assert!((own.similarity.unwrap() - 1.0).abs() < 1e-5, "{own:?}");
    }

    #[test]
    fn zscore_ignores_flat_cues() {
        let mut total = vec![1.0, 2.0];
        assert_eq!(accumulate(&mut total, &[5.0, 5.0], 3.0, Some(5.0)), 0.0);
        assert_eq!(total, [1.0, 2.0]);
        assert_eq!(accumulate(&mut total, &[0.0, 2.0], 1.0, Some(2.0)), 1.0);
        assert_eq!(total, [0.0, 3.0]);
    }
}
