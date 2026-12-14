//! Hot loops, compiled for several CPU levels and picked at run time.

use multiversion::multiversion;

/// Dot product of two `i8` vectors.
#[multiversion(targets("x86_64+avx2+fma", "x86_64+sse4.2", "aarch64+neon"))]
#[must_use]
pub fn dot_i8(a: &[i8], b: &[i8]) -> i32 {
    assert_eq!(a.len(), b.len());
    // Fixed-width lanes let LLVM emit widening multiply-adds (vpmaddwd).
    let mut lanes = [0i32; 32];
    let (ca, ra) = a.as_chunks::<32>();
    let (cb, rb) = b.as_chunks::<32>();
    for (x, y) in ca.iter().zip(cb) {
        for ((lane, &x), &y) in lanes.iter_mut().zip(x).zip(y) {
            *lane += i32::from(x) * i32::from(y);
        }
    }
    let tail: i32 = ra.iter().zip(rb).map(|(&x, &y)| i32::from(x) * i32::from(y)).sum();
    lanes.iter().sum::<i32>() + tail
}

/// Number of bits set in `a & b`.
#[multiversion(targets("x86_64+avx2+popcnt", "x86_64+popcnt", "aarch64+neon"))]
#[must_use]
pub fn and_popcount(a: &[u64], b: &[u64]) -> u32 {
    a.iter().zip(b).map(|(x, y)| (x & y).count_ones()).sum()
}

/// Number of bits set in `a`.
#[multiversion(targets("x86_64+avx2+popcnt", "x86_64+popcnt", "aarch64+neon"))]
#[must_use]
pub fn popcount(a: &[u64]) -> u32 {
    a.iter().map(|x| x.count_ones()).sum()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn dot_matches_naive(v in prop::collection::vec((any::<i8>(), any::<i8>()), 0..300)) {
            let (a, b): (Vec<i8>, Vec<i8>) = v.into_iter().unzip();
            let naive: i32 = a.iter().zip(&b).map(|(&x, &y)| i32::from(x) * i32::from(y)).sum();
            prop_assert_eq!(dot_i8(&a, &b), naive);
        }

        #[test]
        fn popcounts_match_naive(v in prop::collection::vec((any::<u64>(), any::<u64>()), 0..64)) {
            let (a, b): (Vec<u64>, Vec<u64>) = v.into_iter().unzip();
            let naive: u32 = a.iter().zip(&b).map(|(x, y)| (x & y).count_ones()).sum();
            prop_assert_eq!(and_popcount(&a, &b), naive);
            prop_assert_eq!(popcount(&a), a.iter().map(|x| x.count_ones()).sum::<u32>());
        }
    }
}
