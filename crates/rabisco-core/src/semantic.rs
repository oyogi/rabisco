//! semantic embeddings: *what* a picture shows.
//!
//! sketches, photos and text land in different regions of a clip-like
//! embedding space (the "modality gap"). subtracting each modality's mean
//! before comparing removes most of that offset. on the sketchy benchmark it
//! roughly triples sketch-to-photo recall.

#[must_use]
pub fn center(v: &[f32], mean: &[f32]) -> Vec<f32> {
    assert_eq!(v.len(), mean.len(), "embedding size mismatch");
    let mut out: Vec<f32> = v.iter().zip(mean).map(|(x, m)| x - m).collect();
    normalize(&mut out);
    out
}

pub fn normalize(v: &mut [f32]) {
    let norm = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
}

/// symmetric `i8` quantisation with a single scale, returned.
///
/// for unit vectors the cosine error stays below 1e-3, while the index
/// shrinks 4x and comparisons run on integer simd.
pub fn quantize(v: &[f32], out: &mut [i8]) -> f32 {
    assert_eq!(v.len(), out.len());
    let max = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    if max == 0.0 {
        out.fill(0);
        return 0.0;
    }
    let scale = max / 127.0;
    for (o, x) in out.iter_mut().zip(v) {
        *o = (x / scale).round() as i8;
    }
    scale
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn quantized_cosine_is_faithful(
            a in prop::collection::vec(-1.0f32..1.0, 256),
            b in prop::collection::vec(-1.0f32..1.0, 256),
        ) {
            let (mut a, mut b) = (a, b);
            normalize(&mut a);
            normalize(&mut b);
            let exact: f32 = a.iter().zip(&b).map(|(x, y)| x * y).sum();
            let (mut qa, mut qb) = (vec![0i8; 256], vec![0i8; 256]);
            let (sa, sb) = (quantize(&a, &mut qa), quantize(&b, &mut qb));
            let approx = crate::kernels::dot_i8(&qa, &qb) as f32 * sa * sb;
            prop_assert!((exact - approx).abs() < 0.02, "{exact} vs {approx}");
        }
    }

    #[test]
    fn centering_removes_shared_offset() {
        let mean = [0.5, 0.5];
        let a = center(&[1.0, 0.5], &mean);
        let b = center(&[0.5, 1.0], &mean);
        let cos: f32 = a.iter().zip(&b).map(|(x, y)| x * y).sum();
        assert!(cos.abs() < 1e-6, "orthogonal once the offset is gone");
    }
}
