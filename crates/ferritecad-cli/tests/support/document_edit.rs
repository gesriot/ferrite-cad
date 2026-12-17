// SPDX-License-Identifier: MIT
use ferritecad_document::EditChange;
use ferritecad_fixtures::edit_request_json;
use serde_json::Value;
use std::{path::Path, process::Command};

pub(super) fn inspect(path: &Path) -> Value {
    let result = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .args(["inspect", "--json"])
        .arg(path)
        .output()
        .expect("inspect");
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    serde_json::from_slice::<Value>(&result.stdout).expect("json")["result"].clone()
}
pub(super) fn edit(source: &Path, destination: &Path, changes: &[EditChange], code: i32) -> Value {
    edit_json(source, destination, &edit_request_json(changes), code)
}

pub(super) fn edit_json(source: &Path, destination: &Path, request: &Value, code: i32) -> Value {
    let input = destination.with_extension("json");
    std::fs::write(&input, serde_json::to_vec(request).expect("request")).expect("write request");
    let before = std::fs::read(source).expect("bytes");
    let version = inspect(source)["content_version"]
        .as_str()
        .expect("version")
        .to_owned();
    let result = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .arg("edit")
        .arg(source)
        .arg("--expect-version")
        .arg(version)
        .arg("--request")
        .arg(input)
        .arg("--output")
        .arg(destination)
        .arg("--json")
        .output()
        .expect("edit");
    assert_eq!(
        result.status.code(),
        Some(code),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(std::fs::read(source).expect("source unchanged"), before);
    assert_eq!(destination.exists(), code == 0);
    serde_json::from_slice(&result.stdout).expect("response")
}
