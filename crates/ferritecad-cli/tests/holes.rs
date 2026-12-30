// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;
#[path = "../../ferritecad-fixtures/tests/support/hole_model.rs"]
mod hole_model;
use document_edit::{edit, inspect};
use ferritecad_document::*;
use ferritecad_kernel::{OperationContext, TessellationParams};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Dimension, Result, Unit};
use hole_model::*;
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
fn base(path: &Path) -> Result<Document> {
    plate(path, Unit::Millimeter, 10., vec![centre(0, 10., 20.)?])
}
fn edit_slot(slot: ExpressionSlot, value: f64) -> Result<EditChange> {
    EditChange::constant(id(7), slot, value)
}
fn change_head(head: HoleHead) -> EditChange {
    EditChange::SetHoleHead {
        object: id(7),
        head,
    }
}
fn change_end(extent: HoleExtent) -> EditChange {
    EditChange::SetHoleExtent {
        object: id(7),
        extent,
    }
}
fn direction(reversed: bool) -> EditChange {
    EditChange::SetHoleDirection {
        object: id(7),
        reversed,
    }
}
fn bore(d: f64, depth: f64) -> HoleHead {
    HoleHead::Counterbore {
        diameter: number(d),
        depth: number(depth),
    }
}
fn sink(d: f64, deg: f64) -> HoleHead {
    HoleHead::Countersink {
        diameter: number(d),
        angle: number(deg.to_radians()),
    }
}
fn drill(depth: f64, deg: f64) -> HoleExtent {
    HoleExtent::Blind {
        depth: number(depth),
        tip: HoleTip::Drill {
            angle: number(deg.to_radians()),
        },
    }
}

#[test]
fn holes_in_document_units_and_topology() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for (unit, expected) in [(Unit::Millimeter, 6.), (Unit::Inch, 0.2362204724409449)] {
        let dir = tempfile::tempdir()?;
        let from = dir.path().join("plate.fcad");
        let to = dir.path().join("out.fcad");
        let p = centre(0, 10., 20.)?;
        plate(&from, unit, 10., vec![p.clone()])?.close()?;
        edit(
            &from,
            &to,
            &[add(hole("drill")), change_head(sink(12., 90.))],
            0,
        );
        let facts = inspect(&to);
        let row = &facts["holes"][0];
        assert_eq!(row["diameter"]["display_value"], expected);
        assert_eq!(row["diameter"]["display_unit"], unit.symbol());
        assert_eq!(row["extent"]["tip"]["angle"]["display_value"], 118.);
        assert_eq!(row["head"]["angle"]["display_value"], 90.);
        assert_eq!(row["points"], 1);
        assert_eq!(row["sketch"], id(6).to_string());
        let result = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .args(["rebuild", "--json", "--cold"])
            .arg(&to)
            .output()?;
        assert!(result.status.success());
        let cold = serde_json::from_slice::<serde_json::Value>(&result.stdout).expect("json");
        assert_eq!(cold["result"]["holes"], facts["holes"]);
        assert_eq!(cold["result"]["feature_results"], facts["feature_results"]);
        assert_eq!(cold["result"]["rebuild"], facts["rebuild"]);
        for cmd in ["rebuild", "inspect", "print-topology"] {
            let mut c = Command::new(env!("CARGO_BIN_EXE_ferritecad"));
            c.arg(cmd).arg(&to);
            if cmd == "rebuild" {
                c.arg("--cold");
            }
            let result = c.output()?;
            let text = String::from_utf8_lossy(&result.stdout);
            assert!(result.status.success());
            let expected = if cmd == "print-topology" {
                format!("hole at point {}, section Wall", p.id)
            } else {
                format!("1 hole, diameter {expected} {}", unit.symbol())
            };
            assert!(text.contains(&expected), "{text}");
        }
    }
    Ok(())
}
#[test]
fn parameter_drives_diameter_and_twice_the_depth() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let from = root.path().join("plate.fcad");
    let to = root.path().join("out.fcad");
    base(&from)?.close()?;
    edit(
        &from,
        &to,
        &[
            EditChange::AddParameter {
                object: id(10),
                name: "d".into(),
                dimension: Dimension::Length,
                expression: "4 mm".into(),
            },
            add(FeatureAddition::Hole {
                sketch: id(6),
                reversed: false,
                diameter: Expression::new("d", 4.)?,
                extent: HoleExtent::Blind {
                    depth: Expression::new("2*d", 8.)?,
                    tip: HoleTip::Flat,
                },
                head: HoleHead::Simple,
            }),
        ],
        0,
    );
    volume(&to, 24000. - 32. * PI)?;
    let out = root.path().join("smaller.fcad");
    edit(
        &to,
        &out,
        &[EditChange::SetParameter {
            object: id(10),
            expression: "3 mm".into(),
        }],
        0,
    );
    volume(&out, 24000. - 13.5 * PI)?;
    let end = root.path().join("tip.fcad");
    edit(&out, &end, &[change_end(drill(9., 118.))], 0);
    assert_eq!(
        inspect(&end)["holes"][0]["extent"]["depth"]["expression"],
        "2*d"
    );
    Ok(())
}
#[test]
fn counterbore_depth_is_independent_of_blind_depth() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let mut doc = base(&path)?;
    doc.write_changes(&[add(hole("flat")), change_head(bore(11., 4.))])?;
    doc.close()?;
    let out = dir.path().join("edit.fcad");
    edit(
        &path,
        &out,
        &[edit_slot(ExpressionSlot::HoleHeadDepth, 2.)?],
        0,
    );
    let h = &inspect(&out)["holes"][0];
    assert_eq!(h["head"]["depth"]["value"], 2.);
    assert_eq!(h["extent"]["depth"]["value"], 8.);
    volume(&out, 24000. - 114.5 * PI)?;
    let next = dir.path().join("sink.fcad");
    edit(&out, &next, &[change_head(sink(15., 90.))], 0);
    assert_eq!(
        inspect(&next)["holes"][0]["head"]["diameter"],
        h["head"]["diameter"]
    );
    Ok(())
}
#[test]
fn one_undo_and_redo_per_hole_change() -> Result<()> {
    use ferritecad_jobs::{DocumentSession, HistoryLimits, LiveDocument, StepCommit};
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    plate(&path, Unit::Millimeter, 5., vec![centre(0, 10., 20.)?])?.close()?;
    let ctx = OperationContext::default();
    let mut live = LiveDocument::open(
        DocumentSession::open_in(dir.path(), &path, HistoryLimits::default())?,
        OcctKernel::new()?,
        |_, _| unreachable!("no imports"),
        TessellationParams::default(),
        &ctx,
    )?;
    for (change, removed) in [
        (add(hole("through")), 45.),
        (
            change_end(HoleExtent::Blind {
                depth: number(4.),
                tip: HoleTip::Flat,
            }),
            36.,
        ),
        (change_head(bore(10., 2.)), 68.),
        (direction(true), 68.),
        (edit_slot(ExpressionSlot::HoleDiameter, 4.)?, 58.),
        (EditChange::RemoveObject { object: id(7) }, 0.),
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
fn refusal(from: &Path, changes: &[EditChange], kind: &str, message: &str) {
    let err = &edit(from, &from.with_file_name("refused.fcad"), changes, 2)["error"];

    assert_eq!(err["kind"], kind, "{err}");
    let expected = if err["rebuild"].is_object() {
        let feature = id(7);
        let body = id(2);
        let failure = match kind {
            "kernel" => format!("Hole {feature}: geometry kernel failure: {message}"),
            "input" => format!("invalid input: {message}"),
            _ => unreachable!(),
        };
        assert_eq!(err["rebuild"]["failed"][0]["message"], failure);
        assert_eq!(
            err["details"],
            format!("{feature}: {failure}\n{body}: depends on {feature}")
        );
        let summary = err["message"].as_str().expect("readable refusal");
        assert!(!summary.contains(&feature.to_string()), "{summary}");
        assert!(!summary.contains(&body.to_string()), "{summary}");
        return;
    } else if message.starts_with("hole ") {
        format!("Hole {}: invalid input: {message}", id(7))
    } else {
        format!("invalid input: {message}")
    };
    assert_eq!(err["message"], expected);
}
#[test]
fn feature_pattern_repeats_the_drill_and_body_pattern_keeps_it() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let mut doc = base(&path)?;
    doc.write_changes(&[add(hole("through"))])?;
    doc.close()?;
    let mut row = pattern(PatternSource::Features {
        features: vec![id(7)],
    });
    if let EditChange::AddFeature {
        feature:
            FeatureAddition::Pattern {
                transform: PatternTransform::Linear { spacing_mm, .. },
                ..
            },
        ..
    } = &mut row
    {
        *spacing_mm = number(20.);
    }
    let holes = dir.path().join("row.fcad");
    edit(&path, &holes, &[row], 0);
    volume(&holes, 24000. - 180. * PI)?;
    let out = dir.path().join("copies.fcad");
    edit(&path, &out, &[pattern(PatternSource::Body)], 0);
    volume(&out, 48000. - 180. * PI)
}
#[test]
fn sketch_cannot_be_removed_until_hole_is_removed() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let mut doc = base(&path)?;
    doc.write_changes(&[add(hole("through"))])?;
    doc.close()?;
    refusal(
        &path,
        &[EditChange::RemoveObject { object: id(6) }],
        "input",
        &format!(
            "sketch 'Unnamed' ({}) is referenced by Hole 'Unnamed' ({})",
            id(6),
            id(7)
        ),
    );
    Ok(())
}
#[test]
fn reversed_points_away_and_names_the_missing_centre() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    base(&path)?.close()?;
    refusal(
        &path,
        &[add(hole("through")), direction(true)],
        "kernel",
        &format!(
            "hole at point {} leaves no face in the result",
            centre(0, 10., 20.)?.id
        ),
    );
    Ok(())
}
#[test]
fn outside_point_refuses_whole_edit_and_saved_failure_can_be_repaired() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let p = centre(1, 80., 20.)?;
    let mut doc = base(&path)?;
    doc.write_changes(&[add(hole("through"))])?;
    doc.close()?;
    let bad = EditChange::AddCurve {
        sketch: id(6),
        curve: p.clone(),
    };
    refusal(
        &path,
        std::slice::from_ref(&bad),
        "kernel",
        &format!("hole at point {} leaves no face in the result", p.id),
    );
    let mut doc = Document::open(&path)?;
    doc.write_changes(&[bad])?;
    doc.close()?;
    assert_eq!(
        inspect(&path)["rebuild"]["failed"][0]["id"],
        id(7).to_string()
    );
    let failed = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
        .args(["rebuild", "--json", "--cold"])
        .arg(&path)
        .output()?;
    assert_eq!(failed.status.code(), Some(2));
    let wire = serde_json::from_slice::<serde_json::Value>(&failed.stdout).expect("response");
    assert_eq!(wire["ok"], false);
    assert_eq!(wire["error"]["kind"], "kernel");
    assert_eq!(wire["error"]["rebuild"], inspect(&path)["rebuild"]);
    let fixed = dir.path().join("fixed.fcad");
    edit(
        &path,
        &fixed,
        &[EditChange::RemoveCurve {
            sketch: id(6),
            curve: p.id,
        }],
        0,
    );
    volume(&fixed, 24000. - 90. * PI)
}

#[test]
fn suppress_rollback_and_insert_before_hole() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("holes.fcad");
    let mut doc = base(&path)?;
    doc.write_changes(&[add(hole("through"))])?;
    doc.close()?;
    let paused = dir.path().join("paused.fcad");
    edit(
        &path,
        &paused,
        &[EditChange::SetSuppressed {
            object: id(7),
            suppressed: true,
        }],
        0,
    );
    volume(&paused, 24000.)?;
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
    let mid = dir.path().join("mid.fcad");
    edit(
        &rolled,
        &mid,
        &[
            EditChange::AddSketch {
                object: id(11),
                name: None,
                sketch: Sketch {
                    plane: id(5),
                    curves: vec![centre(2, 40., 20.)?],
                    constraints: vec![],
                },
            },
            EditChange::AddFeature {
                object: id(12),
                body: id(2),
                name: None,
                feature: FeatureAddition::Hole {
                    sketch: id(11),
                    reversed: false,
                    diameter: number(4.),
                    extent: HoleExtent::ThroughAll,
                    head: HoleHead::Simple,
                },
            },
        ],
        0,
    );
    let tip = dir.path().join("tip.fcad");
    edit(
        &mid,
        &tip,
        &[EditChange::SetRollback {
            object: id(2),
            feature: None,
        }],
        0,
    );
    assert!(
        inspect(&tip)["holes"]
            .as_array()
            .expect("array")
            .iter()
            .any(|row| row["feature_id"] == id(7).to_string()
                && row["previous_feature_id"] == id(12).to_string())
    );
    volume(&tip, 24000. - 130. * PI)
}
#[test]
fn bad_dimensions_refuse_the_complete_edit() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    base(&path)?.close()?;
    for (change, reason) in [
        (
            edit_slot(ExpressionSlot::HoleDiameter, 0.)?,
            "hole diameter must be positive and finite",
        ),
        (
            edit_slot(ExpressionSlot::HoleDepth, -1.)?,
            "hole depth must be positive and finite",
        ),
        (
            change_head(bore(0., 4.)),
            "hole head diameter must be positive and finite",
        ),
        (
            change_head(bore(11., 0.)),
            "hole counterbore depth must be positive and finite",
        ),
        (
            change_head(bore(6., 4.)),
            "hole head diameter must exceed the bore diameter",
        ),
        (
            change_head(sink(5., 90.)),
            "hole head diameter must exceed the bore diameter",
        ),
        (
            change_head(bore(11., 8.)),
            "hole head must end before the blind depth",
        ),
        (
            change_head(sink(24., 90.)),
            "hole head must end before the blind depth",
        ),
        (
            change_head(sink(12., 0.)),
            "hole countersink angle must be greater than 0 and less than 180 degrees",
        ),
        (
            change_head(sink(12., 180.)),
            "hole countersink angle must be greater than 0 and less than 180 degrees",
        ),
        (
            change_end(drill(8., 0.)),
            "hole drill angle must be greater than 0 and less than 180 degrees",
        ),
        (
            change_end(drill(8., 180.)),
            "hole drill angle must be greater than 0 and less than 180 degrees",
        ),
    ] {
        refusal(&path, &[add(hole("flat")), change], "input", reason);
    }
    Ok(())
}
#[test]
fn only_one_to_a_thousand_main_points() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for count in [0, 1001] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("plate.fcad");
        let mut points = (0..count)
            .map(|i| centre(i, i as f64, 0.))
            .collect::<Result<Vec<_>>>()?;
        let mut construction = centre(1100, 10., 20.)?;
        construction.construction = true;
        points.push(construction);
        plate(&path, Unit::Millimeter, 10., points)?.close()?;
        refusal(
            &path,
            &[add(hole("through"))],
            "input",
            &format!(
                "Hole {} needs 1 to 1000 main sketch points, found {count}",
                id(7)
            ),
        );
    }
    Ok(())
}
#[test]
fn non_sketch_input_is_refused() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    base(&path)?.close()?;
    refusal(
        &path,
        &[add(FeatureAddition::Hole {
            sketch: id(5),
            diameter: number(6.),
            reversed: false,
            extent: HoleExtent::ThroughAll,
            head: HoleHead::Simple,
        })],
        "input",
        &format!("Hole {} requires a sketch, got {}", id(7), id(5)),
    );
    Ok(())
}

#[test]
fn unbuilt_plane_leaves_a_topology_failure_on_the_hole() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("plate.fcad");
    let mut doc = base(&path)?;
    let face = EntityReference::new(ReferenceMeaning {
        producer: id(3),
        kind: EntityKind::Face,
        selection: Selection::One,
        digest: ferritecad_types::ContentHash::of_bytes(b"absent planar support"),
    });
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(20),
            name: None,
            plane: DatumPlane::Face {
                result: id(3),
                face,
                offset_mm: number(0.),
            },
        },
        EditChange::AddSketch {
            object: id(21),
            name: None,
            sketch: Sketch {
                plane: id(20),
                curves: vec![centre(3, 10., 20.)?],
                constraints: vec![],
            },
        },
    ])?;
    doc.close()?;
    let result = edit(
        &path,
        &root.path().join("refused.fcad"),
        &[add(FeatureAddition::Hole {
            sketch: id(21),
            diameter: number(6.),
            reversed: false,
            extent: HoleExtent::ThroughAll,
            head: HoleHead::Simple,
        })],
        2,
    );
    assert_eq!(result["error"]["kind"], "topology", "{result}");
    let row = result["error"]["rebuild"]["failed"]
        .as_array()
        .expect("failed")
        .iter()
        .find(|r| r["id"] == id(7).to_string())
        .expect("Hole");
    assert_eq!(
        row["message"],
        format!(
            "unresolved topology reference: Hole {} sketch {} or its plane is not built",
            id(7),
            id(21)
        )
    );
    Ok(())
}

#[test]
fn failed_cut_must_leave_the_source_unchanged() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("plate.fcad");
    base(&path)?.close()?;
    refusal(
        &path,
        &[
            add(hole("through")),
            edit_slot(ExpressionSlot::HoleDiameter, 200.)?,
        ],
        "kernel",
        "cutting holes: the cut result is empty and contains no solid",
    );
    Ok(())
}

#[test]
fn builder_failure_identifies_the_operation() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("plate.fcad");
    base(&path)?.close()?;
    refusal(
        &path,
        &[
            add(hole("through")),
            edit_slot(ExpressionSlot::HoleDiameter, 1e-10)?,
        ],
        "kernel",
        "revolving a profile: Open CASCADE raised BRep_API: command not done",
    );
    Ok(())
}

#[test]
fn constrained_point_uses_solved_position_inside_stock() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[
        (ferritecad_occt::is_available(), "OCCT"),
        (cfg!(feature = "planegcs"), "PLANEGCS"),
    ]) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let from = dir.path().join("point.fcad");
    let point = centre(0, 80., 20.)?;
    let mut doc = plate(&from, Unit::Millimeter, 10., vec![point.clone()])?;
    doc.write_changes(&[EditChange::AddConstraint {
        sketch: id(6),
        constraint: SketchConstraint {
            id: ferritecad_types::StableEntityId::new(),
            rule: SketchConstraintRule::Fixed {
                point: SketchPointRef::new(point.id, SketchPointSelector::At),
                x: number(10.),
                y: number(20.),
            },
        },
    }])?;
    doc.close()?;
    let to = dir.path().join("cut.fcad");
    edit(&from, &to, &[add(hole("through"))], 0);
    volume(&to, 24000. - 90. * PI)
}

#[test]
fn bolt_circle_rule_drives_one_hole_and_keeps_copy_ids_on_resize() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[
        (ferritecad_occt::is_available(), "OCCT"),
        (ferritecad_sketch_solver::is_available(), "PlaneGCS"),
    ]) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let from = dir.path().join("plate.fcad");
    let to = dir.path().join("bolts.fcad");
    let resized = dir.path().join("four.fcad");
    plate(&from, Unit::Millimeter, 10., vec![])?.close()?;
    let constraint = ferritecad_types::StableEntityId::new();
    let pattern = SketchPattern::BoltCircle {
        center_point: None,
        center: Point2::new(30., 20.)?,
        diameter: number(26.),
        count: number(6.),
    };
    edit(
        &from,
        &to,
        &[
            EditChange::AddConstraint {
                sketch: id(6),
                constraint: SketchConstraint {
                    id: constraint,
                    rule: SketchConstraintRule::Pattern { pattern },
                },
            },
            add(hole("counterbore")),
        ],
        0,
    );
    assert_eq!(inspect(&to)["holes"][0]["points"], 6);
    volume(&to, 24000. - 6. * 175. * PI)?;
    edit(
        &to,
        &resized,
        &[
            EditChange::constant(id(6), ExpressionSlot::SketchCount { constraint }, 4.)?,
            EditChange::constant(id(6), ExpressionSlot::BoltDiameter { constraint }, 22.)?,
        ],
        0,
    );
    assert_eq!(inspect(&resized)["holes"][0]["points"], 4);
    volume(&resized, 24000. - 4. * 175. * PI)?;
    let ids = |p: &Path| -> Result<Vec<_>> {
        let doc = Document::open_read_only(p)?;
        let ObjectPayload::Sketch(s) = &doc.object(id(6))?.expect("centre sketch").payload else {
            return Err(ferritecad_types::CadError::input("expected a sketch"));
        };
        assert!(s.curves.is_empty());
        let points = s.hole_points().collect();
        doc.close()?;
        Ok(points)
    };
    assert_eq!(&ids(&to)?[..4], ids(&resized)?);
    Ok(())
}

#[test]
fn rectangular_sketch_pattern_cuts_twelve_circles_and_changes_step() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[
        (ferritecad_occt::is_available(), "OCCT"),
        (ferritecad_sketch_solver::is_available(), "PlaneGCS"),
    ]) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let from = dir.path().join("plate.fcad");
    let to = dir.path().join("array.fcad");
    let resized = dir.path().join("resized.fcad");
    let mut circle = centre(1, 8., 8.)?;
    circle.geometry = SketchGeometry::Circle {
        center: Point2::new(8., 8.)?,
        radius: 2.,
    };
    let constraint = ferritecad_types::StableEntityId::new();
    let pattern = SketchPattern::Rectangular {
        sources: vec![circle.id],
        columns: number(4.),
        rows: number(3.),
        x_step: number(12.7),
        y_step: number(10.),
    };
    plate(&from, Unit::Inch, 0., vec![circle])?.close()?;
    edit(
        &from,
        &to,
        &[
            EditChange::AddConstraint {
                sketch: id(6),
                constraint: SketchConstraint {
                    id: constraint,
                    rule: SketchConstraintRule::Pattern { pattern },
                },
            },
            add(ferritecad_fixtures::result_sets::extrusion(
                id(6),
                SolidOperation::Cut,
                10.,
            )?),
        ],
        0,
    );
    volume(&to, 24000. - 12. * 40. * PI)?;
    edit(
        &to,
        &resized,
        &[
            EditChange::constant(id(6), ExpressionSlot::SketchRows { constraint }, 2.)?,
            EditChange::constant(id(6), ExpressionSlot::SketchStepX { constraint }, 14.)?,
        ],
        0,
    );
    volume(&resized, 24000. - 8. * 40. * PI)
}

#[test]
fn circular_sketch_pattern_repeats_the_solved_point_and_edits_angle() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[
        (ferritecad_occt::is_available(), "OCCT"),
        (cfg!(feature = "planegcs"), "PLANEGCS"),
    ]) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let from = dir.path().join("plate.fcad");
    let to = dir.path().join("array.fcad");
    let resized = dir.path().join("resized.fcad");
    let seed = centre(1, 90., 80.)?;
    let constraint = ferritecad_types::StableEntityId::new();
    let pattern = SketchPattern::Circular {
        center_point: None,
        sources: vec![seed.id],
        center: Point2::new(30., 20.)?,
        count: number(4.),
        step: Some(number(PI / 2.)),
    };
    plate(&from, Unit::Millimeter, 10., vec![seed.clone()])?.close()?;
    edit(
        &from,
        &to,
        &[
            EditChange::AddConstraint {
                sketch: id(6),
                constraint: SketchConstraint {
                    id: constraint,
                    rule: SketchConstraintRule::Pattern { pattern },
                },
            },
            EditChange::AddConstraint {
                sketch: id(6),
                constraint: SketchConstraint {
                    id: ferritecad_types::StableEntityId::new(),
                    rule: SketchConstraintRule::Fixed {
                        point: SketchPointRef::new(seed.id, SketchPointSelector::At),
                        x: number(42.),
                        y: number(20.),
                    },
                },
            },
            add(hole("through")),
        ],
        0,
    );
    volume(&to, 24000. - 4. * 90. * PI)?;
    edit(
        &to,
        &resized,
        &[
            EditChange::constant(id(6), ExpressionSlot::SketchCount { constraint }, 5.)?,
            EditChange::constant(
                id(6),
                ExpressionSlot::SketchStepAngle { constraint },
                PI / 3.,
            )?,
        ],
        0,
    );
    volume(&resized, 24000. - 5. * 90. * PI)
}

#[test]
fn bolt_circle_uses_the_solved_center_after_a_cli_edit() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[
        (ferritecad_occt::is_available(), "OCCT"),
        (cfg!(feature = "planegcs"), "PLANEGCS"),
    ]) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let from = dir.path().join("plate.fcad");
    let to = dir.path().join("bolts.fcad");
    let mut pivot = centre(1, 90., 80.)?;
    pivot.construction = true;
    let point = SketchPointRef::new(pivot.id, SketchPointSelector::At);
    plate(&from, Unit::Millimeter, 10., vec![pivot])?.close()?;
    // Neither the saved point nor the numeric fallback is on the plate.
    let pattern = SketchPattern::BoltCircle {
        center: Point2::new(90., 80.)?,
        center_point: Some(point),
        diameter: number(26.),
        count: number(4.),
    };
    let rule = |rule| EditChange::AddConstraint {
        sketch: id(6),
        constraint: SketchConstraint {
            id: ferritecad_types::StableEntityId::new(),
            rule,
        },
    };
    edit(
        &from,
        &to,
        &[
            rule(SketchConstraintRule::Pattern { pattern }),
            rule(SketchConstraintRule::Fixed {
                point,
                x: number(30.),
                y: number(20.),
            }),
            add(hole("through")),
        ],
        0,
    );
    let facts = inspect(&to);
    assert_eq!(facts["holes"][0]["points"], 4);
    let pivot = &facts["sketches"][1]["constraints"][0]["rule"]["pattern"]["center_point"];
    assert_eq!(pivot["curve_id"], point.curve.to_string(), "{pivot}");
    volume(&to, 24000. - 4. * 90. * PI)
}

#[test]
fn screw_hole_resize_and_custom_override() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let [base_path, a, b, c, d] =
        ["base", "a", "b", "c", "d"].map(|s| dir.path().join(format!("{s}.fcad")));
    base(&base_path)?.close()?;
    edit(
        &base_path,
        &a,
        &[add(FeatureAddition::ScrewHole {
            sketch: id(6),
            reversed: false,
            extent: HoleExtent::ThroughAll,
            screw: Screw::Clearance {
                size: 5.,
                fit: Fit::Normal,
            },
            recess: Recess::Counterbore,
        })],
        0,
    );
    let facts = inspect(&a);
    let row = &facts["holes"][0];
    assert_eq!(row["screw"]["fit"], "normal");
    assert_eq!(row["diameter"]["value"], 5.5);
    assert_eq!(row["head"]["diameter"]["value"], 10.);
    let resize = |size, pitch| EditChange::SetHoleScrew {
        object: id(7),
        screw: Some(Screw::Tapped { size, pitch }),
        recess: Recess::Simple,
    };
    edit(&a, &b, &[resize(5., 0.8)], 0);
    volume(&b, 24000. - PI * 2.1 * 2.1 * 10.)?;
    edit(&b, &c, &[resize(6., 0.75)], 0);
    let facts = inspect(&c);
    assert_eq!(facts["holes"][0]["screw"]["pitch"], 0.75);
    assert_eq!(facts["holes"][0]["diameter"]["value"], 5.2);
    edit(&c, &d, &[edit_slot(ExpressionSlot::HoleDiameter, 5.3)?], 0);
    assert!(inspect(&d)["holes"][0].get("screw").is_none());
    Ok(())
}
