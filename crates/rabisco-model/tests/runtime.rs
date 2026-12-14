//! onnx runtime is found where distributions install it (`libonnxruntime.so.1`),
//! whichever encoder runs first. this file is its own process, so no other test
//! binds the runtime earlier. run with `RABISCO_MODEL_DIR=… cargo test -- --ignored`.

use std::path::PathBuf;

use rabisco_core::RgbImage;
use rabisco_model::Model;

#[test]
#[ignore = "needs the model bundle"]
fn photos_can_come_first() {
    let dir =
        std::env::var_os("RABISCO_MODEL_DIR").map(PathBuf::from).expect("set RABISCO_MODEL_DIR to the model bundle");
    let model = Model::open(&dir, 1).expect("model opens");
    let photo = RgbImage::filled(64, 48, [90, 140, 200]);
    let embeddings = model.embed_photos(&[&photo]).expect("runtime binds");
    assert_eq!(embeddings[0].len(), model.spec().dim);
}
