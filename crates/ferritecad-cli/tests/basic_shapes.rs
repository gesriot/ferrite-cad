// SPDX-License-Identifier: MIT
use std::{f64::consts::PI, path::Path, process::Command};

fn cli(args: &[&str], path: &Path, success: bool) -> serde_json::Value {
    let output = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .args(args)
        .arg(path)
        .arg("--json")
        .output()
        .expect("command");
    assert_eq!(
        output.status.code(),
        Some(if success { 0 } else { 2 }),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(json["schema_version"], 1);
    assert_eq!(json["ok"], success, "{json}");
    json["result"].clone()
}

#[test]
fn basic_shapes_have_analytic_volume_and_never_overwrite_an_output() {
    if !ferritecad_fixtures::native_dependencies(&[
        (ferritecad_occt::is_available(), "OCCT"),
        (ferritecad_eval::solver_available(), "PLANEGCS"),
    ]) {
        return;
    }
    let dir = tempfile::tempdir().expect("dir");
    for (name, dims, expected) in [
        ("box", &["40", "30", "20"][..], 24000.),
        ("cylinder", &["10", "20"], 2000. * PI),
        ("sphere", &["2 * 5 mm"], 4000. * PI / 3.),
        ("cone", &["10", "20"], 2000. * PI / 3.),
        ("torus", &["15", "5"], 750. * PI * PI),
    ] {
        let path = dir.path().join(format!("{name}.fcad"));
        let mut args = vec!["create-shape", name];
        args.extend_from_slice(dims);
        args.push("-o");
        let created = cli(&args, &path, true);
        assert!(created["content_version"].is_string());
        let result = cli(&["rebuild", "--cold"], &path, true);
        let geometry = &result["measurements"]["bodies"][0]["properties"];
        assert_eq!(geometry["solids"], 1);
        let volume = geometry["volume"].as_f64().expect("volume");
        assert!(
            (volume - expected).abs() < expected * 1e-7,
            "{name} volume {volume} vs {expected}"
        );
        let bytes = std::fs::read(&path).expect("saved");
        cli(&args, &path, false);
        assert_eq!(std::fs::read(path).expect("unchanged"), bytes);
    }
    for args in [
        vec!["sphere", "0"],
        vec!["torus", "3", "4"],
        vec!["box", "1", "2"],
    ] {
        let path = dir.path().join("refused.fcad");
        let mut request = vec!["create-shape"];
        request.extend(args);
        request.push("-o");
        cli(&request, &path, false);
        assert!(!path.exists());
    }
}
