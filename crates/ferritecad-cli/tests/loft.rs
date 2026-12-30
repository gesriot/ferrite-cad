// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;
#[path = "../../ferritecad-fixtures/tests/support/loft_model.rs"]
mod loft_model;
use document_edit::{edit, inspect};
use ferritecad_document::*;
use ferritecad_kernel::{OperationContext, TessellationParams};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Result, Transform, Unit};
use loft_model::*;
use std::{path::Path, process::Command};

use SolidOperation::{Add, Cut, Intersect, NewBody};
use ferritecad_fixtures::datum_planes::circle;
use ferritecad_fixtures::result_sets::extrusion;
use serde_json::json;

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

const CUT_VOLUME: f64 = 24000. - 7000. / 3.;

fn number(v: f64) -> Expression {
    Expression::constant(v).expect("finite")
}

fn profiles(ns: &[usize]) -> EditChange {
    EditChange::SetLoftProfiles {
        object: id(7),
        profiles: ns.iter().copied().map(id).collect(),
    }
}

#[test]
fn inspect_rebuild_and_topology_in_both_units() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for unit in [Unit::Millimeter, Unit::Inch] {
        let dir = tempfile::tempdir()?;
        let from = dir.path().join("sections.fcad");
        let to = dir.path().join("body.fcad");
        base(&from, unit, "linear")?.close()?;
        edit(&from, &to, &[loft(&[30, 10], true, NewBody)], 0);
        let facts = inspect(&to);
        assert_eq!(
            facts["lofts"],
            json!([{
                "feature_id":id(7),"name":"Transition","previous_feature_id":null,
                "profiles":[id(30),id(10)],"ruled":true,"operation":"new_body"
            }])
        );
        let result = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .args(["rebuild", "--json", "--cold"])
            .arg(&to)
            .output()?;
        assert!(result.status.success());
        let cold = serde_json::from_slice::<serde_json::Value>(&result.stdout).expect("json");
        for key in ["lofts", "feature_results", "rebuild"] {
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
        assert_eq!(count, 6);
        b.release_all(&mut k);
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
fn feature_pattern_refuses_loft_but_body_pattern_keeps_it() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    model(&path, "linear")?.close()?;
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
    volume(&out, 14000.)
}

fn history(case: &str, steps: Vec<(EditChange, f64)>) -> Result<()> {
    use ferritecad_jobs::{DocumentSession, HistoryLimits, LiveDocument, StepCommit};
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("input.fcad");
    base(&path, Unit::Millimeter, case)?.close()?;
    let ctx = OperationContext::default();
    let mut live = LiveDocument::open(
        DocumentSession::open_in(dir.path(), &path, HistoryLimits::default())?,
        OcctKernel::new()?,
        |_, _| unreachable!("no imports"),
        TessellationParams::default(),
        &ctx,
    )?;
    for (change, expected) in steps {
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

#[test]
fn new_body_section_order_and_interpolation_have_independent_undo_steps() -> Result<()> {
    history(
        "order",
        vec![
            (loft(&[30, 20, 10], true, NewBody), 4053.333333333335),
            (profiles(&[10, 20, 30]), 4053.333333333335),
            (profiles(&[30, 20, 10]), 4053.333333333335),
            (
                EditChange::SetLoftRuled {
                    object: id(7),
                    ruled: false,
                },
                3330.126921855194,
            ),
        ],
    )
}

#[test]
fn cut_change_operation_and_remove_have_independent_undo_steps() -> Result<()> {
    history(
        "cut",
        vec![
            (loft(&[30, 10], false, Cut), CUT_VOLUME),
            (
                EditChange::SetOperation {
                    object: id(7),
                    operation: Intersect,
                },
                7000. / 3.,
            ),
            (
                EditChange::SetOperation {
                    object: id(7),
                    operation: Add,
                },
                24000.,
            ),
            (EditChange::RemoveObject { object: id(7) }, 24000.),
        ],
    )
}

#[test]
fn sections_are_protected_until_loft_removal() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("input.fcad");
    model(&path, "cut")?.close()?;
    for section in [30, 10] {
        rejected(
            &path,
            &[EditChange::RemoveObject {
                object: id(section),
            }],
            "input",
            &format!(
                "invalid input: sketch 'Unnamed' ({}) is referenced by Loft 'Transition' ({})",
                id(section),
                id(7)
            ),
        );
    }
    let out = dir.path().join("removed.fcad");
    edit(
        &path,
        &out,
        &[
            EditChange::RemoveObject { object: id(7) },
            EditChange::RemoveObject { object: id(30) },
        ],
        0,
    );
    volume(&out, 24000.)
}

#[test]
fn suppress_rollback_and_insert_before_loft() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("input.fcad");
    model(&path, "cut")?.close()?;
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
    let out = dir.path().join("inserted.fcad");
    edit(
        &rolled,
        &out,
        &[
            sketch(50, circle(id(41), [20., 0.], 2.)?),
            EditChange::AddFeature {
                object: id(8),
                body: id(2),
                name: None,
                feature: extrusion(id(50), Cut, 10.)?,
            },
            EditChange::SetRollback {
                object: id(2),
                feature: None,
            },
        ],
        0,
    );
    assert_eq!(
        inspect(&out)["lofts"][0]["previous_feature_id"],
        id(8).to_string()
    );
    volume(&out, CUT_VOLUME - 40. * std::f64::consts::PI)
}

#[test]
fn moving_the_top_datum_changes_height() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("input.fcad");
    let mut doc = Document::create(&path)?;
    let mut changes = section(30, 0., Transform::IDENTITY, square(30, 20.)?)?.to_vec();
    changes.push(EditChange::AddDatumPlane {
        object: id(11),
        name: None,
        plane: DatumPlane::Offset {
            from: id(31),
            distance_mm: number(30.),
        },
    });
    changes.push(sketch(10, square(10, 10.)?));
    changes.push(loft(&[30, 10], true, NewBody));
    doc.write_changes(&changes)?;
    doc.close()?;
    volume(&path, 7000.)?;
    let out = dir.path().join("raised.fcad");
    edit(
        &path,
        &out,
        &[EditChange::constant(
            id(11),
            ExpressionSlot::DatumOffset,
            40.,
        )?],
        0,
    );
    volume(&out, 40. / 3. * (400. + 200. + 100.))
}

#[test]
fn count_and_duplicates_are_input_errors() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("input.fcad");
    model(&path, "linear")?.close()?;
    for list in [vec![], vec![10], (100..201).collect()] {
        rejected(
            &path,
            &[profiles(&list)],
            "input",
            &format!(
                "Loft {}: invalid input: expected 2 to 100 profile sketches",
                id(7)
            ),
        );
    }
    rejected(
        &path,
        &[profiles(&[30, 10, 30])],
        "input",
        &format!(
            "Loft {}: invalid input: repeated profile sketch {}",
            id(7),
            id(30)
        ),
    );
    Ok(())
}

#[test]
fn wrong_section_kind_is_input() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("input.fcad");
    model(&path, "linear")?.close()?;
    rejected(
        &path,
        &[profiles(&[30, 11])],
        "input",
        &format!(
            "invalid input: Loft {} requires a sketch, got {}",
            id(7),
            id(11)
        ),
    );
    Ok(())
}

#[test]
fn operation_must_agree_with_the_body_history() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    for (case, operation, reason) in [
        ("cut", NewBody, "NewBody consumes no earlier result"),
        ("linear", Cut, "Add, Cut and Intersect need a predecessor"),
    ] {
        let path = dir.path().join(format!("{case}.fcad"));
        model(&path, case)?.close()?;
        rejected(
            &path,
            &[EditChange::SetOperation {
                object: id(7),
                operation,
            }],
            "input",
            &format!("Loft {}: invalid input: {reason}", id(7)),
        );
    }
    Ok(())
}

#[test]
fn coplanar_neighbours_refuse_and_a_saved_failure_can_be_repaired() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("input.fcad");
    let mut doc = base(&path, Unit::Millimeter, "flat")?;
    doc.write_changes(&section(20, 30., Transform::IDENTITY, square(20, 10.)?)?)?;
    doc.close()?;
    let reason = format!(
        "invalid input: Loft {} adjacent sketches {} and {} lie in the same plane",
        id(7),
        id(30),
        id(10)
    );
    let bad = loft(&[30, 10], false, NewBody);
    failed(&path, std::slice::from_ref(&bad), "input", &reason);
    let mut doc = Document::open(&path)?;
    doc.write_changes(&[bad])?;
    doc.close()?;
    assert_eq!(inspect(&path)["rebuild"]["failed"][0]["message"], reason);
    let to = dir.path().join("repaired.fcad");
    edit(&path, &to, &[profiles(&[30, 20])], 0);
    volume(&to, 7000.)
}

#[test]
fn a_sequence_that_turns_back_is_refused() -> Result<()> {
    if !native() {
        return Ok(());
    }
    // Heights 0, 20 and 10: OCCT returns a valid solid of 6506.67 - 1720 mm³.
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("input.fcad");
    base(&path, Unit::Millimeter, "order")?.close()?;
    let reason = format!(
        "invalid input: Loft {} turns back at sketch {}: sketches {} and {} \
         are not on opposite sides of its plane",
        id(7),
        id(10),
        id(30),
        id(20)
    );
    failed(
        &path,
        &[loft(&[30, 10, 20], true, NewBody)],
        "input",
        &reason,
    );
    let built = dir.path().join("built.fcad");
    edit(&path, &built, &[loft(&[30, 20, 10], true, NewBody)], 0);
    failed(&built, &[profiles(&[30, 10, 20])], "input", &reason);
    Ok(())
}

fn bad_sketch(shape: Sketch, reason: &str) -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("input.fcad");
    let mut doc = base(&path, Unit::Millimeter, "linear")?;
    doc.write_changes(&[sketch(20, shape)])?;
    doc.close()?;
    failed(
        &path,
        &[loft(&[30, 20], false, NewBody)],
        "input",
        &format!("invalid input: Loft {} sketch {} {reason}", id(7), id(20)),
    );
    Ok(())
}

#[test]
fn empty_drawing() -> Result<()> {
    let mut empty = square(10, 10.)?;
    empty.curves.clear();
    bad_sketch(
        empty,
        "gives no profile: invalid input: the sketch has no main Line, Arc, Circle or Spline, \
         so it gives no profile",
    )
}

#[test]
fn open_drawing() -> Result<()> {
    let mut shape = square(10, 10.)?;
    shape.curves.pop();
    bad_sketch(
        shape,
        &format!(
            "gives no profile: invalid input: the profile does not close: curve \
             {} has a free end at (-5, 5)",
            curve(20, 2)
        ),
    )
}

#[test]
fn unequal_hole_counts() -> Result<()> {
    let mut shape = square(10, 10.)?;
    shape.curves.extend(circle(id(11), [0., 0.], 1.)?.curves);
    bad_sketch(shape, "has 1 inner contour, the first section has 0")
}

#[test]
fn holes_must_clear_the_boundary_and_each_other() -> Result<()> {
    for (centres, a, b) in [(vec![4.], 1, 4), (vec![4.5], 1, 4), (vec![0., 1.], 4, 5)] {
        let mut shape = square(10, 10.)?;
        for x in centres {
            shape.curves.extend(circle(id(11), [x, 0.], 1.)?.curves);
        }
        bad_sketch(
            shape,
            &format!(
                "gives no profile: invalid input: profile curves {} and {} intersect or touch; \
             check for self-intersections",
                curve(20, a),
                curve(20, b)
            ),
        )?;
    }
    Ok(())
}

#[test]
fn disjoint_regions() -> Result<()> {
    let mut shape = square(10, 10.)?;
    shape.curves.extend(circle(id(11), [20., 0.], 1.)?.curves);
    bad_sketch(
        shape,
        "has multiple regions; each Loft profile needs its own sketch",
    )
}

#[test]
fn crossing_sections_refuse_an_invalid_solid() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("input.fcad");
    let mut doc = base(&path, Unit::Millimeter, "linear")?;
    doc.write_changes(&section(
        20,
        0.,
        Transform::from_rows([[1., 0., 0., 0.], [0., 0., -1., 0.], [0., 1., 0., 0.]])?,
        square(20, 10.)?,
    )?)?;
    doc.close()?;
    failed(
        &path,
        &[loft(&[30, 20], true, NewBody)],
        "kernel",
        &format!(
            "Loft {}: geometry kernel failure: building a loft: \
             solid volume must be finite and positive",
            id(7)
        ),
    );
    Ok(())
}

#[test]
fn missing_predecessor_result_is_topology() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("suppressed.fcad");
    let mut doc = base(&path, Unit::Millimeter, "cut")?;
    doc.write_changes(&[EditChange::SetSuppressed {
        object: id(3),
        suppressed: true,
    }])?;
    doc.close()?;
    failed(
        &path,
        &[loft(&[30, 10], false, Cut)],
        "topology",
        &format!(
            "unresolved topology reference: Loft {} predecessor {} is not built",
            id(7),
            id(3)
        ),
    );
    Ok(())
}

#[test]
fn unavailable_sketch_is_topology() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("broken.fcad");
    let mut doc = base(&path, Unit::Millimeter, "cut")?;
    let face = EntityReference::new(ReferenceMeaning {
        producer: id(3),
        kind: EntityKind::Face,
        selection: Selection::One,
        digest: ferritecad_types::ContentHash::of_bytes(b"missing"),
    });
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(21),
            name: None,
            plane: DatumPlane::Face {
                result: id(3),
                face,
                offset_mm: number(0.),
            },
        },
        sketch(20, square(20, 10.)?),
    ])?;
    doc.close()?;
    failed(
        &path,
        &[loft(&[30, 20], false, Cut)],
        "topology",
        &format!(
            "unresolved topology reference: Loft {} sketch {} is not built",
            id(7),
            id(20)
        ),
    );
    Ok(())
}

#[test]
fn length_parameter_changes_the_upper_square() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[
        (ferritecad_occt::is_available(), "OCCT"),
        (cfg!(feature = "planegcs"), "PLANEGCS"),
    ]) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("input.fcad");
    let mut doc = base(&path, Unit::Millimeter, "linear")?;
    let mut changes = vec![EditChange::AddParameter {
        object: id(80),
        name: "side".into(),
        dimension: ferritecad_types::Dimension::Length,
        expression: "10 mm".into(),
    }];
    let coord = |positive| {
        if positive {
            Expression::new("side / 2", 5.)
        } else {
            Expression::new("-side / 2", -5.)
        }
    };
    for i in 0..4 {
        for (selector, index) in [
            (SketchPointSelector::Start, i),
            (SketchPointSelector::End, (i + 1) % 4),
        ] {
            changes.push(EditChange::AddConstraint {
                sketch: id(10),
                constraint: SketchConstraint {
                    id: curve(60, changes.len()),
                    rule: SketchConstraintRule::Fixed {
                        point: SketchPointRef::new(curve(10, i), selector),
                        x: coord(index == 1 || index == 2)?,
                        y: coord(index >= 2)?,
                    },
                },
            });
        }
    }
    changes.push(loft(&[30, 10], false, NewBody));
    doc.write_changes(&changes)?;
    doc.close()?;
    volume(&path, 7000.)?;
    let out = dir.path().join("changed.fcad");
    edit(
        &path,
        &out,
        &[EditChange::SetParameter {
            object: id(80),
            expression: "12 mm".into(),
        }],
        0,
    );
    volume(&out, 30. / 3. * (400. + 240. + 144.))
}
