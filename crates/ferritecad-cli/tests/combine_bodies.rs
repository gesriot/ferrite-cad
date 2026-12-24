// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/combine_model.rs"]
mod combine_model;
#[path = "support/document_edit.rs"]
mod document_edit;
use SolidOperation::*;
use combine_model::*;
use document_edit::{edit, inspect};
use ferritecad_document::*;
use ferritecad_types::Result;
use std::process::Command;

#[test]
fn consume_and_keep_tools() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = |name: &str| tmp.path().join(format!("{name}.fcad"));
    let mut doc = base(&path("base"))?;
    doc.write_changes(&block(10, 0., 10., 10.)?)?;
    doc.write_changes(&block(20, 5., 10., 10.)?)?;
    doc.close()?;
    edit(
        &path("base"),
        &path("joined"),
        &[combine(10, &[20], Add)],
        0,
    );
    let info = inspect(&path("joined"));
    let run = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .args(["rebuild", "--cold", "--json"])
        .arg(path("joined"))
        .output()?;
    assert!(run.status.success());
    let json: serde_json::Value = serde_json::from_slice(&run.stdout).expect("rebuild");
    if let Some(measurements) = json["result"].get("measurements") {
        let bodies = measurements["bodies"]
            .as_array()
            .expect("body measurements");
        assert_eq!(bodies.len(), 1);
        assert_eq!(bodies[0]["body_id"], serde_json::json!(id(10)));
    }
    assert_eq!(json["result"]["combines"], info["combines"]);
    let run = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .arg("export-fbx")
        .arg(path("joined"))
        .arg("-o")
        .arg(tmp.path().join("part.fbx"))
        .arg("--json")
        .output()?;
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stdout)
    );
    let output: serde_json::Value = serde_json::from_slice(&run.stdout).expect("FBX report");
    assert_eq!(output["result"]["models"], 1);
    assert_eq!(output["result"]["geometries"], 1);

    assert_eq!(info["bodies"].as_array().expect("bodies").len(), 1);
    assert_eq!(info["combines"][0]["keep_tools"], false);
    let run = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .arg("export-stl")
        .arg(path("joined"))
        .arg("-o")
        .arg(tmp.path().join("part.stl"))
        .output()?;
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    edit(
        &path("joined"),
        &path("kept"),
        &[EditChange::SetKeepTools {
            object: id(13),
            keep_tools: true,
        }],
        0,
    );
    assert_eq!(
        inspect(&path("kept"))["bodies"]
            .as_array()
            .expect("bodies")
            .len(),
        2
    );
    Ok(())
}

#[test]
fn invalid_lists_and_tool_cycles_are_atomic() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut d = base(&tmp.path().join("cycle.fcad"))?;
    for n in [10, 20, 30] {
        d.write_changes(&block(n, 0., 10., 10.)?)?;
    }
    d.write_changes(&[combine(10, &[20], Add), combine(20, &[30], Add)])?;
    let before = d.content_version()?;
    for (tools, reason) in [
        (vec![30], "itself"),
        (vec![20, 20], "twice"),
        (vec![], "at least one"),
        (vec![20], "cycle"),
        (vec![10], "cycle"),
    ] {
        let err = d
            .write_changes(&[combine(30, &tools, Add)])
            .expect_err("invalid tools")
            .to_string();
        assert!(err.contains(reason) && err.contains("Part 30"), "{err}");
        if tools == [10] {
            assert!(err.contains("Part 10") && err.contains("Part 20"), "{err}");
        }
        assert_eq!(d.content_version()?, before);
    }
    let remove = |object| EditChange::RemoveObject { object };
    let err = d
        .write_changes(&[remove(id(20))])
        .expect_err("still consumed")
        .to_string();
    assert!(err.contains("Join 10"), "{err}");
    let removal = d.dependent_closure(id(20))?;
    assert!(removal.contains(&id(13)));
    assert!(!removal.contains(&id(10)));
    d.write_changes(&removal.into_iter().map(remove).collect::<Vec<_>>())?;
    assert!(d.object(id(13))?.is_none());
    assert!(d.object(id(30))?.is_some());
    d.write_changes(&[remove(id(32))])?;
    let err = d
        .write_changes(&[combine(30, &[10], Add)])
        .expect_err("empty target")
        .to_string();
    assert!(err.contains("empty") && err.contains("Part 30"), "{err}");
    let err = d
        .write_changes(&[combine(10, &[30], Add)])
        .expect_err("empty tool")
        .to_string();
    assert!(err.contains("empty") && err.contains("Part 30"), "{err}");
    Ok(())
}

#[test]
fn live_visibility_undo_and_suppression() -> Result<()> {
    use ferritecad_jobs::{DocumentSession, HistoryLimits, LiveDocument, StepCommit};
    use ferritecad_kernel::{OperationContext, TessellationParams};
    use ferritecad_occt::OcctKernel;
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("live.fcad");
    let mut doc = base(&path)?;
    doc.write_changes(&block(10, 0., 10., 10.)?)?;
    doc.write_changes(&block(20, 5., 10., 10.)?)?;
    doc.write_changes(&[combine(10, &[20], Add)])?;
    doc.close()?;
    let ctx = OperationContext::default();
    let mut live = LiveDocument::open(
        DocumentSession::open_in(tmp.path(), &path, HistoryLimits::default())?,
        OcctKernel::new()?,
        |_, _| unreachable!("no imports"),
        TessellationParams::default(),
        &ctx,
    )?;
    assert_eq!(live.scene().snapshot.draws().len(), 1);
    let face_names = |path: &std::path::Path| -> Result<_> {
        let mut kernel = OcctKernel::new()?;
        let doc = Document::open_read_only(path)?;
        let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &ctx)?;
        let names = built.topology().features[&id(13)]
            .bindings
            .keys()
            .filter(|n| n.kind == ferritecad_kernel::SubShapeKind::Face)
            .copied()
            .collect::<Vec<_>>();
        built.release_all(&mut kernel);
        Ok(names)
    };
    let original = face_names(live.session().current().path())?;
    assert_eq!(original.len(), 6);
    let version = live.session().current().version();
    for change in [
        EditChange::SetKeepTools {
            object: id(13),
            keep_tools: true,
        },
        EditChange::SetSuppressed {
            object: id(13),
            suppressed: true,
        },
        EditChange::SetRollback {
            object: id(10),
            feature: Some(id(12)),
        },
    ] {
        assert_eq!(
            live.apply(version, vec![change], &ctx)?.commit_step()?,
            StepCommit::Accepted
        );
        assert_eq!(live.scene().snapshot.draws().len(), 2);
        live.undo(&ctx)?.commit_step()?;
        assert_eq!(live.session().current().version(), version);
        assert_eq!(face_names(live.session().current().path())?, original);
        assert_eq!(live.scene().snapshot.draws().len(), 1);
    }
    Ok(())
}

#[test]
fn imported_step_has_an_explicit_refusal() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("import.fcad");
    let step = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/step/canonical/01-single-part.step");
    let run = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .arg("import-step")
        .arg(step)
        .arg("-o")
        .arg(&path)
        .output()?;
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let mut doc = Document::open(&path)?;
    let step = doc.objects()?[0].id;
    doc.write_changes(&[EditChange::AddDatumPlane {
        object: id(1),
        name: None,
        plane: DatumPlane::Fixed {
            placement: ferritecad_types::Transform::IDENTITY,
        },
    }])?;
    doc.write_changes(&block(10, 0., 10., 10.)?)?;
    let mut request = combine(10, &[20], Add);
    if let EditChange::AddFeature {
        feature: FeatureAddition::Combine { tools, .. },
        ..
    } = &mut request
    {
        tools[0] = step;
    }
    let err = doc
        .write_changes(&[request])
        .expect_err("imported tool")
        .to_string();
    assert!(err.contains("STEP") && err.contains("Part 10"), "{err}");
    Ok(())
}

#[test]
fn tool_edits_and_empty_results() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = |name: &str| tmp.path().join(format!("{name}.fcad"));
    let mut d = base(&path("base"))?;
    for (n, x) in [(10, 0.), (20, 5.), (30, 50.)] {
        d.write_changes(&block(n, x, 10., 10.)?)?;
    }
    d.write_changes(&[combine(10, &[20], Cut)])?;
    d.close()?;
    for (op, tag) in [(Cut, "miss"), (Intersect, "empty")] {
        let err = edit(
            &path("base"),
            &path(tag),
            &[
                EditChange::SetCombineTools {
                    object: id(13),
                    tools: vec![id(30)],
                },
                EditChange::SetOperation {
                    object: id(13),
                    operation: op,
                },
            ],
            2,
        );
        let msg = err["error"].to_string();
        assert!(msg.contains("Part 10") && msg.contains("Part 30"), "{msg}");
    }
    edit(
        &path("base"),
        &path("list"),
        &[
            EditChange::SetCombineTools {
                object: id(13),
                tools: vec![id(20), id(30)],
            },
            EditChange::SetOperation {
                object: id(13),
                operation: Add,
            },
        ],
        0,
    );
    let info = inspect(&path("list"));
    assert_eq!(
        info["combines"][0]["tools"],
        serde_json::json!([id(20), id(30)])
    );
    assert_eq!(info["combines"][0]["operation"], "add");
    Ok(())
}
