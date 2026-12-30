// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;
#[path = "../../ferritecad-fixtures/tests/support/helix_model.rs"]
mod helix_model;
use ExpressionSlot::{HelixPitch, HelixTurns};
use document_edit::{edit, inspect};
use ferritecad_document::*;
use ferritecad_kernel::{OperationContext, TessellationParams};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Result, Unit};
use helix_model::*;
use std::{f64::consts::PI, path::Path, process::Command};

use SolidOperation::{Cut, Intersect, NewBody};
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
    assert!((v - expected).abs() < 1e-6 * expected, "{v} vs {expected}");
    b.release_all(&mut k);
    doc.close()
}

const CYLINDER: f64 = PI * 12. * 12. * 20.;
const COMMON: f64 = 2. * PI * 2. * 11.5 * 2.;
const CUT_VOLUME: f64 = CYLINDER - COMMON;
const SQUARE: f64 = 2. * PI * 4. * 10.;

fn number(v: f64) -> Expression {
    Expression::constant(v).expect("finite")
}

#[test]
fn inspect_rebuild_and_topology_in_both_units() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for unit in [Unit::Millimeter, Unit::Inch] {
        let dir = tempfile::tempdir()?;
        let from = dir.path().join("section.fcad");
        let to = dir.path().join("body.fcad");
        base(&from, unit, "one", section("one")?)?.close()?;
        edit(&from, &to, &[sweep("one")?], 0);
        let facts = inspect(&to);
        assert_eq!(
            facts["helices"],
            json!([{
                "feature_id":id(7),"name":"Coil","previous_feature_id":null,
                "profile":id(10),"axis":"sketch_y","reversed":false,"left_handed":false,
                "pitch":{"expression":{"source":"5","value":5.},"display_unit":unit.symbol(),
                "display_value":if unit==Unit::Inch {5./25.4} else {5.}},
                "turns":{"expression":{"source":"1","value":1.},
                         "display_unit":"","display_value":1.},
                "operation":"new_body"
            }])
        );
        let result = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .args(["rebuild", "--json", "--cold"])
            .arg(&to)
            .output()?;
        assert!(result.status.success());
        let cold = serde_json::from_slice::<serde_json::Value>(&result.stdout).expect("json");
        for key in ["helices", "feature_results", "rebuild"] {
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
fn feature_pattern_refuses_helix_but_body_pattern_keeps_it() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    model(&path, "one")?.close()?;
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
    volume(&out, 2. * SQUARE)
}

fn history(case: &str, steps: Vec<(EditChange, f64)>) -> Result<()> {
    use ferritecad_jobs::{DocumentSession, HistoryLimits, LiveDocument, StepCommit};
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("input.fcad");
    base(
        &path,
        Unit::Millimeter,
        case,
        if case == "cut" {
            section(case)?
        } else {
            with_axis()?
        },
    )?
    .close()?;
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

fn with_axis() -> Result<Sketch> {
    let mut s = section("one")?;
    s.curves.push(SketchCurve {
        projection: None,
        id: curve(10),
        construction: true,
        geometry: SketchGeometry::Line {
            start: Point2::new(2., 0.)?,
            end: Point2::new(2., 5.)?,
        },
    });
    Ok(s)
}
fn axis() -> EditChange {
    EditChange::SetHelixAxis {
        object: id(7),
        axis: RevolveAxis::Line(curve(10)),
    }
}

#[test]
fn edit_axis_and_both_direction_flags() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("model.fcad");
    let mut doc = base(&path, Unit::Millimeter, "one", with_axis()?)?;
    doc.write_changes(&[sweep("one")?])?;
    doc.close()?;
    let out = dir.path().join("edited.fcad");
    edit(
        &path,
        &out,
        &[
            axis(),
            EditChange::SetReversed {
                object: id(7),
                reversed: true,
            },
            EditChange::SetHelixHandedness {
                object: id(7),
                left_handed: true,
            },
        ],
        0,
    );
    let facts = inspect(&out);
    let row = &facts["helices"][0];
    assert_eq!(row["axis"], json!({"line":curve(10)}));
    assert_eq!(row["left_handed"], true);
    assert_eq!(row["reversed"], true);
    volume(&out, 2. * PI * 4. * (10. - 2.))
}

#[test]
fn sketch_x_uses_the_y_distance_to_the_centre() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let root = dir.path().join("root.fcad");
    let mut doc = base(&root, Unit::Millimeter, "one", section("cut")?)?;
    doc.write_changes(&[sweep("one")?])?;
    doc.close()?;
    let tool = dir.path().join("tool.fcad");
    edit(
        &root,
        &tool,
        &[EditChange::SetHelixAxis {
            object: id(7),
            axis: RevolveAxis::SketchX,
        }],
        0,
    );
    volume(&tool, 2. * PI * 4. * 3.)
}

#[test]
fn new_body_axis_handedness_direction_pitch_and_turns_each_undo() -> Result<()> {
    let shifted = 2. * PI * 4. * (10. - 2.);
    history(
        "one",
        vec![
            (sweep("one")?, SQUARE),
            (axis(), shifted),
            (
                EditChange::SetHelixHandedness {
                    object: id(7),
                    left_handed: true,
                },
                shifted,
            ),
            (
                EditChange::SetReversed {
                    object: id(7),
                    reversed: true,
                },
                shifted,
            ),
            (EditChange::constant(id(7), HelixPitch, 6.)?, shifted),
            (EditChange::constant(id(7), HelixTurns, 1.5)?, 1.5 * shifted),
        ],
    )
}

#[test]
fn cut_intersect_and_remove_each_undo() -> Result<()> {
    history(
        "cut",
        vec![
            (sweep("cut")?, CUT_VOLUME),
            (
                EditChange::SetOperation {
                    object: id(7),
                    operation: Intersect,
                },
                COMMON,
            ),
            (EditChange::RemoveObject { object: id(7) }, CYLINDER),
        ],
    )
}

#[test]
fn sketch_and_axis_are_required_until_removal() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("input.fcad");
    let mut doc = base(&path, Unit::Millimeter, "cut", with_axis()?)?;
    doc.write_changes(&[sweep("cut")?, axis()])?;
    doc.close()?;
    rejected(
        &path,
        &[EditChange::RemoveObject { object: id(10) }],
        "input",
        &format!(
            "invalid input: sketch 'Unnamed' ({}) is referenced by Helix 'Coil' ({})",
            id(10),
            id(7)
        ),
    );
    rejected(
        &path,
        &[EditChange::RemoveCurve {
            sketch: id(10),
            curve: curve(10),
        }],
        "input",
        &axis_error(10),
    );
    let out = dir.path().join("removed.fcad");
    edit(
        &path,
        &out,
        &[
            EditChange::RemoveObject { object: id(7) },
            EditChange::RemoveCurve {
                sketch: id(10),
                curve: curve(10),
            },
            EditChange::RemoveObject { object: id(10) },
        ],
        0,
    );
    volume(&out, CYLINDER)
}

#[test]
fn suppress_rollback_and_insert_before_helix() -> Result<()> {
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
    volume(&hidden, CYLINDER)?;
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
    volume(&rolled, CYLINDER)?;
    let out = dir.path().join("inserted.fcad");
    edit(
        &rolled,
        &out,
        &[
            EditChange::AddSketch {
                object: id(50),
                name: None,
                sketch: circle(id(21), [0., 0.], 2.)?,
            },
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
        inspect(&out)["helices"][0]["previous_feature_id"],
        id(8).to_string()
    );
    volume(&out, CUT_VOLUME - 40. * std::f64::consts::PI)
}

#[test]
fn operation_must_agree_with_the_body_history() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    for (case, operation, reason) in [
        ("cut", NewBody, "NewBody consumes no earlier result"),
        ("one", Cut, "Add, Cut and Intersect need a predecessor"),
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
            &format!("Helix {}: invalid input: {reason}", id(7)),
        );
    }
    Ok(())
}

fn axis_error(i: usize) -> String {
    format!(
        "invalid input: document validation failed before cold rebuild: helix.axis: \
         Helix {} axis {} is not a Line of its profile sketch",
        id(7),
        curve(i)
    )
}

#[test]
fn wrong_kind_and_missing_axis() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("profile.fcad");
    base(&path, Unit::Millimeter, "spring", section("spring")?)?.close()?;
    let mut change = sweep("one")?;
    if let EditChange::AddBody {
        feature: FeatureAddition::Helix { profile, .. },
        ..
    } = &mut change
    {
        *profile = id(11);
    }
    rejected(
        &path,
        &[change],
        "input",
        &format!(
            "invalid input: Helix {} requires a sketch, got {}",
            id(7),
            id(11)
        ),
    );
    for i in [0, 10] {
        rejected(
            &path,
            &[
                sweep("one")?,
                EditChange::SetHelixAxis {
                    object: id(7),
                    axis: RevolveAxis::Line(curve(i)),
                },
            ],
            "input",
            &axis_error(i),
        );
    }
    Ok(())
}

#[test]
fn wrong_editor_target() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("model.fcad");
    model(&path, "one")?.close()?;
    let object = id(10);
    for (change, reason) in [
        (
            EditChange::SetOperation {
                object,
                operation: Cut,
            },
            "operation belongs to an Extrude, Revolve, Loft, Sweep, Helix or Combine",
        ),
        (
            EditChange::SetReversed {
                object,
                reversed: true,
            },
            "reversed belongs to an Extrude, Sweep or Helix",
        ),
        (
            EditChange::SetHelixAxis {
                object,
                axis: RevolveAxis::SketchY,
            },
            "helix axis belongs to a Helix",
        ),
        (
            EditChange::SetHelixHandedness {
                object,
                left_handed: true,
            },
            "handedness belongs to a Helix",
        ),
    ] {
        rejected(
            &path,
            &[change],
            "input",
            &format!("cannot edit object {object}: invalid input: {reason}"),
        );
    }
    Ok(())
}

#[test]
fn pitch_and_turn_limits() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("model.fcad");
    model(&path, "one")?.close()?;
    for (slot, v, reason) in [
        (HelixPitch, 0., "pitch must be positive, found 0 mm"),
        (HelixPitch, -1., "pitch must be positive, found -1 mm"),
        (HelixTurns, 0., "turns must be positive, found 0"),
        (HelixTurns, -1., "turns must be positive, found -1"),
        (HelixTurns, 100.01, "turns must not exceed 100"),
    ] {
        rejected(
            &path,
            &[EditChange::constant(id(7), slot, v)?],
            "input",
            &format!("Helix {}: invalid input: {reason}", id(7)),
        );
    }
    Ok(())
}

#[test]
fn overlapping_or_touching_turns_refuse_and_a_saved_failure_reopens_for_repair() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("model.fcad");
    model(&path, "one")?.close()?;
    let reason = format!(
        "invalid input: Helix {} profile must span less than one pitch along the axis",
        id(7)
    );
    for pitch in [1.5, 2.] {
        failed(
            &path,
            &[EditChange::constant(id(7), HelixPitch, pitch)?],
            "input",
            &reason,
        );
    }
    let mut doc = Document::open(&path)?;
    doc.write_changes(&[EditChange::constant(id(7), HelixPitch, 1.5)?])?;
    doc.close()?;
    assert_eq!(inspect(&path)["rebuild"]["failed"][0]["message"], reason);
    let out = dir.path().join("repaired.fcad");
    edit(
        &path,
        &out,
        &[EditChange::constant(id(7), HelixPitch, 5.)?],
        0,
    );
    volume(&out, SQUARE)
}

#[test]
fn axis_cannot_touch_or_cross_the_drawing() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for x in [0., -1.] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("axis.fcad");
        let s = ferritecad_fixtures::result_sets::rectangle(id(11), [x, 0.], [x + 2., 2.])?;
        base(&path, Unit::Millimeter, "one", s)?.close()?;
        failed(
            &path,
            &[sweep("one")?],
            "input",
            &format!(
                "invalid input: Helix {} profile touches or crosses the axis",
                id(7)
            ),
        );
    }
    Ok(())
}

fn bad_sketch(shape: Sketch, reason: &str) -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("sketch.fcad");
    base(&path, Unit::Millimeter, "one", shape)?.close()?;
    failed(
        &path,
        &[sweep("one")?],
        "input",
        &format!("invalid input: Helix {} sketch {} {reason}", id(7), id(10)),
    );
    Ok(())
}

#[test]
fn empty_drawing() -> Result<()> {
    let mut empty = section("one")?;
    empty.curves.clear();
    bad_sketch(
        empty,
        "gives no profile: invalid input: the sketch has no main Line, Arc, Circle or Spline, \
         so it gives no profile",
    )
}

#[test]
fn open_drawing() -> Result<()> {
    let mut shape = section("one")?;
    shape.curves.pop();
    bad_sketch(
        shape,
        &format!(
            "gives no profile: invalid input: the profile does not close: curve \
             {} has a free end at (9, 2)",
            curve(2)
        ),
    )
}

#[test]
fn sweep_a_tube_from_a_nested_contour() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let from = dir.path().join("sketch.fcad");
    let to = dir.path().join("tube.fcad");
    let mut shape = section("one")?;
    shape.curves.extend(circle(id(11), [10., 1.], 0.5)?.curves);
    base(&from, Unit::Millimeter, "one", shape)?.close()?;
    edit(&from, &to, &[sweep("one")?], 0);
    volume(&to, SQUARE - 20. * PI * PI * 0.25)
}

#[test]
fn disjoint_regions() -> Result<()> {
    let mut shape = section("one")?;
    shape.curves.extend(circle(id(11), [20., 0.], 1.)?.curves);
    bad_sketch(
        shape,
        "has multiple regions; each Helix profile needs its own sketch",
    )
}

#[test]
fn missing_predecessor_result_is_topology() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("suppressed.fcad");
    let mut doc = base(&path, Unit::Millimeter, "cut", section("cut")?)?;
    doc.write_changes(&[EditChange::SetSuppressed {
        object: id(3),
        suppressed: true,
    }])?;
    doc.close()?;
    failed(
        &path,
        &[sweep("cut")?],
        "topology",
        &format!(
            "unresolved topology reference: Helix {} predecessor {} is not built",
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
    let mut doc = base(&path, Unit::Millimeter, "cut", section("cut")?)?;
    let face = EntityReference::new(ReferenceMeaning {
        producer: id(3),
        kind: EntityKind::Face,
        selection: Selection::One,
        digest: ferritecad_types::ContentHash::of_bytes(b"missing"),
    });
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(41),
            name: None,
            plane: DatumPlane::Face {
                result: id(3),
                face,
                offset_mm: number(0.),
            },
        },
        EditChange::AddSketch {
            object: id(40),
            name: None,
            sketch: circle(id(41), [10., 1.], 1.)?,
        },
    ])?;
    doc.close()?;
    let mut change = sweep("cut")?;
    if let EditChange::AddFeature {
        feature: FeatureAddition::Helix { profile, .. },
        ..
    } = &mut change
    {
        *profile = id(40);
    }
    failed(
        &path,
        &[change],
        "topology",
        &format!(
            "unresolved topology reference: Helix {} sketch {} is not built",
            id(7),
            id(40)
        ),
    );
    Ok(())
}

#[test]
fn failed_kernel_result_leaves_input_intact() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("short.fcad");
    base(&path, Unit::Millimeter, "one", section("one")?)?.close()?;
    failed(
        &path,
        &[
            sweep("one")?,
            EditChange::constant(id(7), HelixTurns, 1e-14)?,
        ],
        "kernel",
        &format!(
            "Helix {}: geometry kernel failure: building a helix: could not build the helical path",
            id(7)
        ),
    );
    Ok(())
}

#[test]
fn length_and_scalar_parameters_drive_the_same_tool() -> Result<()> {
    use ferritecad_types::Dimension;
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("profile.fcad");
    base(&path, Unit::Millimeter, "one", section("one")?)?.close()?;
    let first = dir.path().join("first.fcad");
    edit(
        &path,
        &first,
        &[
            EditChange::AddParameter {
                object: id(80),
                name: "advance".into(),
                dimension: Dimension::Length,
                expression: "5 mm".into(),
            },
            EditChange::AddParameter {
                object: id(81),
                name: "count".into(),
                dimension: Dimension::Scalar,
                expression: "1".into(),
            },
            sweep("one")?,
            EditChange::SetExpressionText {
                object: id(7),
                slot: HelixPitch,
                source: "advance".into(),
            },
            EditChange::SetExpressionText {
                object: id(7),
                slot: HelixTurns,
                source: "count".into(),
            },
        ],
        0,
    );
    volume(&first, SQUARE)?;
    let next = dir.path().join("next.fcad");
    edit(
        &first,
        &next,
        &[
            EditChange::SetParameter {
                object: id(80),
                expression: "6 mm".into(),
            },
            EditChange::SetParameter {
                object: id(81),
                expression: "2.5".into(),
            },
        ],
        0,
    );
    let facts = inspect(&next);
    assert_eq!(
        facts["helices"][0]["pitch"]["expression"],
        json!({"source":"advance","value":6.})
    );
    assert_eq!(
        facts["helices"][0]["turns"]["expression"],
        json!({"source":"count","value":2.5})
    );
    volume(&next, 2.5 * SQUARE)
}
