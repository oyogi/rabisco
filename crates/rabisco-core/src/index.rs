//! the on-disk index: one flat, versioned, memory-mappable file.
//!
//! every column lives in its own 64-byte aligned section, so a reader maps the
//! file and scans columns in place, with no parsing and no allocation. writers
//! never modify a file: they build a new one and atomically rename it over the
//! old, so concurrent readers keep a consistent snapshot.
//!
//! ```text
//! header | id offsets | ids | metadata | semantic i8 | scales | shape | colour
//! ```

use std::io::{self, Write};

use bytemuck::{Pod, Zeroable};

use crate::{color, shape};

const MAGIC: [u8; 8] = *b"RABISCO\0";
const VERSION: u32 = 3;
const ALIGN: usize = 64;
const SECTIONS: usize = 7;

/// per-picture facts used to detect changes on disk.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Pod, Zeroable)]
pub struct Meta {
    /// modification time, seconds since the unix epoch.
    pub mtime: i64,
    pub size: u64,
    /// pixel dimensions of the original picture.
    pub width: u32,
    pub height: u32,
    /// fractional part of `mtime`, or -1 until a version 1 entry is refreshed.
    pub mtime_nsec: i64,
    /// Unix inode change time, which survives a restored modification time.
    pub ctime: i64,
    /// Fractional part of `ctime`, or -1 for a row carried over from v1 or v2.
    pub ctime_nsec: i64,
    /// Detect a replacement even on a filesystem with coarse timestamps.
    pub inode: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MetaV1 {
    mtime: i64,
    size: u64,
    width: u32,
    height: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct MetaV2 {
    base: MetaV1,
    mtime_nsec: i64,
}

#[derive(Clone, Debug)]
pub struct Signature {
    /// unit length. photos are not centred, queries are.
    pub semantic: Vec<f32>,
    pub shape: shape::ShapeMap,
    pub color: color::ColorGrid,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
struct Section {
    offset: u64,
    len: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Header {
    magic: [u8; 8],
    version: u32,
    dim: u32,
    shape_words: u32,
    color_bytes: u32,
    count: u64,
    model: [u8; 32],
    sections: [Section; SECTIONS],
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum IndexError {
    #[error("not a Rabisco index")]
    BadMagic,
    #[error("index format v{0} is not supported (current v{VERSION})")]
    Version(u32),
    #[error("index was built with different descriptors and must be rebuilt")]
    Layout,
    #[error("index file is truncated or corrupt")]
    Corrupt,
    #[error("index buffer is not 8-byte aligned")]
    Misaligned,
}

/// a read-only view over an index held in any byte buffer (a memory map, a
/// `Vec`, or bytes fetched by a web page).
pub struct Index<B> {
    buf: B,
    version: u32,
    dim: usize,
    count: usize,
    model: String,
    sections: [Section; SECTIONS],
}

impl<B> std::fmt::Debug for Index<B> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Index")
            .field("count", &self.count)
            .field("dim", &self.dim)
            .field("model", &self.model)
            .finish_non_exhaustive()
    }
}

enum Col {
    IdOffsets,
    Ids,
    Meta,
    Semantic,
    Scales,
    Shape,
    Color,
}

impl<B: AsRef<[u8]>> Index<B> {
    /// validates the header and every section bound, then wraps `buf`.
    pub fn open(buf: B) -> Result<Self, IndexError> {
        let bytes = buf.as_ref();
        if bytes.as_ptr().align_offset(8) != 0 {
            return Err(IndexError::Misaligned);
        }
        let header: Header = *bytes
            .get(..size_of::<Header>())
            .and_then(|b| bytemuck::try_from_bytes(b).ok())
            .ok_or(IndexError::BadMagic)?;
        if header.magic != MAGIC {
            return Err(IndexError::BadMagic);
        }
        let meta_size = match header.version {
            1 => size_of::<MetaV1>(),
            2 => size_of::<MetaV2>(),
            VERSION => size_of::<Meta>(),
            other => return Err(IndexError::Version(other)),
        };
        if header.shape_words as usize != shape::WORDS || header.color_bytes as usize != color::BYTES {
            return Err(IndexError::Layout);
        }
        let (dim, count) = (header.dim as usize, usize::try_from(header.count).map_err(|_| IndexError::Corrupt)?);
        if count > u32::MAX as usize {
            return Err(IndexError::Corrupt);
        }
        let times = |a: usize, b: usize| a.checked_mul(b).ok_or(IndexError::Corrupt);
        let expected = [
            times(count.checked_add(1).ok_or(IndexError::Corrupt)?, 8)?,
            usize::MAX, // ids: variable
            times(count, meta_size)?,
            times(count, dim)?,
            times(count, 4)?,
            times(count, shape::WORDS * 8)?,
            times(count, color::BYTES)?,
        ];
        let mut previous_end = size_of::<Header>() as u64;
        for (s, want) in header.sections.iter().zip(expected) {
            let end = s.offset.checked_add(s.len).ok_or(IndexError::Corrupt)?;
            let fits = end <= bytes.len() as u64 && (s.offset as usize).is_multiple_of(ALIGN);
            if !fits || s.offset < previous_end || (want != usize::MAX && s.len as usize != want) {
                return Err(IndexError::Corrupt);
            }
            previous_end = end;
        }
        let end = header.model.iter().position(|&b| b == 0).unwrap_or(32);
        let model = String::from_utf8_lossy(&header.model[..end]).into_owned();
        let index = Self { buf, version: header.version, dim, count, model, sections: header.sections };
        // id offsets must be monotonic and inside the id section.
        let offsets = index.id_offsets();
        let ids_len = index.sections[Col::Ids as usize].len;
        if offsets.first() != Some(&0) || offsets.windows(2).any(|w| w[0] > w[1]) || offsets[count] != ids_len {
            return Err(IndexError::Corrupt);
        }
        // Binary search and folder ranges both require strictly ordered IDs.
        if (1..count).any(|i| index.id(i - 1) >= index.id(i)) {
            return Err(IndexError::Corrupt);
        }
        Ok(index)
    }

    fn col(&self, c: Col) -> &[u8] {
        let s = self.sections[c as usize];
        &self.buf.as_ref()[s.offset as usize..(s.offset + s.len) as usize]
    }

    fn id_offsets(&self) -> &[u64] {
        bytemuck::cast_slice(self.col(Col::IdOffsets))
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.count
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    #[must_use]
    pub fn dim(&self) -> usize {
        self.dim
    }

    #[must_use]
    pub fn model(&self) -> &str {
        &self.model
    }

    /// opaque key of entry `i` (a file path on desktop, a url on the web).
    #[must_use]
    pub fn id(&self, i: usize) -> &[u8] {
        let o = self.id_offsets();
        &self.col(Col::Ids)[o[i] as usize..o[i + 1] as usize]
    }

    /// entry `i` as it was indexed, semantic vector dequantised.
    #[must_use]
    pub fn signature(&self, i: usize) -> Signature {
        let (v, scale) = self.semantic(i);
        let mut shape = shape::ShapeMap([0; shape::WORDS]);
        shape.0.copy_from_slice(self.shape(i));
        let mut color = color::ColorGrid([0; color::BYTES]);
        color.0.copy_from_slice(self.color(i));
        Signature { semantic: v.iter().map(|&x| f32::from(x) * scale).collect(), shape, color }
    }

    #[must_use]
    pub fn meta(&self, i: usize) -> Meta {
        let column = self.col(Col::Meta);
        let MetaV2 { base: MetaV1 { mtime, size, width, height }, mtime_nsec } = match self.version {
            1 => MetaV2 { base: bytemuck::cast_slice::<u8, MetaV1>(column)[i], mtime_nsec: -1 },
            2 => bytemuck::cast_slice::<u8, MetaV2>(column)[i],
            _ => return bytemuck::cast_slice::<u8, Meta>(column)[i],
        };
        Meta { mtime, size, width, height, mtime_nsec, ctime_nsec: -1, ..Meta::default() }
    }

    #[must_use]
    pub fn semantic(&self, i: usize) -> (&[i8], f32) {
        let v: &[i8] = bytemuck::cast_slice(self.col(Col::Semantic));
        let s: &[f32] = bytemuck::cast_slice(self.col(Col::Scales));
        (&v[i * self.dim..(i + 1) * self.dim], s[i])
    }

    #[must_use]
    pub fn shape(&self, i: usize) -> &[u64] {
        &bytemuck::cast_slice::<u8, u64>(self.col(Col::Shape))[i * shape::WORDS..(i + 1) * shape::WORDS]
    }

    #[must_use]
    pub fn color(&self, i: usize) -> &[u8] {
        &self.col(Col::Color)[i * color::BYTES..(i + 1) * color::BYTES]
    }

    /// position of `id`, by binary search (ids are stored sorted).
    #[must_use]
    pub fn find(&self, id: &[u8]) -> Option<usize> {
        let (mut lo, mut hi) = (0, self.count);
        while lo < hi {
            let mid = usize::midpoint(lo, hi);
            match self.id(mid).cmp(id) {
                std::cmp::Ordering::Less => lo = mid + 1,
                std::cmp::Ordering::Greater => hi = mid,
                std::cmp::Ordering::Equal => return Some(mid),
            }
        }
        None
    }
}

#[derive(Debug)]
pub struct IndexBuilder {
    dim: usize,
    model: String,
    rows: Vec<Row>,
}

#[derive(Debug)]
struct Row {
    id: Vec<u8>,
    meta: Meta,
    semantic: Vec<i8>,
    scale: f32,
    shape: [u64; shape::WORDS],
    color: [u8; color::BYTES],
}

impl IndexBuilder {
    /// `model` is truncated to 32 bytes.
    #[must_use]
    pub fn new(model: &str, dim: usize) -> Self {
        Self { dim, model: model.to_owned(), rows: Vec::new() }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    #[must_use]
    pub fn model(&self) -> &str {
        &self.model
    }

    #[must_use]
    pub fn dim(&self) -> usize {
        self.dim
    }

    pub fn push(&mut self, id: &[u8], meta: Meta, sig: &Signature) {
        assert_eq!(sig.semantic.len(), self.dim, "embedding size mismatch");
        let mut semantic = vec![0; self.dim];
        let scale = crate::semantic::quantize(&sig.semantic, &mut semantic);
        self.rows.push(Row { id: id.to_vec(), meta, semantic, scale, shape: sig.shape.0, color: sig.color.0 });
    }

    /// copies entry `i` of an existing index without re-describing it.
    pub fn push_existing<B: AsRef<[u8]>>(&mut self, index: &Index<B>, i: usize) {
        assert_eq!(index.dim(), self.dim, "embedding size mismatch");
        let (semantic, scale) = index.semantic(i);
        self.rows.push(Row {
            id: index.id(i).to_vec(),
            meta: index.meta(i),
            semantic: semantic.to_vec(),
            scale,
            shape: index.shape(i).try_into().expect("shape width"),
            color: index.color(i).try_into().expect("colour width"),
        });
    }

    /// sorts by id, drops duplicates (last one wins) and serialises.
    pub fn write(mut self, out: &mut impl Write) -> io::Result<()> {
        self.rows.reverse();
        self.rows.sort_by(|a, b| a.id.cmp(&b.id)); // stable: newest first
        self.rows.dedup_by(|a, b| a.id == b.id);
        let n = self.rows.len();

        let mut offsets = Vec::with_capacity(n + 1);
        let mut ids = Vec::new();
        offsets.push(0u64);
        for r in &self.rows {
            ids.extend_from_slice(&r.id);
            offsets.push(ids.len() as u64);
        }
        let metas: Vec<Meta> = self.rows.iter().map(|r| r.meta).collect();
        let semantic: Vec<i8> = self.rows.iter().flat_map(|r| r.semantic.iter().copied()).collect();
        let scales: Vec<f32> = self.rows.iter().map(|r| r.scale).collect();
        let shapes: Vec<u64> = self.rows.iter().flat_map(|r| r.shape).collect();
        let colors: Vec<u8> = self.rows.iter().flat_map(|r| r.color).collect();
        let columns: [&[u8]; SECTIONS] = [
            bytemuck::cast_slice(&offsets),
            &ids,
            bytemuck::cast_slice(&metas),
            bytemuck::cast_slice(&semantic),
            bytemuck::cast_slice(&scales),
            bytemuck::cast_slice(&shapes),
            &colors,
        ];

        let mut header = Header {
            magic: MAGIC,
            version: VERSION,
            dim: self.dim as u32,
            shape_words: shape::WORDS as u32,
            color_bytes: color::BYTES as u32,
            count: n as u64,
            model: [0; 32],
            sections: [Section::default(); SECTIONS],
        };
        let name = self.model.as_bytes();
        header.model[..name.len().min(32)].copy_from_slice(&name[..name.len().min(32)]);
        let mut offset = size_of::<Header>().next_multiple_of(ALIGN);
        for (s, col) in header.sections.iter_mut().zip(columns) {
            *s = Section { offset: offset as u64, len: col.len() as u64 };
            offset = (offset + col.len()).next_multiple_of(ALIGN);
        }

        let mut written = 0usize;
        let mut put = |out: &mut dyn Write, bytes: &[u8]| -> io::Result<()> {
            let pad = written.next_multiple_of(ALIGN) - written;
            out.write_all(&[0; ALIGN][..pad])?;
            out.write_all(bytes)?;
            written += pad + bytes.len();
            Ok(())
        };
        put(out, bytemuck::bytes_of(&header))?;
        for col in columns {
            put(out, col)?;
        }
        out.flush()
    }
}

/// an owned, 8-byte aligned copy of index bytes (for buffers that cannot be
/// memory-mapped, such as a download in a browser).
#[derive(Debug, Clone)]
pub struct AlignedBytes {
    words: Vec<u64>,
    len: usize,
}

impl AlignedBytes {
    #[must_use]
    pub fn copy_from(bytes: &[u8]) -> Self {
        let mut words = vec![0u64; bytes.len().div_ceil(8)];
        bytemuck::cast_slice_mut::<u64, u8>(&mut words)[..bytes.len()].copy_from_slice(bytes);
        Self { words, len: bytes.len() }
    }
}

impl AsRef<[u8]> for AlignedBytes {
    fn as_ref(&self) -> &[u8] {
        &bytemuck::cast_slice(&self.words)[..self.len]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{color::ColorGrid, image::RgbImage, shape::ShapeMap};

    fn signature(seed: u8) -> Signature {
        let img = RgbImage::filled(16, 16, [seed, 255 - seed, seed / 2]);
        let mut semantic = vec![f32::from(seed); 8];
        semantic[0] = -1.0;
        crate::semantic::normalize(&mut semantic);
        Signature { semantic, shape: ShapeMap::of_photo(&img), color: ColorGrid::of(&img) }
    }

    fn build(ids: &[&str]) -> AlignedBytes {
        let mut b = IndexBuilder::new("test-model", 8);
        for (i, id) in ids.iter().enumerate() {
            let meta = Meta {
                mtime: i as i64,
                size: 10,
                width: 4,
                height: 3,
                mtime_nsec: 123_456_789,
                ctime: 503,
                ctime_nsec: 987_654_321,
                inode: 99,
            };
            b.push(id.as_bytes(), meta, &signature(i as u8 * 40));
        }
        let mut out = Vec::new();
        b.write(&mut out).unwrap();
        AlignedBytes::copy_from(&out)
    }

    #[test]
    fn round_trip() {
        let index = Index::open(build(&["b.jpg", "a.png", "c.webp"])).unwrap();
        assert_eq!(index.len(), 3);
        assert_eq!(index.model(), "test-model");
        assert_eq!(index.id(0), b"a.png", "ids are sorted");
        assert_eq!(index.find(b"c.webp"), Some(2));
        assert_eq!(index.find(b"zzz"), None);
        assert_eq!(index.meta(index.find(b"b.jpg").unwrap()).mtime, 0);
        assert_eq!(index.meta(0).mtime_nsec, 123_456_789);
        let (v, scale) = index.semantic(1);
        assert_eq!(v.len(), 8);
        assert!(scale > 0.0);
        assert_eq!(index.color(2), &signature(80).color.0[..]);
    }

    #[test]
    fn duplicate_ids_keep_the_newest() {
        let index = Index::open(build(&["a", "a"])).unwrap();
        assert_eq!(index.len(), 1);
        assert_eq!(index.meta(0).mtime, 1);
    }

    #[test]
    fn empty_index_is_valid() {
        let index = Index::open(build(&[])).unwrap();
        assert!(index.is_empty());
    }

    #[test]
    fn rejects_garbage_and_truncation() {
        assert_eq!(Index::open(AlignedBytes::copy_from(b"nope")).unwrap_err(), IndexError::BadMagic);
        let full = build(&["a", "b"]);
        let cut = AlignedBytes::copy_from(&full.as_ref()[..full.as_ref().len() - 100]);
        assert_eq!(Index::open(cut).unwrap_err(), IndexError::Corrupt);
    }

    #[test]
    fn sections_cannot_overlap_the_header_or_each_other() {
        for col in [Col::IdOffsets, Col::Semantic] {
            let mut data = build(&["a", "b"]);
            let raw = bytemuck::cast_slice_mut::<u64, u8>(&mut data.words);
            let header = bytemuck::from_bytes_mut::<Header>(&mut raw[..size_of::<Header>()]);
            header.sections[col as usize].offset -= ALIGN as u64;
            assert_eq!(Index::open(data).unwrap_err(), IndexError::Corrupt);
        }
    }

    #[test]
    fn rejects_out_of_order_and_duplicate_ids_even_with_valid_offsets() {
        for invalid in [b"bac", b"aac"] {
            let mut data = build(&["a", "b", "c"]);
            let raw = bytemuck::cast_slice_mut::<u64, u8>(&mut data.words);
            let header = bytemuck::from_bytes::<Header>(&raw[..size_of::<Header>()]);
            let start = header.sections[Col::Ids as usize].offset as usize;
            raw[start..start + 3].copy_from_slice(invalid);
            assert_eq!(Index::open(data).unwrap_err(), IndexError::Corrupt);
        }
    }

    #[test]
    fn reads_legacy_metadata_only_with_its_original_layout() {
        for (version, len, mtime_nsec) in [(1, size_of::<MetaV1>(), -1), (2, size_of::<MetaV2>(), 123_456_789)] {
            let mut bytes = build(&["a"]);
            let raw = bytemuck::cast_slice_mut::<u64, u8>(&mut bytes.words);
            let header = bytemuck::from_bytes_mut::<Header>(&mut raw[..size_of::<Header>()]);
            header.version = version;
            assert_eq!(Index::open(bytes.clone()).unwrap_err(), IndexError::Corrupt);

            // All three layouts share the same prefix and one row fits in 64 bytes.
            let raw = bytemuck::cast_slice_mut::<u64, u8>(&mut bytes.words);
            let header = bytemuck::from_bytes_mut::<Header>(&mut raw[..size_of::<Header>()]);
            header.sections[Col::Meta as usize].len = len as u64;
            let old = Index::open(bytes).unwrap();
            assert_eq!(
                old.meta(0),
                Meta { mtime: 0, size: 10, width: 4, height: 3, mtime_nsec, ctime_nsec: -1, ..Meta::default() }
            );
            let mut builder = IndexBuilder::new("test-model", 8);
            builder.push_existing(&old, 0);
            let mut out = Vec::new();
            builder.write(&mut out).unwrap();
            let copied = Index::open(AlignedBytes::copy_from(&out)).unwrap();
            assert_eq!(copied.meta(0), old.meta(0));
        }
    }

    #[test]
    fn rejects_other_versions() {
        let mut bytes = build(&["a"]).as_ref().to_vec();
        bytes[8] = 99;
        assert_eq!(Index::open(AlignedBytes::copy_from(&bytes)).unwrap_err(), IndexError::Version(99));
    }

    #[test]
    fn copies_existing_rows_verbatim() {
        let old = Index::open(build(&["x", "y"])).unwrap();
        let mut b = IndexBuilder::new("test-model", 8);
        b.push_existing(&old, 1);
        let mut out = Vec::new();
        b.write(&mut out).unwrap();
        let new = Index::open(AlignedBytes::copy_from(&out)).unwrap();
        assert_eq!(new.id(0), b"y");
        assert_eq!(new.meta(0), old.meta(1));
        assert_eq!((new.meta(0).ctime, new.meta(0).ctime_nsec, new.meta(0).inode), (503, 987_654_321, 99));
        assert_eq!(new.semantic(0), old.semantic(1));
        assert_eq!(new.shape(0), old.shape(1));
    }
}
