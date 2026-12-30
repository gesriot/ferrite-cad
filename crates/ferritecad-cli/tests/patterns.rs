// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;
#[path = "../../ferritecad-fixtures/tests/support/pattern_model.rs"]
mod pattern_model;

use document_edit::{edit, inspect};
use ferritecad_document::*;
use ferritecad_fixtures::{
    datum_planes::circle,
    result_sets::{extrusion, rectangle},
};
use ferritecad_kernel::{GeometryKernel, OperationContext, SubShapeKind, TessellationParams};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Dimension, Point3, Result, Unit, Vec3};
use pattern_model::*;
use std::{f64::consts::PI, path::Path, process::Command};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn volume(path: &Path, expected: f64) -> Result<()> {
    let doc = Document::open(path)?;
    let mut k = OcctKernel::new()?;
    let b = ferritecad_eval::rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let v = k.shape_stats(b.shape(id(2)).expect("Body"))?.1;
    assert!((v - expected).abs() < 1e-7, "{v} vs {expected}");
    b.release_all(&mut k);
    doc.close()
}
fn second_hole() -> Result<[EditChange; 2]> {
    Ok([
        sketch(11, circle(id(1), [10., 8.], 2.)?)?,
        add(12, extrusion(id(11), SolidOperation::Cut, 11.)?),
    ])
}
fn change_source(n: usize) -> EditChange {
    EditChange::SetPatternSource {
        object: id(8),
        source: PatternSource::Features {
            features: vec![id(n)],
        },
    }
}
fn placement(direction: PatternDirection, reversed: bool) -> EditChange {
    EditChange::SetPatternGeometry {
        object: id(8),
        geometry: PatternGeometry::Linear {
            direction,
            reversed,
        },
    }
}
fn flip() -> EditChange {
    placement(
        PatternDirection::Vector {
            x: -1.,
            y: 0.,
            z: 0.,
        },
        true,
    )
}
fn refuse(from: &Path, changes: &[EditChange], kind: &str, reason: &str) {
    let result = edit(from, &from.with_file_name("refused.fcad"), changes, 2);
    let error = &result["error"];
    println!("{}: {}", error["kind"], error["message"]);
    assert_eq!(error["kind"], kind, "{error}");
    assert!(
        error
            .get("details")
            .unwrap_or(&error["message"])
            .as_str()
            .expect("diagnostic")
            .contains(reason),
        "{error}"
    );
}
#[test]
fn pattern_display_uses_document_units_in_both_reports() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for (unit, value) in [(Unit::Millimeter, 10.), (Unit::Inch, 0.3937007874015748)] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("plate.fcad");
        let mut doc = Document::create_with(&path, unit, Unit::Degree)?;
        base(&mut doc, rectangle(id(1), [0., 0.], [60., 40.])?, 10.)?;
        drill(&mut doc, [10., 20.], 3.)?;
        doc.close()?;
        let out = dir.path().join("holes.fcad");
        edit(&path, &out, &[row(5., 10.)?], 0);
        let facts = inspect(&out);
        let p = &facts["patterns"][0];
        assert_eq!(p["display_value"], value);
        assert_eq!(p["display_unit"], unit.symbol());
        assert_eq!(p["source"]["features"][0], id(6).to_string());
        assert_eq!(p["transform"]["direction"]["x"], 2.);
        assert_eq!(p["previous_feature_id"], id(6).to_string());
        for cmd in ["inspect", "rebuild", "print-topology"] {
            let mut c = Command::new(env!("CARGO_BIN_EXE_ferritecad"));
            c.arg(cmd).arg(&out);
            if cmd == "rebuild" {
                c.arg("--cold");
            }
            let result = c.output()?;
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stderr)
            );
            let text = String::from_utf8_lossy(&result.stdout);
            if cmd == "print-topology" {
                assert!(text.contains("instance 4"), "{text}");
            } else {
                let words = format!("5 instances, spacing {value} {}", unit.symbol());
                assert!(text.contains(&words), "{text}");
            }
        }
    }
    Ok(())
}
#[test]
fn each_pattern_edit_and_deletion_undo_and_redo_exactly_one_revision() -> Result<()> {
    use ferritecad_jobs::{DocumentSession, HistoryLimits, LiveDocument, StepCommit};
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let mut doc = plate(&path, 60.)?;
    doc.write_changes(&second_hole()?)?;
    doc.close()?;
    let ctx = OperationContext::default();
    let mut live = LiveDocument::open(
        DocumentSession::open_in(dir.path(), &path, HistoryLimits::default())?,
        OcctKernel::new()?,
        |_, _| unreachable!("no imports"),
        TessellationParams::default(),
        &ctx,
    )?;
    for (change, removed) in [
        (row(5., 10.)?, 490.),
        (change_source(12), 290.),
        (flip(), 290.),
        (
            EditChange::constant(id(8), ExpressionSlot::PatternSpacing, 9.)?,
            290.,
        ),
        (EditChange::RemoveObject { object: id(8) }, 130.),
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
        volume(live.session().current().path(), 24000. - removed * PI)?;
        live.undo(&ctx)?.commit_step()?;
        assert_eq!(live.session().current().version(), old);
        assert_eq!(std::fs::read(live.session().current().path())?, before);
        live.redo(&ctx)?.commit_step()?;
        assert_eq!(live.session().current().version(), new);
        assert_eq!(std::fs::read(live.session().current().path())?, after);
    }
    Ok(())
}
#[test]
fn spacing_edit_keeps_count_and_placement_edits_keep_both_expressions() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("two.fcad");
    let mut doc = plate(&path, 60.)?;
    doc.write_changes(&second_hole()?)?;
    doc.write_changes(&[row(5., 10.)?])?;
    doc.close()?;
    let out = dir.path().join("changed.fcad");
    edit(
        &path,
        &out,
        &[
            EditChange::constant(id(8), ExpressionSlot::PatternSpacing, 9.)?,
            change_source(12),
            flip(),
        ],
        0,
    );
    let facts = inspect(&out);
    let p = &facts["patterns"][0];
    assert_eq!(p["instances"], 5.);
    assert_eq!(p["display_value"], 9.);
    assert_eq!(p["transform"]["reversed"], true);
    assert_eq!(p["transform"]["direction"]["x"], -1.);
    assert_eq!(p["source"]["features"][0], id(12).to_string());
    volume(&out, 24000. - 290. * PI)
}
#[test]
fn count_and_spacing_follow_scalar_and_length_parameters() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    plate(&path, 60.)?.close()?;
    let out = dir.path().join("linked.fcad");
    edit(
        &path,
        &out,
        &[
            EditChange::AddParameter {
                object: id(20),
                name: "n".into(),
                dimension: Dimension::Scalar,
                expression: "5".into(),
            },
            EditChange::AddParameter {
                object: id(21),
                name: "pitch".into(),
                dimension: Dimension::Length,
                expression: "10 mm".into(),
            },
            pattern(
                PatternTransform::Linear {
                    second: None,
                    direction: PatternDirection::Vector {
                        x: 1.,
                        y: 0.,
                        z: 0.,
                    },
                    reversed: false,
                    count: Expression::new("n", 5.)?,
                    spacing_mm: Expression::new("pitch", 10.)?,
                },
                PatternSource::Features {
                    features: vec![id(6)],
                },
            ),
        ],
        0,
    );
    volume(&out, 24000. - 450. * PI)?;
    let change = |s: &str| EditChange::SetParameter {
        object: id(20),
        expression: s.into(),
    };
    let fewer = dir.path().join("three.fcad");
    edit(
        &out,
        &fewer,
        &[
            change("3"),
            EditChange::SetParameter {
                object: id(21),
                expression: "15 mm".into(),
            },
        ],
        0,
    );
    volume(&fewer, 24000. - 270. * PI)?;
    let p = &inspect(&fewer)["patterns"][0];
    assert_eq!(p["instances"], 3.);
    assert_eq!(p["display_value"], 15.);
    assert_eq!(p["transform"]["count"]["source"], "n");
    assert_eq!(p["transform"]["spacing_mm"]["source"], "pitch");
    refuse(
        &fewer,
        &[change("2.5")],
        "input",
        "pattern count must be an integer from 2 to 1000",
    );
    Ok(())
}
#[test]
fn suppression_rollback_and_insertion_preserve_the_saved_sources() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let mut doc = plate(&path, 60.)?;
    doc.write_changes(&[row(5., 10.)?])?;
    doc.close()?;
    let paused = dir.path().join("paused.fcad");
    edit(
        &path,
        &paused,
        &[EditChange::SetSuppressed {
            object: id(8),
            suppressed: true,
        }],
        0,
    );
    volume(&paused, 24000. - 90. * PI)?;
    let rolled = dir.path().join("rolled.fcad");
    edit(
        &path,
        &rolled,
        &[EditChange::SetRollback {
            object: id(2),
            feature: Some(id(6)),
        }],
        0,
    );
    volume(&rolled, 24000. - 90. * PI)?;
    let inserted = dir.path().join("inserted.fcad");
    edit(&rolled, &inserted, &second_hole()?, 0);
    let out = dir.path().join("tip.fcad");
    edit(
        &inserted,
        &out,
        &[EditChange::SetRollback {
            object: id(2),
            feature: None,
        }],
        0,
    );
    let p = &inspect(&out)["patterns"][0];
    assert_eq!(p["previous_feature_id"], id(12).to_string());
    assert_eq!(p["source"]["features"][0], id(6).to_string());
    volume(&out, 24000. - 490. * PI)
}
#[test]
fn source_removal_is_atomic_and_suppression_reports_topology() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pattern.fcad");
    let mut doc = plate(&path, 60.)?;
    doc.write_changes(&[row(5., 10.)?])?;
    doc.close()?;
    refuse(
        &path,
        &[EditChange::RemoveObject { object: id(6) }],
        "input",
        &id(6).to_string(),
    );
    refuse(
        &path,
        &[EditChange::SetSuppressed {
            object: id(6),
            suppressed: true,
        }],
        "topology",
        &format!("Pattern {} source {} is not built", id(8), id(6)),
    );
    Ok(())
}
#[test]
fn failed_pattern_opens_for_repair() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let mut doc = plate(&path, 60.)?;
    doc.close()?;
    let missing = "instances 6 and 7 of 8 leave no face in the result";
    refuse(&path, &[row(8., 10.)?], "kernel", missing);
    doc = Document::open(&path)?;
    doc.write_changes(&[row(8., 10.)?])?;
    doc.close()?;
    let failed = &inspect(&path)["rebuild"]["failed"][0];
    assert_eq!(failed["kind"], "kernel");
    assert_eq!(failed["id"], id(8).to_string());
    let out = dir.path().join("repaired.fcad");
    edit(
        &path,
        &out,
        &[EditChange::constant(
            id(8),
            ExpressionSlot::PatternCount,
            5.,
        )?],
        0,
    );
    volume(&out, 24000. - 450. * PI)
}

fn rotation(axis: PatternAxis, angle: f64) -> Result<EditChange> {
    Ok(pattern(
        PatternTransform::Circular {
            axis,
            reversed: false,
            count: Expression::constant(3.)?,
            angle: Expression::constant(angle)?,
        },
        PatternSource::Body,
    ))
}
fn axial() -> Result<PatternAxis> {
    Ok(PatternAxis::Axis {
        origin: Point3::new(-10., 0., 0.)?,
        direction: Vec3::new(0., 0., 2.)?,
    })
}
#[test]
fn count_pitch_span_and_vector_have_strict_limits() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    plate(&path, 60.)?.close()?;
    for n in [1., 2.5, 1001.] {
        refuse(
            &path,
            &[row(n, 10.)?],
            "input",
            "pattern count must be an integer from 2 to 1000",
        );
    }
    for pitch in [-1., 0.] {
        refuse(
            &path,
            &[row(5., pitch)?],
            "input",
            "pattern spacing must be positive and finite",
        );
    }
    for span in [0., 361_f64.to_radians()] {
        refuse(
            &path,
            &[rotation(axial()?, span)?],
            "input",
            "pattern angle must be greater than 0 and at most 360 degrees",
        );
    }
    refuse(
        &path,
        &[
            row(5., 10.)?,
            placement(
                PatternDirection::Vector {
                    x: 0.,
                    y: 0.,
                    z: 0.,
                },
                false,
            ),
        ],
        "input",
        "zero-length vector",
    );
    Ok(())
}
#[test]
fn source_kinds_order_duplicates_body_and_datum_are_checked_before_publication() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let mut doc = plate(&path, 60.)?;
    doc.write_changes(&[
        EditChange::AddBody {
            object: id(40),
            name: None,
            feature_object: id(41),
            feature_name: None,
            feature: extrusion(id(4), SolidOperation::NewBody, 10.)?,
        },
        EditChange::AddFeature {
            object: id(42),
            body: id(40),
            name: None,
            feature: extrusion(id(5), SolidOperation::Cut, 11.)?,
        },
    ])?;
    doc.close()?;
    for (features, reason) in [
        (
            vec![],
            "a pattern needs at least one source feature".to_string(),
        ),
        (
            vec![id(6), id(6)],
            format!("duplicate pattern source {}", id(6)),
        ),
        (
            vec![id(5)],
            format!(
                "pattern source {} must be an Extrude, Revolve, Hole, Rib or Boss",
                id(5)
            ),
        ),
        (
            vec![id(3)],
            format!("pattern source {} cannot use NewBody", id(3)),
        ),
        (
            vec![id(42)],
            format!(
                "pattern source {} must precede the pattern in the same Body",
                id(42)
            ),
        ),
    ] {
        refuse(
            &path,
            &[
                row(5., 10.)?,
                EditChange::SetPatternSource {
                    object: id(8),
                    source: PatternSource::Features { features },
                },
            ],
            "input",
            &reason,
        );
    }
    let [sweep, cut] = second_hole()?;
    refuse(
        &path,
        &[row(5., 10.)?, sweep, cut, change_source(12)],
        "input",
        "must precede the pattern in the same Body",
    );
    let plane = PatternPlane::Datum { object: id(5) };
    refuse(
        &path,
        &[pattern(
            PatternTransform::Mirror { plane },
            PatternSource::Body,
        )],
        "input",
        &format!("mirror plane {} must be a datum plane", id(5)),
    );
    refuse(
        &path,
        &[
            row(5., 10.)?,
            EditChange::SetPatternGeometry {
                object: id(8),
                geometry: PatternGeometry::Mirror { plane },
            },
        ],
        "input",
        "changing pattern kind requires replacing the feature",
    );
    Ok(())
}

fn selected_edge(
    doc: &Document,
    feature: usize,
    find: impl Fn(bool, bool, usize) -> bool,
) -> Result<EntityReference> {
    let mut k = OcctKernel::new()?;
    let b = ferritecad_eval::rebuild_cold(doc, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    let names = &b.topology().features[&id(feature)];
    let edge = names
        .topology
        .entities(SubShapeKind::Edge)
        .find(|e| {
            find(
                k.pattern_axis(*e, false).is_ok(),
                k.pattern_axis(*e, true).is_ok(),
                names.bindings[&names.entities[e]].len(),
            )
        })
        .expect("witness edge");
    let digest = names.entities[&edge].digest;
    let producer = b.topology().producer(&digest).expect("producer");
    b.release_all(&mut k);
    Ok(EntityReference::new(ReferenceMeaning {
        producer,
        digest,
        kind: EntityKind::Edge,
        selection: Selection::One,
    }))
}

#[test]
fn a_direction_needs_one_known_straight_edge() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let doc = plate(&path, 60.)?;
    let rim = selected_edge(&doc, 6, |linear, circular, _| !linear && circular)?;
    doc.close()?;
    let with = |reference| placement(PatternDirection::Edge { reference }, false);
    let mut face = rim;
    face.meaning.kind = EntityKind::Face;
    let mut missing = rim;
    missing.meaning.digest = ferritecad_types::ContentHash::of_bytes(b"missing");
    for (reference, kind, why) in [
        (face, "input", "must name an edge"),
        (rim, "input", "a pattern direction needs a straight edge"),
        (
            missing,
            "topology",
            "unknown name: the producer minted no name with this digest",
        ),
    ] {
        refuse(&path, &[row(5., 10.)?, with(reference)], kind, why);
    }
    Ok(())
}
#[test]
fn ambiguous_pattern_edge_is_not_chosen_by_order() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("overlap.fcad");
    let mut doc = plate(&path, 60.)?;
    doc.write_changes(&[row(5., 4.)?])?;
    let edge = selected_edge(&doc, 8, |_, _, n| n == 2)?;
    doc.close()?;
    let later = add(
        15,
        FeatureAddition::Pattern {
            source: PatternSource::Body,
            transform: PatternTransform::Linear {
                second: None,
                direction: PatternDirection::Edge { reference: edge },
                reversed: false,
                count: Expression::constant(2.)?,
                spacing_mm: Expression::constant(80.)?,
            },
        },
    );
    refuse(
        &path,
        &[later],
        "topology",
        "edge split into 2 edges; selection one refuses to choose",
    );
    Ok(())
}
#[test]
fn a_cylinder_cut_obliquely_has_no_axis_from_its_elliptical_rim() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("ellipse.fcad");
    let mut doc = Document::create(&path)?;
    base(&mut doc, circle(id(1), [0., 0.], 3.)?, 10.)?;
    let c = std::f64::consts::FRAC_1_SQRT_2;
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(15),
            name: None,
            plane: DatumPlane::Fixed {
                placement: ferritecad_types::Transform::from_rows([
                    [c, 0., c, 0.],
                    [0., 1., 0., 0.],
                    [-c, 0., c, 5.],
                ])?,
            },
        },
        sketch(5, rectangle(id(15), [-20., -20.], [20., 20.])?)?,
        add(6, extrusion(id(5), SolidOperation::Cut, 20.)?),
    ])?;
    let reference = selected_edge(&doc, 6, |_, axis, _| !axis)?;
    doc.close()?;
    refuse(
        &path,
        &[rotation(PatternAxis::Edge { reference }, PI)?],
        "input",
        "a pattern axis needs a straight or circular edge",
    );
    Ok(())
}
#[test]
fn an_empty_intersection_is_a_kernel_failure() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let mut doc = Document::create(&path)?;
    base(&mut doc, rectangle(id(1), [0., 0.], [60., 40.])?, 10.)?;
    doc.write_changes(&[
        sketch(5, circle(id(1), [10., 20.], 3.)?)?,
        add(6, extrusion(id(5), SolidOperation::Intersect, 11.)?),
    ])?;
    doc.close()?;
    refuse(
        &path,
        &[row(2., 10.)?],
        "kernel",
        "the intersect result is empty and contains no solid",
    );
    Ok(())
}

#[test]
fn circular_span_and_axis_edits_keep_all_disconnected_solids() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("pin.fcad");
    let mut doc = Document::create(&path)?;
    base(&mut doc, circle(id(1), [20., 0.], 2.)?, 5.)?;
    doc.close()?;
    let out = dir.path().join("three.fcad");
    edit(
        &path,
        &out,
        &[
            rotation(axial()?, 2. * PI)?,
            EditChange::SetPatternGeometry {
                object: id(8),
                geometry: PatternGeometry::Circular {
                    axis: PatternAxis::Axis {
                        origin: Point3::new(0., 0., 0.)?,
                        direction: Vec3::new(0., 0., 1.)?,
                    },
                    reversed: true,
                },
            },
            EditChange::constant(id(8), ExpressionSlot::PatternAngle, PI)?,
        ],
        0,
    );
    let p = &inspect(&out)["patterns"][0];
    assert_eq!(p["display_value"], 180.);
    assert_eq!(p["display_unit"], "deg");
    assert_eq!(p["transform"]["reversed"], true);
    volume(&out, 60. * PI)
}

#[test]
fn stl_of_a_row_of_holes_is_independent_of_csf_mesh_algo() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("row.fcad");
    let mut doc = plate(&input, 240.)?;
    doc.write_changes(&[row(20., 10.)?])?;
    doc.close()?;

    let export = |file: &str, algorithm: Option<&str>| -> Result<Vec<u8>> {
        let out = dir.path().join(file);
        let mut cli = Command::new(env!("CARGO_BIN_EXE_ferritecad"));
        cli.env_remove("CSF_MeshAlgo");
        if let Some(value) = algorithm {
            cli.env("CSF_MeshAlgo", value);
        }
        let reply = cli
            .arg("export-stl")
            .arg(&input)
            .arg("-o")
            .arg(&out)
            .output()?;
        assert!(reply.status.success(), "{reply:?}");
        Ok(std::fs::read(out)?)
    };
    let clean = export("clean.stl", None)?;
    let forced = export("forced.stl", Some("delabella"))?;
    assert!(clean.len() > 84);
    assert!(clean == forced, "CSF_MeshAlgo changed the exported STL");
    Ok(())
}
