// SPDX-License-Identifier: MIT
use super::{hole_model::*, *};
use crate::{
    feature_parity::{cli, compare, native},
    sessions::tests::tabs::{Drawn, Window},
    sketch_mode::tests::{
        widgets::{Ui, text},
        window::{apply, click, enter, finish, open, start_new, version},
    },
};
use ferritecad_document::Expression;
use ferritecad_document::Point2;
use ferritecad_document::{Document, SketchGeometry};
use ferritecad_jobs::SaveTarget;
use ferritecad_types::Unit;
use ferritecad_ui::ModelEdit;

fn select(w: &mut Window, sketch: ObjectId) {
    let source = w.scene.edit_source.as_ref().expect("document");
    crate::commands::select_row(
        source,
        w.tabs.model_navigation(w.sessions.tab()),
        (sketch, None, None),
    );
}

fn request(w: &mut Window, ui: &mut Ui, label: &str) -> EditRequest {
    ui.press(w, label, true);
    w.creates
        .sketch
        .take_model_request()
        .expect("one transaction")
}

fn stock(w: &mut Window, ten: bool) -> Result<ObjectId> {
    assert!(w.begin_new());
    w.creates.form().expect("New").content = ferritecad_ui::NewContent::SamplePlate;
    let content = w
        .answer_new(ferritecad_ui::NewChoice::Create)
        .expect("plate");
    w.create_from_new(content, Ok(()))?;
    let mut ui = Ui::new(w);
    start_new(w, &mut ui);
    ui.press(w, "Auto", false);
    ui.press(w, "1 mm", false);
    ui.press(w, "Point", false);
    if ten {
        for y in [10., 30.] {
            for x in [10., 20., 30., 40., 50.] {
                click(w, Point2::new(x, y)?, false);
            }
        }
    } else {
        click(w, Point2::new(10., 20.)?, false);
    }
    ui.press(w, "Construction", false);
    click(w, Point2::new(35., 16.)?, false);
    let drawing = finish(w, &mut ui);
    assert!(apply(w, drawing), "{}", w.sessions.status);
    let source = w.scene.edit_source.as_ref().expect("plate");
    let drawing = source
        .objects
        .iter()
        .find(|o| centres(o) > 0)
        .expect("point sketch");
    let ObjectPayload::Sketch(s) = &drawing.payload else {
        unreachable!()
    };
    assert_eq!(s.curves.len(), if ten { 11 } else { 2 });
    assert!(s.curves.last().expect("construction").construction);
    if !ten {
        assert_eq!(
            s.curves[0].geometry,
            SketchGeometry::Point {
                at: Point2::new(10., 20.)?
            }
        );
    }
    Ok(drawing.id)
}

#[test]
fn native_window_plate_and_points_match_cold_cli_profiles() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for (case, faces, volume) in [
        ("drill", 8, 23756.816395),
        ("flat", 8, 23773.805329),
        ("through", 7, 23717.256661),
        ("counterbore", 9, 23450.221286),
        ("countersink", 8, 23604.159326),
        ("ten", 16, 21172.566612),
    ] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("stock.fcad");
        let mut w = Window::new(Drawn::Native, None);
        let sketch = stock(&mut w, case == "ten")?;
        assert!(w.save(SaveTarget::As(path.clone())).published);
        select(&mut w, sketch);
        let mut ui = Ui::new(&mut w);
        assert_eq!(ui.press(&mut w, "Hole…", false).tool_refusal, None);
        let labels = text(&ui.settle(&mut w));
        let count = if case == "ten" { "10 holes" } else { "1 hole" };
        assert!(labels.iter().any(|s| s == count), "{labels:?}");
        assert!(
            !labels
                .iter()
                .any(|s| matches!(s.as_str(), "Depth (mm)" | "Drill" | "Head diameter (mm)"))
        );
        // A plate drawn on XY extends along +Z. Drill from the bottom.
        ui.press(&mut w, "Flip direction", false);
        match case {
            "flat" | "drill" => {
                ui.press(&mut w, "Blind", false);
                if case == "drill" {
                    ui.press(&mut w, "Drill", false);
                }
            }
            "counterbore" => {
                ui.press(&mut w, "Counterbore", false);
            }
            "countersink" => {
                ui.press(&mut w, "Countersink", false);
                ui.type_value(&mut w, "11", "12");
            }
            _ => {}
        }
        let req = request(&mut w, &mut ui, "Apply");
        let [EditChange::AddFeature { object, body, .. }] = req.changes[..] else {
            panic!("one Hole")
        };
        let mut feature = hole(case);
        let FeatureAddition::Hole {
            sketch: drawing,
            reversed,
            ..
        } = &mut feature
        else {
            unreachable!()
        };
        *drawing = sketch;
        *reversed = true;
        let expected = EditChange::AddFeature {
            object,
            body,
            name: Some("Hole 1".into()),
            feature,
        };
        assert!(apply(&mut w, req), "{}", w.sessions.status);
        compare(&mut w, &path, &[expected], object, faces, volume)?;
    }
    Ok(())
}

fn blank(path: &Path) -> Result<Document> {
    plate(path, Unit::Millimeter, 10., vec![centre(0, 10., 20.)?])
}

#[test]
fn native_sketch_requires_a_main_point_and_a_solid() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("stock.fcad");
    let mut auxiliary = centre(0, 10., 20.)?;
    auxiliary.construction = true;
    plate(&path, Unit::Millimeter, 10., vec![auxiliary])?.close()?;
    let mut w = open(&path, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    for sketch in [id(4), id(6)] {
        select(&mut w, sketch);
        assert_eq!(ui.press(&mut w, "Hole…", false).tool_refusal, None);
        assert!(!w.creates.sketch.holes.active() && w.creates.sketch.target.is_some());
        let words = text(&ui.settle(&mut w));
        assert!(words.contains(&"Click a sketch with hole centres.".to_owned()));
        // An unsuitable preselection starts the chooser. Picking it there
        // must explain the failure and leave the dimension form closed.
        let editor = &mut w.creates.sketch;
        editor
            .target
            .as_mut()
            .expect("choose a sketch")
            .drawing(Some(sketch));
        let labels = text(&ui.settle(&mut w));
        assert!(
            labels
                .iter()
                .any(|s| s == "Select a sketch with a non-construction point."),
            "{labels:?}"
        );
        assert!(w.creates.sketch.target.is_some() && !w.creates.sketch.holes.active());
        ui.press(&mut w, "Cancel", true);
        assert!(!w.creates.sketch.active());
    }
    Ok(())
}

#[test]
fn native_saved_drill_keeps_bytes_and_ignores_hidden_inputs() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("saved.fcad");
    let mut doc = blank(&path)?;
    doc.write_changes(&[add(hole("drill"))])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let current = w.sessions.export_path().expect("session");
    let before = std::fs::read(&current)?;
    let v = version(&w);
    w.open_from_tree(id(7), ModelEdit::EditHole);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Apply", true);
    assert!(w.creates.sketch.take_model_request().is_none());
    assert_eq!(version(&w), v);
    assert_eq!(std::fs::read(current)?, before);
    ui.type_value(&mut w, "118", "bad");
    ui.type_value(&mut w, "8", "9");
    ui.press(&mut w, "Through all", false);
    ui.press(&mut w, "Counterbore", false);
    ui.type_value(&mut w, "4", "invalid");
    ui.press(&mut w, "Simple", false);
    let req = request(&mut w, &mut ui, "Apply");
    let expected = EditChange::SetHoleExtent {
        object: id(7),
        extent: HoleExtent::ThroughAll,
    };
    assert_eq!(req.changes, std::slice::from_ref(&expected));
    assert!(apply(&mut w, req));
    compare(&mut w, &path, &[expected], id(7), 7, 23717.256661)
}

#[test]
fn native_repair_failed_hole_by_reversing() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("broken.fcad");
    let mut doc = plate(&path, Unit::Millimeter, 0., vec![centre(0, 10., 20.)?])?;
    doc.write_changes(&[add(hole("through"))])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    enter(&mut w, id(7), ModelEdit::EditHole);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Flip direction", false);
    let req = request(&mut w, &mut ui, "Apply");
    let expected = EditChange::SetHoleDirection {
        object: id(7),
        reversed: true,
    };
    assert_eq!(req.changes, std::slice::from_ref(&expected));
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    compare(&mut w, &path, &[expected], id(7), 7, 23717.256661)
}

#[test]
fn native_narrow_bore_shows_cli_refusal_and_can_be_corrected() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("saved.fcad");
    let mut doc = blank(&path)?;
    doc.write_changes(&[add(hole("counterbore"))])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let old = version(&w);
    enter(&mut w, id(7), ModelEdit::EditHole);
    let mut ui = Ui::new(&mut w);
    ui.type_value(&mut w, "11", "5");
    let req = request(&mut w, &mut ui, "Apply");
    let peer = cli(
        &path,
        &dir.path().join("refused.fcad"),
        &[EditChange::constant(
            id(7),
            ExpressionSlot::HoleHeadDiameter,
            5.,
        )?],
        2,
    )?;
    assert!(!apply(&mut w, req));
    let reason = "invalid input: hole head diameter must exceed the bore diameter";
    assert_eq!(
        peer["error"]["message"],
        format!("Hole {}: {reason}", id(7))
    );
    let shown = format!("Could not apply the change: Hole: {reason}");
    assert_eq!(w.sessions.status, shown);
    assert!(text(&ui.settle(&mut w)).contains(&shown));
    assert_eq!(version(&w), old);
    ui.type_value(&mut w, "5", "12");
    ui.press(&mut w, "Countersink", false);
    assert!(!text(&ui.settle(&mut w)).contains(&shown));
    let req = request(&mut w, &mut ui, "Apply");
    let expected = [
        EditChange::SetHoleHead {
            object: id(7),
            head: HoleHead::Countersink {
                diameter: number(12.),
                angle: number(90f64.to_radians()),
            },
        },
        EditChange::constant(id(7), ExpressionSlot::HoleHeadDiameter, 12.)?,
    ];
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    compare(&mut w, &path, &expected, id(7), 8, 23604.159326)
}

#[test]
fn native_multiple_bodies_require_a_choice_and_longest_profile_fits() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("two.fcad");
    let mut doc = blank(&path)?;
    doc.write_changes(&[EditChange::AddBody {
        object: id(8),
        name: Some("Second".into()),
        feature_object: id(9),
        feature_name: None,
        feature: ferritecad_fixtures::result_sets::extrusion(
            id(4),
            ferritecad_document::SolidOperation::NewBody,
            10.,
        )?,
    }])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let mut unbuilt = w.scene.edit_source.as_ref().expect("plate").clone();
    for row in &mut unbuilt.model_tree.rows {
        row.solid_count = None;
    }
    let drawing = unbuilt
        .objects
        .iter()
        .find(|o| o.id == id(6))
        .expect("centres");
    assert_eq!(
        available(&unbuilt, drawing),
        Err("Hole needs a body with a built solid.".into())
    );
    select(&mut w, id(6));
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Hole…", false);
    ui.press(&mut w, "Apply", true);
    assert!(w.creates.sketch.take_model_request().is_none());
    ui.press(&mut w, "Choose body…", true);
    ui.press(&mut w, "Second", true);
    for label in ["Blind", "Drill", "Counterbore"] {
        ui.press(&mut w, label, false);
    }
    let frame = ui.settle(&mut w);
    for label in ["118", "Head depth (mm)", "Apply", "Cancel"] {
        let r = crate::sketch_mode::tests::widgets::rect(&frame, label, true);
        assert!(r.bottom() < 768. && r.right() < 988., "{label}: {r:?}");
    }
    let req = request(&mut w, &mut ui, "Apply");
    assert!(matches!(&req.changes[..],[EditChange::AddFeature{body,..}] if *body==id(8)));
    Ok(())
}

#[test]
fn native_tip_switch_keeps_formula_and_cancel_discards_profile() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("formula.fcad");
    let mut doc = blank(&path)?;
    let depth = Expression::new("4 mm + 4 mm", 8.)?;
    let mut feature = hole("flat");
    let FeatureAddition::Hole { extent, .. } = &mut feature else {
        unreachable!()
    };
    *extent = HoleExtent::Blind {
        depth: depth.clone(),
        tip: HoleTip::Flat,
    };
    doc.write_changes(&[add(feature)])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let old = version(&w);
    enter(&mut w, id(7), ModelEdit::EditHole);
    let mut ui = Ui::new(&mut w);
    assert!(text(&ui.settle(&mut w)).iter().any(|s| s == "4 mm + 4 mm"));
    ui.press(&mut w, "Through all", false);
    ui.press(&mut w, "Cancel", true);
    assert!(!w.creates.sketch.active());
    assert!(w.creates.sketch.take_model_request().is_none());
    assert_eq!(version(&w), old);
    enter(&mut w, id(7), ModelEdit::EditHole);
    ui.type_value(&mut w, "6", "6.000");
    ui.press(&mut w, "Drill", false);
    let req = request(&mut w, &mut ui, "Apply");
    let expected = EditChange::SetHoleExtent {
        object: id(7),
        extent: HoleExtent::Blind {
            depth,
            tip: HoleTip::Drill {
                angle: number(118f64.to_radians()),
            },
        },
    };
    assert_eq!(req.changes, std::slice::from_ref(&expected));
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    compare(&mut w, &path, &[expected], id(7), 8, 23756.816395)
}

#[test]
fn preview_hole_cancel() -> ferritecad_types::Result<()> {
    if !crate::feature_parity::native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("stock.fcad");
    let mut w = Window::new(Drawn::Native, None);
    let sketch = stock(&mut w, false)?;
    assert!(w.save(SaveTarget::As(path)).published);
    select(&mut w, sketch);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Hole…", false);
    ui.press(&mut w, "Flip direction", false);
    ui.type_value(&mut w, "6", "8");
    crate::sessions::preview::tests::cancel_changed(&mut w, &mut ui);
    Ok(())
}

#[test]
fn inch_drill_reopens_in_inches_and_matches_an_explicit_cli_edit() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("inch.fcad");
    let mut doc = plate(&path, Unit::Inch, 10., vec![centre(0, 10., 20.)?])?;
    doc.write_changes(&[add(hole("drill"))])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    enter(&mut w, id(7), ModelEdit::EditHole);
    let form = w.creates.sketch.holes.form.as_mut().expect("drill");
    assert_eq!(form.diameter.text, (6f64 / 25.4).to_string());
    assert_eq!(form.depth.text, (8f64 / 25.4).to_string());
    assert_eq!(form.tip_angle.text, "118");
    assert!(form.changes()?.is_empty());
    form.diameter.text = "1/4 in".into();
    form.depth.text = "0,25".into();
    let mut ui = Ui::new(&mut w);
    let req = request(&mut w, &mut ui, "Apply");
    let expected = [
        EditChange::constant(id(7), ExpressionSlot::HoleDiameter, 6.35)?,
        EditChange::constant(id(7), ExpressionSlot::HoleDepth, 6.35)?,
    ];
    assert_eq!(req.changes, expected);
    assert!(apply(&mut w, req));
    crate::feature_parity::compare_shapes(&mut w, &path, &expected, id(7), 8, |v| {
        assert!(v < 24000.)
    })
}

#[test]
fn native_screw_hole_one_resize_one_undo() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("stock.fcad");
    blank(&path)?.close()?;
    let mut w = open(&path, Drawn::Native);
    select(&mut w, id(6));
    let mut ui = Ui::new(&mut w);
    for label in ["Hole…", "Custom", "Clearance for M5", "Counterbore"] {
        ui.press(&mut w, label, false);
    }
    let req = request(&mut w, &mut ui, "Apply");
    let [EditChange::AddFeature { object, .. }] = req.changes[..] else {
        panic!("one feature")
    };
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    let check = |w: &Window, size: &str| {
        let source = w.scene.edit_source.as_ref().expect("model");
        let row = source
            .model_tree
            .rows
            .iter()
            .find(|r| r.id.0 == object)
            .expect("hole");
        assert!(
            row.name.contains(&format!("M{size}, normal")),
            "{}",
            row.name
        );
    };
    check(&w, "5");
    w.open_from_tree(object, ModelEdit::EditHole);
    ui.press(&mut w, "M5", true);
    ui.press(&mut w, "M6", true);
    let req = request(&mut w, &mut ui, "Apply");
    assert!(matches!(req.changes[..], [EditChange::SetHoleScrew { .. }]));
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    check(&w, "6");
    w.step(true);
    check(&w, "5");
    w.open_from_tree(object, ModelEdit::EditHole);
    ui.type_value(&mut w, "5.5", "5.6");
    assert!(text(&ui.settle(&mut w)).iter().any(|s| s == "Custom"));
    Ok(())
}

#[test]
fn tab_skips_the_extent_choices_and_replaces_the_blind_depth() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut w = Window::new(Drawn::Native, None);
    let sketch = stock(&mut w, false)?;
    select(&mut w, sketch);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Hole…", false);
    ui.press(&mut w, "Blind", true);
    ui.press(&mut w, "6", true);
    ui.key(&mut w, egui::Key::Tab);
    ui.settle(&mut w);
    ui.frame(&mut w, vec![egui::Event::Text("12".into())]);
    assert_eq!(
        w.creates
            .sketch
            .holes
            .form
            .as_ref()
            .expect("hole")
            .depth
            .text,
        "12"
    );
    Ok(())
}

#[test]
fn preview_drill_updates_both_rims_then_finishes_the_last_request() -> Result<()> {
    use crate::sessions::preview::{Request, interim};
    use ferritecad_viewport::{RenderSnapshot, VERTEX_FLOATS};
    use std::time::{Duration, Instant};

    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("array.fcad");
    let points = (0..16)
        .map(|i| centre(i, 10. + 10. * (i % 4) as f64, 5. + 10. * (i / 4) as f64))
        .collect::<Result<_>>()?;
    let mut doc = plate(&path, Unit::Millimeter, 10., points)?;
    doc.write_changes(&[add(hole("through"))])?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let accepted = w.picture(&path)?;
    let before = &accepted.snapshot;
    let original = version(&w);
    let change = |d| Request {
        expected: original,
        changes: vec![
            EditChange::constant(id(7), ExpressionSlot::HoleDiameter, d).expect("diameter"),
        ],
    };
    let check = |picture: &RenderSnapshot, radius: f32| {
        let mesh = &picture.meshes()[0];
        let mut rims = [0; 2];
        for p in mesh.vertices().as_chunks::<VERTEX_FLOATS>().0 {
            let d = (p[0] - 10.).hypot(p[1] - 5.);
            if d < 4.5 {
                assert!((d - radius).abs() < 1e-4, "rim at {d}, expected {radius}");
                rims[usize::from(p[2] > 5.)] += 1;
            }
        }
        assert!(rims.into_iter().all(|n| n > 8));
        assert_eq!(picture.face_count(), before.face_count());
        assert_eq!(picture.edge_count(), before.edge_count());
    };
    check(before, 3.);
    let start = Instant::now();
    for (i, d) in [5., 7.].into_iter().enumerate() {
        let now = start + Duration::from_millis(10 * i as u64);
        let due = w
            .sessions
            .preview(Some(change(d)), now, |_, _| panic!("early"))
            .expect("timer");
        let pending = w.sessions.take_interim().expect("first frame");
        let quick = interim::picture(&w.scene, before, pending).expect("terminal drilled wall");
        check(&quick, d as f32 / 2.);
        assert!(
            quick
                .definition(before.pick_of(0).expect("plate"))
                .is_none()
        );
        assert!(w.sessions.take_interim().is_none());
        assert!(w.sessions.shown_preview().is_none());
        assert_eq!(version(&w), original);
        if i == 1 {
            let (tx, rx) = std::sync::mpsc::channel();
            w.sessions.preview(Some(change(d)), due, move |a, r| {
                tx.send((a, r)).expect("receiver")
            });
            let (address, result) = rx
                .recv_timeout(Duration::from_secs(10))
                .expect("refine after stopping");
            let exact = w
                .sessions
                .finish_preview(address, result, |s| Ok(s.snapshot.clone()))
                .expect("exact candidate");
            check(&exact, 3.5);
            assert_eq!(w.sessions.shown_preview(), Some(&change(d)));
        }
    }
    w.sessions.cancel_preview();
    check(before, 3.);
    assert!(!w.sessions.dirty());
    assert!(interim::picture(&w.scene, before, &change(12.)).is_none());
    // Reusing exactly the same chords for 7 mm would violate a finer
    // tolerance. Consult the accepted definition, even during a preview.
    w.scene.catalogue[0].view_params =
        ferritecad_kernel::TessellationParams::new(0.001, 0.2, false)?;
    assert!(interim::picture(&w.scene, before, &change(7.)).is_none());
    Ok(())
}
