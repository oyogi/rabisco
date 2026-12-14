//! rabisco's engine: find pictures by sketching what you remember.
//!
//! the core is platform-neutral: no file system, no threads beyond optional
//! rayon, no model runtime. embeddings arrive from outside (see
//! `rabisco-model`), so the same code runs in a desktop app, on a phone or in a
//! browser.
//!
//! | cue      | captures                       | stored per picture |
//! |----------|--------------------------------|--------------------|
//! | semantic | *what* is shown (clip-like)    | `dim` bytes (`i8`) |
//! | shape    | *where* the outlines are       | 768 bytes          |
//! | colour   | *where* each colour is         | 432 bytes          |

pub mod color;
pub mod image;
pub mod index;
pub mod kernels;
pub mod search;
pub mod semantic;
pub mod shape;
pub mod sketch;

pub use color::{ColorGrid, ColorQuery};
pub use image::{RgbImage, RgbaImage};
pub use index::{AlignedBytes, Index, IndexBuilder, IndexError, Meta, Signature};
pub use search::{Hit, Probe, Query};
pub use shape::{ShapeMap, ShapeQuery};
pub use sketch::{Sketch, Stroke};
