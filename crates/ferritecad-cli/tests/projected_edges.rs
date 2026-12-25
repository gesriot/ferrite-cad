// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;
#[path = "../../ferritecad-fixtures/tests/support/projection_model.rs"]
mod projection_model;
use EditChange::*;
use document_edit::{edit, edit_json, inspect};
use ferritecad_document::*;
use ferritecad_jobs::{DocumentSession, HistoryLimits, LiveDocument, StepCommit};
use ferritecad_kernel::{
    GeometryKernel, OperationContext, SubShapeKind as Kind, TessellationParams,
};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Result, Transform, Vec3};
use projection_model::*;
use serde_json::json;

fn ready() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn dummy() -> SketchGeometry {
    SketchGeometry::Line {
        start: Point2::new(0., 0.).expect("origin"),
        end: Point2::new(1., 1.).expect("unit"),
    }
}
fn source(path: &std::path::Path) -> Result<[Projection; 3]> {
    let mut d = base(path)?;
    d.write_changes(&block(10, 0., 20., 10.)?)?;
    d.write_changes(&[
        AddDatumPlane {
            object: id(2),
            name: None,
            plane: DatumPlane::Fixed {
                placement: Transform::from_rotation(Vec3::X, std::f64::consts::FRAC_PI_2)?,
            },
        },
        sketch(31, 2),
    ])?;
    let mut k = OcctKernel::new()?;
    let b = ferritecad_eval::rebuild_cold(&d, &mut k, &OperationContext::default())?;
    let pick = |k: &mut OcctKernel, z: f64, along_y: bool| -> Result<Projection> {
        for edge in b.topology().features[&id(12)].topology.entities(Kind::Edge) {
            let [a, c] = k.analytic_edge(edge)?.ends;
            let p = k.vertex_point(a)?;
            let q = k.vertex_point(c)?;
            if p.z == z && q.z == z && (p.x == q.x) == along_y {
                return Ok(link(&b, 12, edge));
            }
        }
        Err(ferritecad_types::CadError::input("missing fixture edge"))
    };
    let result = [
        pick(&mut k, 10., false)?,
        pick(&mut k, 0., false)?,
        pick(&mut k, 10., true)?,
    ];
    b.release_all(&mut k);
    d.close()?;
    Ok(result)
}
fn replace(source: Projection) -> EditChange {
    ReplaceProjection {
        sketch: id(31),
        curve: cid(300),
        source,
        geometry: dummy(),
    }
}
fn detach() -> EditChange {
    DetachProjection {
        sketch: id(31),
        curve: cid(300),
    }
}
fn row(path: &std::path::Path) -> serde_json::Value {
    inspect(path)["sketches"]
        .as_array()
        .expect("sketches")
        .iter()
        .flat_map(|s| s["curves"].as_array().expect("curves"))
        .find(|c| c["curve_id"] == json!(cid(300)))
        .cloned()
        .expect("stable curve ID")
}

#[test]
fn replace_preserves_identity_and_detach_uses_last_position() -> Result<()> {
    if !ready() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let file = |n| tmp.path().join(format!("{n}.fcad"));
    let [top, bottom, normal] = source(&file(0))?;
    for (change, needle) in [
        (add(31, 300, normal, dummy(), true), "perpendicular"),
        (add(11, 300, top, dummy(), true), "cycle"),
    ] {
        let refusal = edit(&file(0), &file(9), &[change], 2);
        assert!(
            refusal.to_string().contains(needle) && refusal.to_string().contains("Extrude"),
            "{refusal}"
        );
    }
    let mut request = ferritecad_fixtures::edit_request_json(&[
        add(31, 300, top, dummy(), true),
        add(31, 301, top, dummy(), false),
    ]);
    request["changes"][0]
        .as_object_mut()
        .expect("add")
        .remove("construction");
    edit_json(&file(0), &file(1), &request, 0);
    assert_eq!(row(&file(1))["construction"], true);
    assert_eq!(row(&file(1))["projection"]["result"], json!(id(12)));
    assert_eq!(row(&file(1))["projection"]["entity"]["kind"], "edge");
    edit(&file(1), &file(2), &[depth(12, 13.625)?], 0);
    assert_eq!(row(&file(2))["geometry"]["start_mm"][1], 13.625);
    edit(&file(2), &file(3), &[replace(bottom)], 0);
    assert_eq!(row(&file(3))["geometry"]["start_mm"][1], 0.);
    assert_eq!(row(&file(3))["construction"], true);
    edit(
        &file(2),
        &file(4),
        &[
            detach(),
            RemoveCurve {
                sketch: id(31),
                curve: cid(301),
            },
        ],
        0,
    );
    let free = row(&file(4));
    assert!(free.get("projection").is_none());
    assert_eq!(free["geometry"], row(&file(2))["geometry"]);
    let mut d = Document::open(file(2))?;
    d.write_changes(&[depth(12, 16.125)?])?;
    d.close()?;
    edit(&file(2), &file(5), &[detach()], 0);
    assert_eq!(row(&file(5))["geometry"]["start_mm"][1], 16.125);
    Ok(())
}

#[test]
fn live_edit_and_undo_restore_the_snapshot_and_version() -> Result<()> {
    if !ready() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let input = tmp.path().join("box.fcad");
    let output = tmp.path().join("linked.fcad");
    let [top, ..] = source(&input)?;
    edit(&input, &output, &[add(31, 300, top, dummy(), true)], 0);

    let ctx = OperationContext::default();
    let mut live = LiveDocument::open(
        DocumentSession::open_in(tmp.path(), &output, HistoryLimits::default())?,
        OcctKernel::new()?,
        |_, _| unreachable!("no imports"),
        TessellationParams::default(),
        &ctx,
    )?;
    let version = live.session().current().version();
    assert_eq!(
        live.apply(version, vec![depth(12, 18.25)?], &ctx)?
            .commit_step()?,
        StepCommit::Accepted
    );
    let current = live.session().current();
    assert_eq!(row(current.path())["geometry"]["start_mm"][1], 18.25);
    assert_eq!(
        live.scene().edit_source.as_ref().expect("source").version,
        current.version()
    );
    live.undo(&ctx)?.commit_step()?;
    assert_eq!(live.session().current().version(), version);
    assert_eq!(
        row(live.session().current().path())["geometry"]["start_mm"][1],
        10.
    );
    Ok(())
}

#[test]
fn projection_on_combined_result_keeps_the_original_producer() -> Result<()> {
    if !ready() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let input = tmp.path().join("box.fcad");
    let output = tmp.path().join("joined.fcad");
    let [top, ..] = source(&input)?;
    let mut d = Document::open(&input)?;
    d.write_changes(&block(20, 14., 10., 7.)?)?;
    d.write_changes(&[combine(10, &[20], SolidOperation::Add)])?;
    d.close()?;
    let mut carried = top;
    carried.result = id(13);
    edit(&input, &output, &[add(31, 300, carried, dummy(), true)], 0);
    let c = row(&output);
    assert_eq!(c["projection"]["result"], json!(id(13)));
    assert_eq!(c["projection"]["entity"]["producer"], json!(id(12)));
    Ok(())
}

#[test]
fn missing_edge_is_a_named_failure_until_replaced_or_detached() -> Result<()> {
    if !ready() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let file = |n| tmp.path().join(format!("{n}.fcad"));
    let [top, bottom, ..] = source(&file(0))?;
    let mut d = Document::open(file(0))?;
    d.write_changes(&[AddFeature {
        object: id(13),
        body: id(10),
        name: Some("Round".into()),
        feature: FeatureAddition::Fillet {
            edges: vec![top.entity],
            radius_mm: Expression::constant(1.35)?,
            variable: None,
        },
    }])?;
    d.close()?;
    edit(&file(0), &file(1), &[add(31, 300, top, dummy(), true)], 0);
    let after = Projection {
        result: id(13),
        ..top
    };
    let refusal = edit(&file(1), &file(2), &[replace(after)], 2);
    for word in ["Guide 31", "Round", "missing"] {
        assert!(refusal.to_string().contains(word), "{refusal}");
    }
    let mut d = Document::open(file(1))?;
    d.write_changes(&[replace(after)])?;
    let mut k = OcctKernel::new()?;
    let b = ferritecad_eval::rebuild_cold(&d, &mut k, &OperationContext::default())?;
    assert!(b.sketch_presentation(id(31)).is_none());
    assert!(
        b.report()
            .failed
            .iter()
            .any(|f| format!("{f:?}").contains("Guide 31"))
    );
    b.release_all(&mut k);
    d.close()?;
    edit(&file(1), &file(3), &[replace(bottom)], 0);
    assert_eq!(row(&file(3))["geometry"]["start_mm"][1], 0.);
    edit(&file(1), &file(4), &[detach()], 0);
    assert!(!row(&file(4))["geometry"].is_null());
    Ok(())
}

#[test]
fn rollback_preserves_explicit_history_and_suppression_and_deletion_are_checked() -> Result<()> {
    if !ready() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let file = |n| tmp.path().join(format!("{n}.fcad"));
    let [top, bottom, ..] = source(&file(0))?;
    let mut d = Document::open(file(0))?;
    d.write_changes(&[AddFeature {
        object: id(13),
        body: id(10),
        name: Some("Round".into()),
        feature: FeatureAddition::Fillet {
            edges: vec![top.entity],
            radius_mm: Expression::constant(1.35)?,
            variable: None,
        },
    }])?;
    d.close()?;
    edit(
        &file(0),
        &file(1),
        &[add(
            31,
            300,
            Projection {
                result: id(13),
                ..bottom
            },
            dummy(),
            true,
        )],
        0,
    );
    edit(
        &file(1),
        &file(2),
        &[SetRollback {
            object: id(10),
            feature: Some(id(12)),
        }],
        0,
    );
    for change in [
        SetSuppressed {
            object: id(13),
            suppressed: true,
        },
        RemoveObject { object: id(13) },
    ] {
        let denied = edit(&file(1), &file(3), &[change], 2);
        for word in ["Guide 31", "Round"] {
            assert!(denied.to_string().contains(word), "{denied}");
        }
    }
    edit(
        &file(1),
        &file(4),
        &[detach(), RemoveObject { object: id(13) }],
        0,
    );
    Ok(())
}

#[test]
fn imported_step_refuses_a_projection_by_name() -> Result<()> {
    if !ready() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("import.fcad");
    let step = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/step/canonical/01-single-part.step");
    let run = std::process::Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .arg("import-step")
        .arg(step)
        .arg("-o")
        .arg(&file)
        .output()?;
    assert!(run.status.success());
    let mut d = Document::open(&file)?;
    let result = d.objects()?[0].id;
    d.write_changes(&[
        AddDatumPlane {
            object: id(1),
            name: None,
            plane: DatumPlane::Fixed {
                placement: Transform::IDENTITY,
            },
        },
        sketch(31, 1),
    ])?;
    d.close()?;
    let [top, ..] = source(&dir.path().join("other.fcad"))?;
    let refusal = edit(
        &file,
        &dir.path().join("reject.fcad"),
        &[add(31, 300, Projection { result, ..top }, dummy(), true)],
        2,
    );
    for word in ["Guide 31", "STEP"] {
        assert!(refusal.to_string().contains(word), "{refusal}");
    }
    Ok(())
}

#[path = "datum_planes/geometry.rs"]
mod geometric_planes;
