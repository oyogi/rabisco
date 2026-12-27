//! Bad samples must stop before emitting recall numbers, even in a one-photo gallery.

use std::path::Path;
use std::process::Command;

fn bench(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_rabisco-cli"))
        .env_remove("RABISCO_MODEL_DIR")
        .env("XDG_CACHE_HOME", root.join("cache"))
        .args(["--model"])
        .arg(root)
        .args(["bench", "--root"])
        .arg(root)
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn refuses_empty_splits_and_unreadable_gallery_photos() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // No inference is needed to reject these inputs.
    std::fs::write(
        root.join("model.json"),
        r#"{"id":"test","dim":1,"means":{"sketch":[0],"text":[0]},
        "image":{"file":"unused","size":4,"mean":[0,0,0],"std":[1,1,1],
                 "interpolation":"bicubic","resize":"squash"}}"#,
    )
    .unwrap();
    let photos = root.join("photo/tx_000000000000/cat");
    let sketches = root.join("sketch/tx_000000000000/cat");
    std::fs::create_dir_all(&photos).unwrap();
    std::fs::create_dir_all(&sketches).unwrap();
    let rejects = |args: &[&str], expected: &str| {
        let out = bench(root, args);
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && error.contains(expected), "{error}");
        assert!(!error.contains("panicked"));
        assert_eq!(out.stdout, b"");
    };
    rejects(&["--per-photo", "0"], "--per-photo");
    rejects(&["--sweep"], "--split val");
    rejects(&[], "no gallery photos");
    std::fs::write(photos.join("cat.jpg"), b"").unwrap();
    rejects(&[], "no matching sketches");
    std::fs::write(sketches.join("cat-1.png"), b"").unwrap();
    rejects(&[], "gallery photo was not indexed");
    rejects(&["--split", "val"], "no matching sketches");
}

#[test]
fn manifest_filters_sidecars_before_splitting_without_a_model() {
    let dir = tempfile::tempdir().unwrap();
    let photos = dir.path().join("photo/tx_000000000000/cat");
    let drawings = dir.path().join("sketch/tx_000000000000/cat");
    std::fs::create_dir_all(photos.join("0.jpg")).unwrap();
    std::fs::create_dir_all(&drawings).unwrap();
    for name in [".hidden.jpg", "0.txt", "a.jpg", "b.jpg", "c.jpg"] {
        std::fs::write(photos.join(name), b"").unwrap();
    }
    for name in ["a-1.png", "a-2.png", "b-0.txt", "b-1.png", "c-1.png"] {
        std::fs::write(drawings.join(name), b"").unwrap();
    }
    let out = bench(dir.path(), &["--manifest", "--split", "val"]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let manifest: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(manifest["gallery"], serde_json::json!([photos.join("a.jpg"), photos.join("b.jpg")]));
    assert_eq!(manifest["queries"], serde_json::json!([[drawings.join("b-1.png"), photos.join("b.jpg")]]));
}
