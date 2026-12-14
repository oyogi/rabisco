//! byte-fallback bpe over the gemma vocabulary, as used by SigLIP 2.
//!
//! the 256k-token vocabulary would cost ~40 mb as hash maps. instead the
//! export step writes two sorted tables (`tokenizer.bin`) that are searched
//! in place through a memory map, so loading is instant and nearly free.

use std::fs::File;
use std::path::Path;

use memmap2::Mmap;

const MAGIC: &[u8; 8] = b"RBTOKENZ";
/// magic, counts (2), specials (3), byte ids (256).
const HEADER: usize = 8 + 4 * (2 + 3 + 256);

pub struct Tokenizer {
    map: Mmap,
    chars: usize,
    merges: usize,
    pad: u32,
    eos: u32,
}

impl Tokenizer {
    pub fn open(path: &Path) -> std::io::Result<Self> {
        let file = File::open(path)?;
        // SAFETY: model files are read-only assets replaced only by reinstalling.
        let map = unsafe { Mmap::map(&file)? };
        let bad = || std::io::Error::new(std::io::ErrorKind::InvalidData, "not a Rabisco tokenizer");
        if map.len() < HEADER || &map[..8] != MAGIC {
            return Err(bad());
        }
        let word = |i: usize| u32::from_le_bytes(map[8 + 4 * i..12 + 4 * i].try_into().expect("4 bytes"));
        let (chars, merges) = (word(0) as usize, word(1) as usize);
        let (pad, eos) = (word(2), word(3));
        if map.len() != HEADER + chars * 8 + merges * 16 {
            return Err(bad());
        }
        Ok(Self { map, chars, merges, pad, eos })
    }

    fn u32_at(&self, offset: usize) -> u32 {
        u32::from_le_bytes(self.map[offset..offset + 4].try_into().expect("4 bytes"))
    }

    fn byte_id(&self, b: u8) -> u32 {
        self.u32_at(8 + 4 * (5 + usize::from(b)))
    }

    fn char_id(&self, c: char) -> Option<u32> {
        let key = u32::from(c);
        let (mut lo, mut hi) = (0, self.chars);
        while lo < hi {
            let mid = usize::midpoint(lo, hi);
            let at = HEADER + mid * 8;
            match self.u32_at(at).cmp(&key) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Some(self.u32_at(at + 4)),
            }
        }
        None
    }

    /// `(rank, merged id)` of an adjacent pair, if the vocabulary merges it.
    fn merge(&self, left: u32, right: u32) -> Option<(u32, u32)> {
        let base = HEADER + self.chars * 8;
        let (mut lo, mut hi) = (0, self.merges);
        while lo < hi {
            let mid = usize::midpoint(lo, hi);
            let at = base + mid * 16;
            match (self.u32_at(at), self.u32_at(at + 4)).cmp(&(left, right)) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Some((self.u32_at(at + 8), self.u32_at(at + 12))),
            }
        }
        None
    }

    /// token ids followed by `<eos>`, truncated and padded to `context`.
    pub fn encode(&self, text: &str, context: usize) -> Vec<i64> {
        let text = canonicalize(text).replace(' ', "\u{2581}");
        let mut symbols: Vec<u32> = Vec::with_capacity(text.len());
        for c in text.chars() {
            if let Some(id) = self.char_id(c) {
                symbols.push(id);
            } else {
                let mut buf = [0; 4];
                symbols.extend(c.encode_utf8(&mut buf).bytes().map(|b| self.byte_id(b)));
            }
        }
        // repeatedly apply the best-ranked merge (leftmost on ties).
        loop {
            let best = symbols
                .windows(2)
                .enumerate()
                .filter_map(|(i, w)| self.merge(w[0], w[1]).map(|(rank, id)| (rank, i, id)))
                .min_by_key(|&(rank, i, _)| (rank, i));
            let Some((_, i, id)) = best else { break };
            symbols[i] = id;
            symbols.remove(i + 1);
        }
        let mut ids: Vec<i64> = symbols.into_iter().map(i64::from).collect();
        ids.truncate(context - 1);
        ids.push(i64::from(self.eos));
        ids.resize(context, i64::from(self.pad));
        ids
    }
}

/// lowercases and collapses whitespace like SigLIP's `canonicalize` step,
/// except that ascii punctuation separates words instead of vanishing:
/// deleted, it glues compounds such as "guarda-chuva" into words the model
/// never learnt (see docs/benchmarks.md, text queries).
#[must_use]
pub fn canonicalize(text: &str) -> String {
    let spaced: String = text.chars().map(|c| if c.is_ascii_punctuation() { ' ' } else { c }).collect();
    spaced.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    /// a toy vocabulary: chars a=10 b=11 ▁=12, merges (a,b)->20 rank 0,
    /// (20,▁)->21 rank 1, (12,a)->22 rank 2.
    fn toy() -> (tempfile::NamedTempFile, Tokenizer) {
        let mut chars = [(u32::from('a'), 10), (u32::from('b'), 11), (0x2581, 12)];
        chars.sort_unstable();
        let mut merges = [(10, 11, 0, 20), (20, 12, 1, 21), (12, 10, 2, 22)];
        merges.sort_unstable();
        let mut words: Vec<u32> = vec![chars.len() as u32, merges.len() as u32, 0, 1, 3];
        words.extend((0..256).map(|b| 100 + b));
        words.extend(chars.iter().flat_map(|&(c, i)| [c, i]));
        words.extend(merges.iter().flat_map(|&(l, r, k, i)| [l, r, k, i]));
        let mut bytes = b"RBTOKENZ".to_vec();
        bytes.extend(words.iter().flat_map(|w| w.to_le_bytes()));
        let mut f = tempfile::NamedTempFile::new().unwrap();
        f.write_all(&bytes).unwrap();
        f.flush().unwrap();
        let t = Tokenizer::open(f.path()).unwrap();
        (f, t)
    }

    #[test]
    fn merges_by_rank_and_falls_back_to_bytes() {
        let (_f, t) = toy();
        // "ab ab" -> a b ▁ a b -> (ab) ▁ (ab) -> (ab▁) (ab)
        assert_eq!(t.encode("ab ab", 6), [21, 20, 1, 0, 0, 0]);
        // 'é' is not in the vocabulary: two utf-8 byte tokens.
        assert_eq!(t.encode("é", 4), [100 + 0xC3, 100 + 0xA9, 1, 0]);
    }

    #[test]
    fn truncates_keeping_eos() {
        let (_f, t) = toy();
        let ids = t.encode(&"b ".repeat(50), 4);
        assert_eq!(ids.len(), 4);
        assert_eq!(ids[3], 1);
    }

    #[test]
    fn canonicalizes_like_big_vision_but_splits_at_punctuation() {
        assert_eq!(canonicalize("Dog, running!  ON the_BEACH"), "dog running on the beach");
        assert_eq!(canonicalize("Pôr-do-sol"), "pôr do sol");
        assert_eq!(canonicalize("guarda-chuva, l'arbre"), "guarda chuva l arbre");
    }

    #[test]
    fn rejects_foreign_files() {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        f.write_all(b"definitely not a tokenizer").unwrap();
        assert!(Tokenizer::open(f.path()).is_err());
    }
}
