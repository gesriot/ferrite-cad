// SPDX-License-Identifier: MIT
use super::*;
use crate::sweeps::helix_model::{base, id, model, section, sweep};
use ferritecad_document::{ExpressionSlot, ExpressionSlot::HelixPitch, ExpressionSlot::HelixTurns};
use ferritecad_kernel::{GeometryKernel, NamingOperation, OperationContext, SubShapeKind};
use ferritecad_topology::generative::{cap_root, generated};
use ferritecad_types::{Result, Unit};
use std::{collections::BTreeSet, f64::consts::PI};

fn new_helix(path: &Path, case: &str) -> Result<(Window, Ui)> {
    base(path, Unit::Millimeter, case, section(case)?)?.close()?;
    let mut w = open(path, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    w.tabs.model_navigation(w.sessions.tab()).selected = Some((id(10), None, None));
    ui.press(&mut w, "Profiles", false);
    assert_eq!(ui.press(&mut w, "Helix…", false).tool_refusal, None);
    Ok((w, ui))
}

fn accepted(
    w: &mut Window,
    change: EditRequest,
    feature: ObjectId,
    faces: u64,
    volume: f64,
) -> Result<()> {
    let root = tempfile::tempdir()?;
    let source = root.path().join("before.fcad");
    std::fs::copy(&change.source, &source)?;
    let expected = change.changes.clone();
    assert!(apply(w, change), "{}", w.sessions.status);
    crate::feature_parity::compare_shapes(w, &source, &expected, feature, faces, |actual| {
        // Integrating helical faces is approximate even for the analytic square and groove.
        assert!(
            (actual - volume).abs() <= volume * 1e-7,
            "{actual} vs {volume}"
        );
    })
}

#[test]
fn native_helix_square_one_and_two_and_a_half_turns() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let (mut w, mut ui) = new_helix(&dir.path().join("coil.fcad"), "one")?;
    let req = request(&mut w, &mut ui);
    let coil = feature_id(&req);
    assert_eq!(feature(&req.changes[0]), feature(&sweep("one")?));
    accepted(&mut w, req, coil, 6, 80. * PI)?;
    w.open_from_tree(coil, ModelEdit::EditHelix);
    untouched(&mut w, &mut ui);
    ui.type_value(&mut w, "5", "5.000");
    untouched(&mut w, &mut ui);
    ui.type_value(&mut w, "1", "2.5");
    let req = request(&mut w, &mut ui);
    assert_eq!(req.changes, [EditChange::constant(coil, HelixTurns, 2.5)?]);
    accepted(&mut w, req, coil, 14, 200. * PI)
}

fn cap_corners(w: &Window, side: f64, travel: f64) -> Result<()> {
    let doc = Document::open_read_only(w.sessions.export_path().expect("published"))?;
    let mut k = ferritecad_occt::OcctKernel::new()?;
    let built = ferritecad_eval::rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let n = &built.topology().features[&id(7)];
    let cap = n.resolve(generated(
        id(7),
        NamingOperation::Helix,
        cap_root(id(7), true, Some(id(11))),
        SubShapeKind::Face,
    ))?;
    let mut corners = BTreeSet::new();
    for vertex in n.topology.entities(SubShapeKind::Vertex) {
        if n.topology.adjacent_faces[&vertex].contains(&cap) {
            let p = k.vertex_point(vertex)?;
            assert!(p.x.abs() < 1e-6);
            let radial = side * p.y - 10.;
            let axial = p.z - travel * 1.25 - 1.;
            assert!((radial.abs() - 1.).abs() < 1e-6);
            assert!((axial.abs() - 1.).abs() < 1e-6);
            assert!(corners.insert((radial > 0., axial > 0.)));
        }
    }
    assert_eq!(corners.len(), 4);
    built.release_all(&mut k);
    Ok(())
}

#[test]
fn native_quarter_turn_directions_reach_the_saved_helix_and_end_cap() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    for (left, reverse, side, travel) in [
        (false, false, 1., 1.),
        (true, false, -1., 1.),
        (false, true, -1., -1.),
        (true, true, 1., -1.),
    ] {
        let source = dir.path().join(format!("{left}-{reverse}.fcad"));
        model(&source, "one")?.close()?;
        let mut w = open(&source, Drawn::Native);
        enter(&mut w, id(7), ModelEdit::EditHelix);
        let mut ui = Ui::new(&mut w);
        ui.type_value(&mut w, "1", "0.25");
        let mut expected = vec![EditChange::constant(id(7), HelixTurns, 0.25)?];
        if left {
            ui.press(&mut w, "Left-handed", false);
            expected.push(EditChange::SetHelixHandedness {
                object: id(7),
                left_handed: true,
            });
        }
        if reverse {
            ui.press(&mut w, "Reverse", false);
            expected.push(EditChange::SetReversed {
                object: id(7),
                reversed: true,
            });
        }
        let req = request(&mut w, &mut ui);
        assert_eq!(req.changes, expected);
        accepted(&mut w, req, id(7), 6, 20. * PI)?;
        cap_corners(&w, side, travel)?;
    }
    Ok(())
}

#[test]
fn native_helix_cut_follows_the_cylinder_in_the_chosen_body() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let (mut w, mut ui) = new_helix(&dir.path().join("shaft.fcad"), "cut")?;
    ui.press(&mut w, "Cut", true);
    ui.type_value(&mut w, "1", "2");
    let req = request(&mut w, &mut ui);
    let [EditChange::AddFeature { object, body, .. }] = req.changes[..] else {
        panic!("one groove")
    };
    assert_eq!(body, id(2));
    assert_eq!(feature(&req.changes[0]), feature(&sweep("cut")?));
    let cylinder = PI * 12. * 12. * 20.;
    let removed = 2. * PI * 2. * 11.5 * 2.;
    accepted(&mut w, req, object, 13, cylinder - removed)
}

#[test]
fn native_helix_pitch_and_crossing_axis_refuse_and_saved_failure_opens_for_repair() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("profile.fcad");
    let (mut w, mut ui) = new_helix(&source, "one")?;
    ui.type_value(&mut w, "5", "1.5");
    let bad = request(&mut w, &mut ui);
    let failed = feature_id(&bad);
    let broken = dir.path().join("broken.fcad");
    std::fs::copy(&source, &broken)?;
    let mut doc = Document::open(&broken)?;
    doc.write_changes(&bad.changes)?;
    doc.close()?;
    refused(&mut w, &mut ui, bad);

    let mut w = open(&broken, Drawn::Native);
    enter(&mut w, failed, ModelEdit::EditHelix);
    let mut ui = Ui::new(&mut w);
    ui.type_value(&mut w, "1.5", "5");
    let fixed = request(&mut w, &mut ui);
    assert_eq!(
        fixed.changes,
        [EditChange::constant(failed, HelixPitch, 5.)?]
    );
    accepted(&mut w, fixed, failed, 6, 80. * PI)?;

    // Crossing an axis must introduce a new failure. Editing an already failed
    // feature can legitimately leave it failed, just as it can in the CLI.
    let path = dir.path().join("crossing.fcad");
    let profile = ferritecad_fixtures::result_sets::rectangle(id(11), [9., -1.], [11., 1.])?;
    let mut doc = base(&path, Unit::Millimeter, "one", profile)?;
    doc.write_changes(&[sweep("one")?])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    enter(&mut w, id(7), ModelEdit::EditHelix);
    let mut ui = Ui::new(&mut w);
    choose(&mut ui, &mut w, "Sketch Y", "Sketch X");
    let bad = request(&mut w, &mut ui);
    assert_eq!(
        bad.changes,
        [EditChange::SetHelixAxis {
            object: id(7),
            axis: RevolveAxis::SketchX,
        }]
    );
    refused(&mut w, &mut ui, bad);
    choose(&mut ui, &mut w, "Sketch X", "Sketch Y");
    untouched(&mut w, &mut ui);
    Ok(())
}

#[test]
fn native_helix_formula_dimensions_stay_intact_on_a_handedness_edit() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("formula.fcad");
    let mut doc = model(&path, "one")?;
    let set = |slot: ExpressionSlot, source, value| -> Result<_> {
        Ok(EditChange::SetExpression {
            object: id(7),
            slot,
            expression: Expression::new(source, value)?,
        })
    };
    doc.write_changes(&[
        set(HelixPitch, "2 mm + 3 mm", 5.)?,
        set(HelixTurns, "3 - 2", 1.)?,
    ])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    enter(&mut w, id(7), ModelEdit::EditHelix);
    let mut ui = Ui::new(&mut w);
    let labels = text(&ui.settle(&mut w));
    for message in [
        "Pitch (mm) is the expression '2 mm + 3 mm'; change it in Parameters.",
        "Turns is the expression '3 - 2'; change it in Parameters.",
    ] {
        assert!(labels.iter().any(|l| l == message));
    }
    untouched(&mut w, &mut ui);
    ui.press(&mut w, "Left-handed", false);
    let change = request(&mut w, &mut ui);
    assert_eq!(
        change.changes,
        [EditChange::SetHelixHandedness {
            object: id(7),
            left_handed: true
        },]
    );
    accepted(&mut w, change, id(7), 6, 80. * PI)
}

#[test]
fn native_helix_uses_a_construction_line_and_keeps_both_flags_on_an_axis_edit() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("axis.fcad");
    let mut profile = section("one")?;
    let mut axis = line([2., 0.], [2., 4.]);
    axis.construction = true;
    let line_axis = RevolveAxis::Line(axis.id);
    profile.curves.push(axis);
    base(&path, Unit::Millimeter, "one", profile)?.close()?;
    let mut w = open(&path, Drawn::Native);
    enter(&mut w, id(10), ModelEdit::Helix);
    let mut ui = Ui::new(&mut w);
    let label = "Line 5: (2, 0) → (2, 4) mm";
    choose(&mut ui, &mut w, "Sketch Y", label);
    ui.press(&mut w, "Left-handed", false);
    ui.press(&mut w, "Reverse", false);
    let req = request(&mut w, &mut ui);
    let coil = feature_id(&req);
    assert_eq!(
        feature(&req.changes[0]),
        &FeatureAddition::Helix {
            profile: id(10),
            axis: line_axis,
            pitch: Expression::constant(5.)?,
            turns: Expression::constant(1.)?,
            left_handed: true,
            reversed: true,
            operation: SolidOperation::NewBody,
        }
    );
    accepted(&mut w, req, coil, 6, 64. * PI)?;
    enter(&mut w, coil, ModelEdit::EditHelix);
    choose(&mut ui, &mut w, label, "Sketch Y");
    let edit = request(&mut w, &mut ui);
    assert_eq!(
        edit.changes,
        [EditChange::SetHelixAxis {
            object: coil,
            axis: RevolveAxis::SketchY,
        }]
    );
    accepted(&mut w, edit, coil, 6, 80. * PI)
}

#[test]
fn preview_helix_cancel() -> ferritecad_types::Result<()> {
    if native() {
        let dir = tempfile::tempdir()?;
        let (mut w, mut ui) = new_helix(&dir.path().join("coil.fcad"), "one")?;
        ui.type_value(&mut w, "1", "2.5");
        crate::sessions::preview::tests::cancel_changed(&mut w, &mut ui);
    }
    Ok(())
}
