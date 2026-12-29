//! the command line as part of a pipeline.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

fn without_model(root: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_rabisco-cli"));
    command
        .env_remove("RABISCO_MODEL_DIR")
        .env("XDG_DATA_HOME", root)
        .env("XDG_DATA_DIRS", root)
        .env("XDG_CACHE_HOME", root);
    command
}

#[test]
fn info_diagnoses_a_missing_model_and_still_reports_the_index() {
    let temp = tempfile::tempdir().unwrap();
    let info = without_model(temp.path()).arg("info").output().unwrap();
    assert!(info.status.success());
    let out = String::from_utf8(info.stdout).unwrap();
    assert!(out.contains("pictures: 0"));
    assert!(out.contains("model:    not installed"));
    let info = without_model(temp.path()).args(["info", "--model"]).arg(temp.path()).output().unwrap();
    assert!(info.status.success());
    assert!(String::from_utf8(info.stdout).unwrap().contains("missing model.json"));
}

#[test]
fn mcp_can_list_tools_and_remain_available_without_a_model() {
    let temp = tempfile::tempdir().unwrap();
    let mut server =
        without_model(temp.path()).arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    let messages = br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"search_pictures","arguments":{"text":"sea"}}}
{"jsonrpc":"2.0","id":4,"method":"ping"}
"#;
    server.stdin.take().unwrap().write_all(messages).unwrap();
    let done = server.wait_with_output().unwrap();
    assert!(done.status.success());
    let replies: Vec<serde_json::Value> =
        serde_json::Deserializer::from_slice(&done.stdout).into_iter().collect::<Result<_, _>>().unwrap();
    assert_eq!(replies.len(), 4);
    assert_eq!(replies[1]["result"]["tools"][0]["name"], "search_pictures");
    assert_eq!(replies[2]["result"]["isError"], true);
    assert_eq!(replies[3]["id"], 4);
    assert!(replies[3]["result"].is_object());
}

/// what `rabisco info | true` runs: the reader is gone before the first line.
#[test]
fn a_reader_that_leaves_early_is_no_error() {
    let dir = tempfile::tempdir().unwrap();
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let done = Command::new(env!("CARGO_BIN_EXE_rabisco-cli"))
        .args(["info", "--model", ".", "--cache"])
        .arg(dir.path())
        .stdout(writer)
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(done.status.success(), "{:?}", done.status);
    assert_eq!(String::from_utf8_lossy(&done.stderr), "");
}
