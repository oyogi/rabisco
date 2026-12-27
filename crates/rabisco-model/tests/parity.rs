//! rust inference must match the `PyTorch` reference written by `ml/` at export.
//!
//! the expected outputs in `tests/data` were written by the export script.
//! these tests need the model bundle (~400 mb), so they are ignored by
//! default. run them with `RABISCO_MODEL_DIR=… cargo test -- --ignored`.

use std::path::PathBuf;

use rabisco_core::RgbImage;
use rabisco_model::Model;
use serde::Deserialize;

#[derive(Deserialize)]
struct Reference {
    gradient: Vec<f32>,
    doodle: Vec<f32>,
    texts: Vec<Phrase>,
}

#[derive(Deserialize)]
struct Phrase {
    text: String,
    tokens: Vec<i64>,
    embedding: Vec<f32>,
}

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}

fn bundle() -> (Model, Reference) {
    let dir =
        std::env::var_os("RABISCO_MODEL_DIR").map(PathBuf::from).expect("set RABISCO_MODEL_DIR to the model bundle");
    let model = Model::open(&dir, 2).expect("model opens");
    let reference = serde_json::from_slice(&std::fs::read(data("reference.json")).unwrap()).unwrap();
    (model, reference)
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let norm = |v: &[f32]| v.iter().map(|x| x * x).sum::<f32>().sqrt();
    dot / (norm(a) * norm(b))
}

fn gradient(size: u32) -> RgbImage {
    let data = (0..size).flat_map(|y| (0..size).flat_map(move |x| [x as u8, y as u8, 128])).collect();
    RgbImage::from_raw(size, size, data).unwrap()
}

#[test]
#[ignore = "needs the model bundle"]
fn image_embeddings_match_reference() {
    let (model, reference) = bundle();
    let size = model.spec().image.size;
    let doodle = image::open(data("reference-doodle.png")).unwrap().to_rgb8();
    let doodle = RgbImage::from_raw(doodle.width(), doodle.height(), doodle.into_raw()).unwrap();
    let out = model.embed_photos(&[&gradient(size), &doodle]).unwrap();
    // 8-bit weights: expect >= 0.995 agreement with float PyTorch.
    assert!(cosine(&out[0], &reference.gradient) > 0.995, "gradient {}", cosine(&out[0], &reference.gradient));
    assert!(cosine(&out[1], &reference.doodle) > 0.995, "doodle {}", cosine(&out[1], &reference.doodle));
}

#[test]
#[ignore = "needs the model bundle"]
fn mismatched_image_dimensions_never_split_or_drop_batch_rows() {
    let dir = PathBuf::from(std::env::var_os("RABISCO_MODEL_DIR").unwrap()).canonicalize().unwrap();
    let mut spec: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("model.json")).unwrap()).unwrap();
    let graph = dir.join(spec["image"]["file"].as_str().unwrap());
    spec["image"]["file"] = serde_json::json!(graph);
    let dim = spec["dim"].as_u64().unwrap() as usize * 2;
    spec["dim"] = serde_json::json!(dim);
    for key in ["sketch", "text"] {
        spec["means"][key] = serde_json::json!(vec![0; dim]);
    }
    let altered = tempfile::tempdir().unwrap();
    std::fs::write(altered.path().join("model.json"), serde_json::to_vec(&spec).unwrap()).unwrap();
    let model = Model::open(altered.path(), 2).unwrap();
    let photo = gradient(model.spec().image.size);
    for batch in [&[&photo][..], &[&photo, &photo]] {
        assert!(matches!(model.embed_photos(batch), Err(rabisco_model::ModelError::Invalid(_))));
    }
    assert!(matches!(model.embed_example(&photo), Err(rabisco_model::ModelError::Invalid(_))));
}

#[test]
#[ignore = "needs the model bundle"]
fn repeated_queries_match_uncached_encodings() {
    let (model, _) = bundle();
    let photo = gradient(model.spec().image.size);
    let other = RgbImage::filled(256, 256, [0, 30, 130]);
    let expected = model.embed_photos(&[&photo]).unwrap().remove(0);
    let sketch = rabisco_core::semantic::center(&expected, &model.spec().means.sketch);
    let apple = model.embed_text("red apple").unwrap();
    for _ in 0..2 {
        assert_eq!(model.embed_example(&photo).unwrap(), expected);
        assert_eq!(model.embed_sketch(&photo).unwrap(), sketch);
        assert_eq!(model.embed_text("Red apple!").unwrap(), apple);
        assert_ne!(model.embed_example(&other).unwrap(), expected);
        assert_ne!(model.embed_text("ocean").unwrap(), apple);
    }
    model.unload();
    assert_eq!(model.embed_example(&photo).unwrap(), expected);
    assert_eq!(model.embed_text("red apple").unwrap(), apple);
}

#[test]
#[ignore = "needs the model bundle"]
fn tokenizer_matches_reference() {
    let (model, reference) = bundle();
    for t in &reference.texts {
        assert_eq!(model.tokenize(&t.text).unwrap(), t.tokens, "{:?}", t.text);
    }
}

#[test]
#[ignore = "needs the model bundle"]
fn text_embeddings_match_reference() {
    let (model, reference) = bundle();
    for t in &reference.texts {
        let expected = rabisco_core::semantic::center(&t.embedding, &model.spec().means.text);
        let got = model.embed_text(&t.text).unwrap();
        assert!(cosine(&got, &expected) > 0.99, "{:?}: {}", t.text, cosine(&got, &expected));
    }
}

#[test]
#[ignore = "needs the model bundle"]
fn descriptions_find_their_pictures_across_languages() {
    let (model, _) = bundle();
    let en = model.embed_text("a red apple").unwrap();
    let pt = model.embed_text("uma maçã vermelha").unwrap();
    let other = model.embed_text("a snowy mountain").unwrap();
    assert!(cosine(&en, &pt) > cosine(&en, &other), "Portuguese lands near English");
}
