// SPDX-License-Identifier: MIT
use super::{direct::*, pick, request};
use crate::{
    feature_parity::compare,
    sessions::tests::tabs::{Drawn, Window},
    sketch_mode::tests::{
        widgets::{Ui, rect, text},
        window::{apply, enter, open, version},
    },
};
use ferritecad_document::*;
use ferritecad_kernel::GeometryKernel;
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ObjectId, Result};
use ferritecad_ui::ModelEdit;
use stock::{id, number};

fn form(w: &mut Window, body: ObjectId, edit: ModelEdit) -> Ui {
    enter(w, body, edit);
    let s = w
        .picture(w.sessions.export_source().expect("source").path())
        .expect("scene");
    let def = s
        .catalogue
        .iter()
        .position(|e| matches!(e.item,ferritecad_scene::SceneItem::Body(b) if b==body))
        .expect("body");
    w.creates
        .sketch
        .shells
        .picker()
        .expect("face input")
        .index_faces(&s.snapshot, def, &s.faces);
    Ui::new(w)
}

fn select(w: &mut Window, ui: &mut Ui, detail: &[EntityReference]) {
    pick(w, ui, detail[0]);
    let frame = ui.settle(w);
    if detail.len() > 1 {
        let button = format!("Select group ({} faces)", detail.len());
        let r = rect(&frame, &button, true);
        assert!(r.right() < 988. && r.bottom() < 768.);
        ui.frame(w, vec![egui::Event::PointerMoved(r.center())]);
        let editor = w.creates.sketch.shells.form.as_ref().expect("editing");
        assert_eq!(editor.faces.len(), 1);
        ui.press(w, &button, true);
    }
    let frame = ui.settle(w);
    assert!(!text(&frame).iter().any(|s| s.starts_with("Select group")));
    let chosen = w.creates.sketch.shells.form.as_ref().expect("form").faces();
    let meanings = |list: &[EntityReference]| {
        list.iter()
            .map(|r| r.meaning)
            .collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(chosen.len(), detail.len());
    assert_eq!(meanings(&chosen), meanings(detail));
}

#[test]
fn native_details_select_the_complete_group_and_leave_the_plate_alone() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for (case, n) in [
        ("pocket", 5),
        ("boss", 5),
        ("counterbore", 3),
        ("countersink", 2),
        ("chain", 4),
    ] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("plate.fcad");
        let mut kernel = OcctKernel::new()?;
        let (doc, at) = part(&path, &mut kernel, case)?;
        let b = build(&doc, &mut kernel)?;
        let expected = detail(&b, at);
        assert_eq!(expected.len(), n);
        b.release_all(&mut kernel);
        doc.close()?;
        let mut w = open(&path, Drawn::Native);
        let picture = w.picture(&path)?;
        w.creates.sketch.chains.check_recess(
            picture,
            if matches!(case, "boss" | "chain") {
                &[]
            } else {
                &expected
            },
        );
        let mut ui = form(&mut w, id(2), ModelEdit::DeleteFaces);
        println!("Select {case}");
        select(&mut w, &mut ui, &expected);
        let req = request(&mut w, &mut ui, "Apply");
        let object = req.changes[0].object();
        let changes = [EditChange::AddFeature {
            object,
            body: id(2),
            name: Some("Delete faces".into()),
            feature: FeatureAddition::DeleteFaces {
                faces: w.creates.sketch.shells.form.as_ref().expect("form").faces(),
            },
        }];
        assert_eq!(req.changes, changes);
        let v = version(&w);
        assert!(apply(&mut w, req), "{}", w.sessions.status);
        compare(&mut w, &path, &changes, object, 6, 24000.)?;
        let after = version(&w);
        w.step(true);
        assert_eq!(version(&w), v);
        w.step(false);
        assert_eq!(version(&w), after);
        enter(&mut w, object, ModelEdit::EditDeleteFaces);
        assert_eq!(
            w.creates
                .sketch
                .shells
                .form
                .as_ref()
                .expect("edit")
                .faces()
                .len(),
            n
        );
    }
    Ok(())
}

#[test]
fn native_move_face_uses_units_and_a_single_feature_and_edits_its_distance() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let f = super::Fixture::new(super::Blank::Box);
    let mut w = open(&f.path, Drawn::Native);
    let mut ui = form(&mut w, f.body, ModelEdit::MoveFaces);
    pick(&mut w, &mut ui, f.top);
    ui.type_value(&mut w, "1", "1/2 cm");
    let req = request(&mut w, &mut ui, "Apply");
    let object = req.changes[0].object();
    let faces = w
        .creates
        .sketch
        .shells
        .form
        .as_ref()
        .expect("draft")
        .faces();
    assert_eq!(faces.len(), 1);
    assert_eq!(faces[0].meaning, f.top.meaning);
    let expected = [EditChange::AddFeature {
        object,
        body: f.body,
        name: Some("Move faces".into()),
        feature: FeatureAddition::MoveFaces {
            faces,
            distance_mm: number(5.),
        },
    }];
    assert_eq!(req.changes, expected);
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    compare(
        &mut w,
        &f.path,
        &expected,
        object,
        6,
        40. * 30. * (20. + 5.),
    )?;
    enter(&mut w, object, ModelEdit::EditMoveFaces);
    ui.type_value(&mut w, "5", "-2");
    let req = request(&mut w, &mut ui, "Apply");
    assert_eq!(
        req.changes,
        [EditChange::constant(
            object,
            ExpressionSlot::MoveFacesDistance,
            -2.
        )?]
    );
    assert!(apply(&mut w, req));
    Ok(())
}

fn shaped_plate(path: &std::path::Path, case: &str) -> Result<Vec<EntityReference>> {
    use ferritecad_fixtures::result_sets::{extrusion, rectangle};
    use std::f64::consts::FRAC_PI_2;
    let mut k = OcctKernel::new()?;
    let (mut doc, at) = part(path, &mut k, "plate")?;
    if case == "corner" {
        let b = build(&doc, &mut k)?;
        let edges = [
            ([0, 2], [60., 10.]),
            ([1, 2], [0., 10.]),
            ([0, 1], [60., 0.]),
        ]
        .map(|(axes, coord)| edge_at(&b, &mut k, at, axes, coord))
        .to_vec();
        b.release_all(&mut k);
        doc.write_changes(&[stock::add(FeatureAddition::Fillet {
            edges,
            radius_mm: number(2.),
            variable: None,
        })])?;
    } else {
        let mut sketch = rectangle(id(5), [15., 10.], [45., 30.])?;
        if case == "island" {
            sketch
                .curves
                .extend(rectangle(id(5), [25., 15.], [35., 25.])?.curves);
        } else {
            for (i, x, start) in [(1, 45., -FRAC_PI_2), (3, 15., FRAC_PI_2)] {
                sketch.curves[i].geometry = SketchGeometry::Arc {
                    center: Point2::new(x, 20.)?,
                    radius: 10.,
                    start_angle: start,
                    end_angle: start + std::f64::consts::PI,
                };
            }
        }
        let mut feature = extrusion(id(9), SolidOperation::Cut, 3.)?;
        let FeatureAddition::Extrude { reversed, .. } = &mut feature else {
            unreachable!()
        };
        *reversed = true;
        doc.write_changes(&[
            EditChange::AddSketch {
                object: id(9),
                name: None,
                sketch,
            },
            stock::add(feature),
        ])?;
    }
    let b = build(&doc, &mut k)?;
    let faces = if case == "island" {
        // Cutting an annulus splits the old top in two. Both pieces can carry
        // the cut's provenance. Only the island has no vertex on the rim.
        let t = &b.topology().features[&id(7)].topology;
        use ferritecad_kernel::SubShapeKind::{Face, Vertex};
        let mut rim = std::collections::BTreeSet::new();
        for vertex in t.entities(Vertex) {
            let p = k.vertex_point(vertex)?;
            if p.x == 0. || p.x == 60. {
                rim.extend(t.adjacent_faces[&vertex].iter().copied());
            }
        }
        assert_eq!(rim.len(), 6);
        t.entities(Face)
            .filter(|f| !rim.contains(f))
            .map(|f| reference(&b, id(7), f))
            .collect()
    } else {
        detail(&b, id(7))
    };
    b.release_all(&mut k);
    doc.close()?;
    Ok(faces)
}

#[test]
fn native_island_slot_and_spherical_corner_stop_at_the_supports() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for (case, n) in [("island", 10), ("slot", 5), ("corner", 4)] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("detail.fcad");
        let detail = shaped_plate(&path, case)?;
        assert_eq!(detail.len(), n, "{case}");
        println!("Select {case}");
        let mut w = open(&path, Drawn::Native);
        let mut ui = form(&mut w, id(2), ModelEdit::DeleteFaces);
        select(&mut w, &mut ui, &detail);
    }
    Ok(())
}

#[test]
fn native_supplier_plate_selects_a_counterbore_and_matches_cli() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let native = dir.path().join("blank.fcad");
    let step = native.with_extension("step");
    let source = dir.path().join("reloaded.fcad");
    let mut k = OcctKernel::new()?;
    part(&native, &mut k, "counterbore")?.0.close()?;
    assert!(
        std::process::Command::new(crate::creates::tests::ferritecad())
            .arg("export-step")
            .arg(&native)
            .arg("-o")
            .arg(&step)
            .output()?
            .status
            .success()
    );
    let batch = ferritecad_jobs::add_step(id(1), None, &step, true, &mut k, &Default::default())?;
    let EditChange::AddBody {
        object: body,
        feature_object: at,
        ..
    } = batch.changes[1]
    else {
        unreachable!()
    };
    let mut doc = Document::create(&source)?;
    doc.write_changes(&batch.changes)?;
    let b = build(&doc, &mut k)?;
    let faces = b.topology().features[&at]
        .topology
        .entities(ferritecad_kernel::SubShapeKind::Face)
        .filter(|&f| {
            k.face_plane(f).is_err()
                || k.face_plane(f)
                    .is_ok_and(|(_, n, a)| n[2] > 0.99 && a < 500.)
        })
        .map(|h| reference(&b, at, h))
        .collect::<Vec<_>>();
    assert_eq!(faces.len(), 3);
    b.release_all(&mut k);
    doc.close()?;
    let mut w = open(&source, Drawn::Native);
    let picture = w.picture(&source)?;
    w.creates.sketch.chains.check_recess(picture, &faces);
    let mut ui = form(&mut w, body, ModelEdit::DeleteFaces);
    select(&mut w, &mut ui, &faces);
    let req = request(&mut w, &mut ui, "Apply");
    let object = req.changes[0].object();
    let expected = [EditChange::AddFeature {
        object,
        body,
        name: Some("Delete faces".into()),
        feature: FeatureAddition::DeleteFaces {
            faces: w.creates.sketch.shells.form.as_ref().expect("form").faces(),
        },
    }];
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    compare(&mut w, &source, &expected, object, 6, 24000.)
}

#[test]
fn native_formula_and_the_refused_move_identify_the_exact_round() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("round.fcad");
    let mut k = OcctKernel::new()?;
    let (mut d, at) = part(&path, &mut k, "round")?;
    d.write_changes(&[EditChange::AddParameter {
        object: id(30),
        name: "allowance".into(),
        dimension: ferritecad_types::Dimension::Length,
        expression: "1 mm".into(),
    }])?;
    let b = build(&d, &mut k)?;
    let h = b.topology().features[&at]
        .topology
        .entities(ferritecad_kernel::SubShapeKind::Face)
        .find(|f| k.face_plane(*f).is_ok_and(|(_, n, _)| n[0] > 0.99))
        .expect("end");
    let end = reference(&b, at, h);
    let round = detail(&b, at)[0];
    b.release_all(&mut k);
    d.close()?;
    let mut w = open(&path, Drawn::Native);
    let mut ui = form(&mut w, id(2), ModelEdit::MoveFaces);
    pick(&mut w, &mut ui, end);
    ui.type_value(&mut w, "1", "-59");
    assert!(crate::sessions::preview::tests::compute(&mut w, &mut ui).is_none());
    w.creates.sketch.preview.feedback = w.sessions.preview_feedback();
    ui.settle(&mut w);
    let picker = w.creates.sketch.shells.picker().expect("picker");
    assert!(picker.face(round.meaning).is_some());
    assert_eq!(
        picker.highlight(),
        picker
            .face(round.meaning)
            .map(ferritecad_viewport::Marked::Face)
    );
    ui.type_value(&mut w, "-59", "2 * allowance");
    assert!(
        w.creates
            .sketch
            .shells
            .picker()
            .expect("picker")
            .highlight()
            .is_none()
    );
    let req = request(&mut w, &mut ui, "Apply");
    let EditChange::AddFeature {
        feature: FeatureAddition::MoveFaces { distance_mm, .. },
        ..
    } = &req.changes[0]
    else {
        unreachable!()
    };
    assert_eq!(*distance_mm, Expression::new("2 * allowance", 2.)?);
    let object = req.changes[0].object();
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    enter(&mut w, object, ModelEdit::EditMoveFaces);
    assert!(text(&ui.settle(&mut w)).contains(&"2 * allowance".into()));
    Ok(())
}

#[test]
fn native_cancel_delete_move_and_close_pending_preview_without_publication() -> Result<()> {
    use crate::sessions::{Edited, preview::tests::cancel_changed};
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bore.fcad");
    let mut k = OcctKernel::new()?;
    let (doc, at) = part(&path, &mut k, "through")?;
    let b = build(&doc, &mut k)?;
    let bore = detail(&b, at)[0];
    b.release_all(&mut k);
    doc.close()?;
    let other = super::Fixture::new(super::Blank::Box);
    let mut w = open(&other.path, Drawn::Native);
    let tab = w.sessions.tab();
    let original = version(&w);
    w.open(&path);
    let before = version(&w);
    for edit in [ModelEdit::DeleteFaces, ModelEdit::MoveFaces] {
        let mut ui = form(&mut w, id(2), edit);
        pick(&mut w, &mut ui, bore);
        let req = request(&mut w, &mut ui, "Apply");
        let (tx, rx) = mpsc::channel();
        let address = w
            .sessions
            .apply(req.expected, req.changes, move |_, result| {
                tx.send(result).expect("reply");
            })
            .expect("queued");
        let start = Instant::now();
        assert!(w.sessions.cancel());
        let reply = rx.recv_timeout(Duration::from_secs(1)).expect("cancelled");
        assert!(matches!(
            w.sessions.finish_apply(address, reply),
            Edited::Failed
        ));
        println!("{edit:?} cancelled in {:?}", start.elapsed());
        assert_eq!(version(&w), before);
        assert!(!w.sessions.can_undo());
        cancel_changed(&mut w, &mut ui);
    }
    for close in [false, true] {
        let mut ui = form(&mut w, id(2), ModelEdit::DeleteFaces);
        pick(&mut w, &mut ui, bore);
        let input = ui.preview.take().expect("nonempty selection");
        let deadline = w
            .sessions
            .preview(Some(input.clone()), Instant::now(), |_, _| {
                panic!("debounce")
            })
            .expect("timer");
        let (tx, rx) = mpsc::channel();
        w.sessions
            .preview(Some(input), deadline, move |address, answer| {
                tx.send((address, answer)).expect("delivery");
            });
        let start = Instant::now();
        if close {
            let shown = w.sessions.tab();
            assert_eq!(w.close(shown)?, Some(tab));
        } else {
            ui.press(&mut w, "Cancel", true);
            w.sessions.cancel_preview();
        }
        let (address, answer) = rx.recv_timeout(Duration::from_secs(1)).expect("cancelled");
        assert!(
            w.sessions
                .finish_preview(address, answer, |_| Ok(()))
                .is_none()
        );
        println!("Preview cancelled (close {close}) in {:?}", start.elapsed());
        if close {
            w.switch(tab);
            assert_eq!(version(&w), original)
        } else {
            assert_eq!(version(&w), before)
        }
        assert!(!w.sessions.dirty());
    }
    Ok(())
}

#[test]
fn native_arrow_samples_offsets_without_moving_the_camera_or_the_accepted_solid() -> Result<()> {
    use winit::{
        dpi::PhysicalPosition,
        event::{DeviceId, ElementState, MouseButton, WindowEvent},
    };
    if !native() {
        return Ok(());
    }
    let f = super::Fixture::new(super::Blank::Box);
    let mut w = open(&f.path, Drawn::Native);
    let accepted = version(&w);
    let mut ui = form(&mut w, f.body, ModelEdit::MoveFaces);
    pick(&mut w, &mut ui, f.top);
    let snapshot = w.picture(&f.path)?.snapshot;
    w.input.resize(640, 480);
    w.input.frame(snapshot.bounds().expect("bounds"))?;
    let camera = *w.input.camera();
    let visible = ferritecad_viewport::Visibility::new(&snapshot);
    let mut output = ui.ctx.run_ui(Default::default(), |root| {
        crate::interface_frame::prepare(&w.scene, &snapshot, |scene| {
            w.creates.sketch.paint_sizes(
                root.ctx(),
                crate::size_handles::View {
                    camera: &camera,
                    region: w.input.region(),
                    scene: &scene,
                    input: (&snapshot, &visible),
                    preview: None,
                    request: None,
                },
            );
        });
    });
    output.textures_delta.clear();
    let (head, rate) = w.creates.sketch.handles.drag_line();
    w.input.handle(
        crate::ViewportEvent::PointerMoved {
            x: head.x,
            y: head.y,
        },
        false,
    );
    let mouse = |state| WindowEvent::MouseInput {
        device_id: DeviceId::dummy(),
        button: MouseButton::Left,
        state,
    };
    let motion = |mm| {
        let p: egui::Pos2 = head + rate * mm;
        WindowEvent::CursorMoved {
            device_id: DeviceId::dummy(),
            position: PhysicalPosition::new(f64::from(p.x), f64::from(p.y)),
        }
    };
    assert!(
        w.creates
            .sketch
            .pointer(&mut w.input, &mouse(ElementState::Pressed), true)
    );
    assert!(w.creates.sketch.gesturing());
    for d in [2., 4.] {
        assert!(w.creates.sketch.pointer(&mut w.input, &motion(d), false));
        ui.settle(&mut w);
        let sample = ui.preview.as_ref().expect("preview");
        let EditChange::AddFeature {
            feature: FeatureAddition::MoveFaces { distance_mm, .. },
            ..
        } = &sample.changes[0]
        else {
            unreachable!()
        };
        assert!((distance_mm.value() - f64::from(d + 1.)).abs() < 0.0001);
    }
    assert!(
        w.creates
            .sketch
            .pointer(&mut w.input, &mouse(ElementState::Released), false)
    );
    assert!(!w.creates.sketch.gesturing());
    assert_eq!(*w.input.camera(), camera);
    crate::sessions::preview::tests::cancel_changed(&mut w, &mut ui);
    assert_eq!(version(&w), accepted);
    Ok(())
}

#[test]
fn native_thread_pick_suggests_tapped_bore_and_edits_one_transaction() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("tapped.fcad");
    let mut doc = stock::plate(
        &path,
        ferritecad_types::Unit::Millimeter,
        10.,
        vec![stock::centre(0, 30., 20.)?],
    )?;
    doc.write_changes(&[stock::add(FeatureAddition::ScrewHole {
        sketch: id(6),
        reversed: false,
        extent: HoleExtent::ThroughAll,
        screw: Screw::Tapped {
            size: 5.,
            pitch: 0.8,
        },
        recess: Recess::Simple,
    })])?;
    let mut k = OcctKernel::new()?;
    let b = build(&doc, &mut k)?;
    let wall = detail(&b, id(7))[0];
    b.release_all(&mut k);
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let mut ui = form(&mut w, id(2), ModelEdit::Thread);
    pick(&mut w, &mut ui, wall);
    let labels = text(&ui.settle(&mut w));
    for label in [
        "M5",
        "× 0.8 mm",
        "Full face",
        "Entry chamfer",
        "Designation only",
    ] {
        assert!(labels.iter().any(|s| s == label), "{labels:?}");
    }
    ui.press(&mut w, "Left-handed", true);
    ui.press(&mut w, "Designation only", true);
    let req = request(&mut w, &mut ui, "Apply");
    let object = req.changes[0].object();
    let changes = req.changes.clone();
    assert!(
        matches!(&changes[..],[EditChange::AddFeature{feature:FeatureAddition::Thread{spec,..},..}] if spec.left_handed && spec.cosmetic && spec.size==5. && spec.pitch==0.8)
    );
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    compare(
        &mut w,
        &path,
        &changes,
        object,
        7,
        24000. - std::f64::consts::PI * 2.1 * 2.1 * 10.,
    )?;
    enter(&mut w, object, ModelEdit::EditThread);
    ui.press(&mut w, "Modeled", true);
    let edit = request(&mut w, &mut ui, "Apply");
    assert!(matches!(edit.changes[..], [EditChange::SetThread { .. }]));
    assert!(apply(&mut w, edit), "{}", w.sessions.status);
    w.step(true);
    Ok(())
}
