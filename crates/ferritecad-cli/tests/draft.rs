// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;
#[path = "../../ferritecad-fixtures/tests/support/draft_model.rs"]
mod draft_model;
use document_edit::{edit, inspect};
use draft_model::*;
use ferritecad_document::*;
use ferritecad_kernel::{OperationContext, TessellationParams};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Dimension, Result, Unit};
use std::{f64::consts::PI, path::Path, process::Command};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn volume(path: &Path, expected: f64) -> Result<()> {
    let doc = Document::open_read_only(path)?;
    let mut k = OcctKernel::new()?;
    let b = ferritecad_eval::rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    let v = k.shape_stats(b.shape(id(2)).expect("body"))?.1;
    assert!((v - expected).abs() < 1e-7, "{v} vs {expected}");
    b.release_all(&mut k);
    doc.close()
}

fn base(path: &Path) -> Result<Blank> {
    stock(path, Unit::Millimeter, false)
}

fn plate(path: &Path) -> Result<()> {
    let Blank { mut doc, walls, .. } = base(path)?;
    doc.write_changes(&[draft(walls, id(5), false, five())])?;
    doc.close()
}

fn set_faces(faces: Vec<EntityReference>) -> EditChange {
    EditChange::SetFaces {
        object: id(7),
        faces,
    }
}

fn reverse(reversed: bool) -> EditChange {
    EditChange::SetDraftDirection {
        object: id(7),
        reversed,
    }
}

fn neutral(n: usize) -> EditChange {
    EditChange::SetDraftPlane {
        object: id(7),
        plane: id(n),
    }
}

#[test]
fn draft_in_mm_and_inch_documents() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for unit in [Unit::Millimeter, Unit::Inch] {
        let dir = tempfile::tempdir()?;
        let from = dir.path().join("plate.fcad");
        let to = dir.path().join("out.fcad");
        let Blank { doc, walls, .. } = stock(&from, unit, false)?;
        doc.close()?;
        edit(
            &from,
            &to,
            &[draft(
                walls.clone(),
                id(6),
                true,
                Expression::new("5 deg", five().value())?,
            )],
            0,
        );
        let facts = inspect(&to);
        let row = &facts["drafts"][0];
        assert_eq!(row["display_value"], 5.);
        assert_eq!(row["display_unit"], "deg");
        assert_eq!(row["expression"]["source"], "5 deg");
        assert_eq!(row["expression"]["value"], five().value());
        assert_eq!(row["plane"], id(6).to_string());
        assert_eq!(row["reversed"], true);
        assert_eq!(row["face_count"], 4);
        assert_eq!(
            row["faces"][1]["digest"],
            walls[1].meaning.digest.to_string()
        );
        let result = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .args(["rebuild", "--json", "--cold"])
            .arg(&to)
            .output()?;
        assert!(result.status.success());
        let cold = serde_json::from_slice::<serde_json::Value>(&result.stdout).expect("json");
        for key in ["drafts", "feature_results", "rebuild"] {
            assert_eq!(cold["result"][key], facts[key]);
        }
        let doc = Document::open_read_only(&to)?;
        let mut k = OcctKernel::new()?;
        let b = ferritecad_eval::rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        let result = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .arg("print-topology")
            .arg(&to)
            .output()?;
        assert!(result.status.success());
        let text = String::from_utf8_lossy(&result.stdout);
        let mut count = 0;
        for n in b.topology().features[&id(7)].bindings.keys() {
            if n.kind == ferritecad_kernel::SubShapeKind::Face
                && b.topology().producer(&n.digest) == Some(id(7))
            {
                assert!(text.contains(&n.digest.to_string()), "{text}");
                count += 1;
            }
        }
        assert_eq!(count, 4);
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn angular_parameter_rebuilds_the_draft() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let from = dir.path().join("plate.fcad");
    let to = dir.path().join("five.fcad");
    let Blank { doc, walls, .. } = base(&from)?;
    doc.close()?;
    edit(
        &from,
        &to,
        &[
            EditChange::AddParameter {
                object: id(10),
                name: "a".into(),
                dimension: Dimension::Angle,
                expression: "5 deg".into(),
            },
            draft(walls, id(1), false, Expression::new("a", five().value())?),
        ],
        0,
    );
    volume(&to, volume_at(5.))?;
    let out = dir.path().join("three.fcad");
    edit(
        &to,
        &out,
        &[EditChange::SetParameter {
            object: id(10),
            expression: "3 deg".into(),
        }],
        0,
    );
    assert_eq!(inspect(&out)["drafts"][0]["expression"]["source"], "a");
    volume(&out, volume_at(3.))
}

#[test]
fn one_undo_and_redo_per_draft_change() -> Result<()> {
    use ferritecad_jobs::{DocumentSession, HistoryLimits, LiveDocument, StepCommit};
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let Blank { doc, walls, .. } = base(&path)?;
    doc.close()?;
    let ctx = OperationContext::default();
    let mut live = LiveDocument::open(
        DocumentSession::open_in(dir.path(), &path, HistoryLimits::default())?,
        OcctKernel::new()?,
        |_, _| unreachable!("no imports"),
        TessellationParams::default(),
        &ctx,
    )?;
    let pair = vec![walls[1], walls[3]];
    let volume_of_pair = |angle: f64| 400. * (60. - 10. * angle.to_radians().tan());
    for (change, expected) in [
        (draft(walls, id(1), false, five()), volume_at(5.)),
        (set_faces(pair), volume_of_pair(5.)),
        (neutral(6), volume_of_pair(-5.)),
        (reverse(true), volume_of_pair(5.)),
        (
            EditChange::constant(id(7), ExpressionSlot::DraftAngle, 3f64.to_radians())?,
            volume_of_pair(3.),
        ),
        (EditChange::RemoveObject { object: id(7) }, 24000.),
    ] {
        let old = live.session().current().version();
        let before = std::fs::read(live.session().current().path())?;
        assert_eq!(
            live.apply(old, vec![change], &ctx)?.commit_step()?,
            StepCommit::Accepted
        );
        let new = live.session().current().version();
        assert_ne!(old, new);
        let after = std::fs::read(live.session().current().path())?;
        volume(live.session().current().path(), expected)?;
        live.undo(&ctx)?.commit_step()?;
        assert_eq!(live.session().current().version(), old);
        assert_eq!(std::fs::read(live.session().current().path())?, before);
        live.redo(&ctx)?.commit_step()?;
        assert_eq!(live.session().current().version(), new);
        assert_eq!(std::fs::read(live.session().current().path())?, after);
    }
    Ok(())
}

fn pattern(source: PatternSource) -> EditChange {
    EditChange::AddFeature {
        object: id(8),
        body: id(2),
        name: None,
        feature: FeatureAddition::Pattern {
            source,
            transform: PatternTransform::Linear {
                second: None,
                direction: PatternDirection::Vector {
                    x: 1.,
                    y: 0.,
                    z: 0.,
                },
                reversed: false,
                count: number(2.),
                spacing_mm: number(70.),
            },
        },
    }
}

fn rejected(path: &Path, changes: &[EditChange], kind: &str, message: &str) {
    let err = &edit(path, &path.with_file_name("refused.fcad"), changes, 2)["error"];
    assert_eq!(err["kind"], kind, "{err}");
    assert_eq!(err["message"], message);
}

fn failed(path: &Path, changes: &[EditChange], kind: &str, reason: &str) {
    let f = id(7);
    let body = id(2);
    let err = &edit(path, &path.with_file_name("refused.fcad"), changes, 2)["error"];
    assert_eq!(err["kind"], kind, "{err}");
    assert_eq!(
        err["details"],
        format!("{f}: {reason}\n{body}: depends on {f}")
    );
    assert_eq!(err["rebuild"]["failed"][0]["message"], reason);
    let summary = err["message"].as_str().expect("readable refusal");
    assert!(!summary.contains(&f.to_string()), "{summary}");
    assert!(!summary.contains(&body.to_string()), "{summary}");
}

#[test]
fn feature_pattern_refuses_draft_but_body_pattern_keeps_it() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    plate(&path)?;
    rejected(
        &path,
        &[pattern(PatternSource::Features {
            features: vec![id(7)],
        })],
        "input",
        &format!(
            "invalid input: pattern source {} must be an Extrude, Revolve, Hole, Rib or Boss",
            id(7)
        ),
    );
    let out = dir.path().join("copies.fcad");
    edit(&path, &out, &[pattern(PatternSource::Body)], 0);
    volume(&out, 2. * volume_at(5.))
}

#[test]
fn neutral_plane_is_required_until_draft_removal() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    plate(&path)?;
    rejected(
        &path,
        &[EditChange::RemoveObject { object: id(5) }],
        "input",
        &format!(
            "invalid input: datum plane 'Unnamed' ({}) is referenced by Draft 'Unnamed' ({})",
            id(5),
            id(7)
        ),
    );
    let out = dir.path().join("removed.fcad");
    edit(
        &path,
        &out,
        &[
            EditChange::RemoveObject { object: id(5) },
            EditChange::RemoveObject { object: id(7) },
        ],
        0,
    );
    volume(&out, 24000.)
}

#[test]
fn suppress_rollback_and_insert_before_draft() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    plate(&path)?;
    let hidden = dir.path().join("hidden.fcad");
    edit(
        &path,
        &hidden,
        &[EditChange::SetSuppressed {
            object: id(7),
            suppressed: true,
        }],
        0,
    );
    volume(&hidden, 24000.)?;
    let rolled = dir.path().join("rolled.fcad");
    edit(
        &path,
        &rolled,
        &[EditChange::SetRollback {
            object: id(2),
            feature: Some(id(3)),
        }],
        0,
    );
    volume(&rolled, 24000.)?;
    let [sketch, hole] = drill(20., 4.)?;
    let tip = dir.path().join("tip.fcad");
    edit(
        &rolled,
        &tip,
        &[
            sketch,
            hole,
            EditChange::SetRollback {
                object: id(2),
                feature: None,
            },
        ],
        0,
    );
    assert_eq!(
        inspect(&tip)["drafts"][0]["previous_feature_id"],
        id(12).to_string()
    );
    volume(&tip, volume_at(5.) - 40. * PI)
}

#[test]
fn top_face_refusal_and_repair_of_saved_failure() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let Blank { doc, walls, top } = base(&path)?;
    doc.close()?;
    let bad = draft(vec![top], id(1), false, five());
    let message = format!(
        "Draft {}: geometry kernel failure: drafting face {}: could not recompute a face",
        id(7),
        top.meaning.digest
    );
    failed(&path, std::slice::from_ref(&bad), "kernel", &message);
    let mut doc = Document::open(&path)?;
    doc.write_changes(&[bad])?;
    doc.close()?;
    let row = &inspect(&path)["rebuild"]["failed"][0];
    assert_eq!(row["message"], message);
    let out = dir.path().join("ok.fcad");
    edit(&path, &out, &[set_faces(walls)], 0);
    volume(&out, volume_at(5.))
}

#[test]
fn wrong_datum_kind_is_input() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    plate(&path)?;
    rejected(
        &path,
        &[neutral(4)],
        "input",
        &format!(
            "invalid input: Draft {} requires a datum plane, got {}",
            id(7),
            id(4)
        ),
    );
    Ok(())
}

#[test]
fn draft_face_list_refusals() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let Blank { mut doc, walls, .. } = base(&path)?;
    let first = walls[0];
    let repeated = EntityReference::new(first.meaning);
    doc.write_changes(&[draft(walls, id(1), false, five())])?;
    doc.close()?;
    for n in [0, 1001] {
        rejected(
            &path,
            &[set_faces(vec![first; n])],
            "input",
            &format!(
                "cannot edit object {}: invalid input: a draft needs 1 to 1000 faces, found {n}",
                id(7)
            ),
        );
    }
    rejected(
        &path,
        &[set_faces(vec![first, repeated])],
        "input",
        &format!(
            "cannot edit object {}: invalid input: reference {} repeats a face meaning",
            id(7),
            repeated.id
        ),
    );
    Ok(())
}

#[test]
fn angles_must_be_between_zero_and_ninety() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let Blank { doc, walls, .. } = base(&path)?;
    doc.close()?;
    for deg in [-1f64, 0., 90., 100.] {
        rejected(
            &path,
            &[draft(walls.clone(), id(1), false, number(deg.to_radians()))],
            "input",
            &format!(
                "Draft {}: invalid input: draft angle must be greater than 0 \
                 and less than 90 degrees",
                id(7)
            ),
        );
    }
    Ok(())
}

#[test]
fn builder_failure_is_atomic() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let Blank { doc, walls, .. } = base(&path)?;
    doc.close()?;
    failed(
        &path,
        &[draft(walls, id(1), false, number(80f64.to_radians()))],
        "kernel",
        &format!(
            "Draft {}: geometry kernel failure: drafting faces: could not recompute an edge",
            id(7)
        ),
    );
    Ok(())
}

#[test]
fn missing_face_refuses_without_retargeting() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    plate(&path)?;
    let face = EntityReference::new(ReferenceMeaning {
        producer: id(3),
        kind: EntityKind::Face,
        selection: Selection::One,
        digest: ferritecad_types::ContentHash::of_bytes(b"missing"),
    });
    failed(
        &path,
        &[set_faces(vec![face])],
        "topology",
        &format!(
            "unresolved topology reference: feature {}, reference {}: unknown \
             name: the producer minted no name with this digest",
            id(7),
            face.id
        ),
    );
    Ok(())
}

#[test]
fn failed_datum_reports_a_topology_failure_on_draft() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let Blank { mut doc, walls, .. } = base(&path)?;
    let face = EntityReference::new(ReferenceMeaning {
        producer: id(3),
        kind: EntityKind::Face,
        selection: Selection::One,
        digest: ferritecad_types::ContentHash::of_bytes(b"missing"),
    });
    doc.write_changes(&[EditChange::AddDatumPlane {
        object: id(20),
        name: None,
        plane: DatumPlane::Face {
            result: id(3),
            face,
            offset_mm: number(0.),
        },
    }])?;
    doc.close()?;
    let result = edit(
        &path,
        &dir.path().join("refused.fcad"),
        &[draft(walls, id(20), false, five())],
        2,
    );
    assert_eq!(result["error"]["kind"], "topology");
    let row = result["error"]["rebuild"]["failed"]
        .as_array()
        .expect("failures")
        .iter()
        .find(|r| r["id"] == id(7).to_string())
        .expect("draft");
    assert_eq!(
        row["message"],
        format!(
            "unresolved topology reference: Draft {} neutral plane {} is not built",
            id(7),
            id(20)
        )
    );
    Ok(())
}

fn drill(x: f64, diameter: f64) -> Result<[EditChange; 2]> {
    Ok([
        EditChange::AddSketch {
            object: id(11),
            name: None,
            sketch: Sketch {
                plane: id(1),
                curves: vec![SketchCurve {
                    projection: None,
                    id: ferritecad_types::StableEntityId::new(),
                    construction: false,
                    geometry: SketchGeometry::Point {
                        at: Point2::new(x, 20.)?,
                    },
                }],
                constraints: vec![],
            },
        },
        EditChange::AddFeature {
            object: id(12),
            body: id(2),
            name: None,
            feature: FeatureAddition::Hole {
                sketch: id(11),
                reversed: true,
                diameter: number(diameter),
                extent: HoleExtent::ThroughAll,
                head: HoleHead::Simple,
            },
        },
    ])
}

#[test]
fn crossing_a_hole_produces_an_invalid_solid_and_no_file() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("hole.fcad");
    let Blank { mut doc, walls, .. } = base(&path)?;
    doc.write_changes(&drill(5., 6.)?)?;
    doc.close()?;
    failed(
        &path,
        &[draft(walls, id(1), false, number(20f64.to_radians()))],
        "kernel",
        &format!(
            "Draft {}: geometry kernel failure: drafting faces: the kernel \
             returned an invalid solid",
            id(7)
        ),
    );
    Ok(())
}

#[test]
fn nonfinite_angle_is_rejected_before_geometry() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("plate.fcad");
    let Blank { doc, walls, .. } = base(&path)?;
    doc.close()?;
    rejected(
        &path,
        &[draft(
            walls,
            id(1),
            false,
            Expression::new("1e999 deg", 0.)?,
        )],
        "input",
        &format!(
            "invalid input: invalid input: object {} draft_angle: invalid \
             input: model values must be finite, found inf",
            id(7)
        ),
    );
    Ok(())
}

#[test]
fn drafting_one_pattern_member_retains_the_other() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("plate.fcad");
    let Blank { doc, walls, .. } = base(&path)?;
    doc.close()?;
    let out = tmp.path().join("pair.fcad");
    edit(
        &path,
        &out,
        &[
            pattern(PatternSource::Body),
            draft(walls, id(1), false, five()),
        ],
        0,
    );
    volume(&out, 24000. + volume_at(5.))?;
    let report = inspect(&out);
    let final_row = report["feature_results"]
        .as_array()
        .expect("results")
        .iter()
        .find(|r| r["feature_id"] == id(7).to_string())
        .expect("draft");
    assert_eq!(final_row["solid_count"], 2);
    Ok(())
}
