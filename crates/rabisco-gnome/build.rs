//! Compiles the Blueprint UI files and bundles them with the other resources.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR"));
    let ui = out.join("ui");
    std::fs::create_dir_all(&ui).expect("create ui dir");
    let mut blueprints: Vec<PathBuf> = std::fs::read_dir("ui")
        .expect("ui dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e == "blp"))
        .collect();
    blueprints.sort();
    let status = Command::new("blueprint-compiler")
        .arg("batch-compile")
        .arg(&ui)
        .arg("ui")
        .args(&blueprints)
        .status()
        .expect("blueprint-compiler is required to build the GNOME app");
    assert!(status.success(), "blueprint-compiler failed");
    glib_build_tools::compile_resources(
        &[ui.as_path(), PathBuf::from("resources").as_path()],
        "resources/resources.gresource.xml",
        "rabisco.gresource",
    );
    println!("cargo:rerun-if-changed=ui");
    println!("cargo:rerun-if-changed=resources");
}
