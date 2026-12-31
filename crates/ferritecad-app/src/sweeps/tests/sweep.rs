// SPDX-License-Identifier: MIT
use super::*;
use crate::path_model as model;
use SolidOperation::*;
use ferritecad_fixtures::edit_request_json;
use ferritecad_types::{Result, Transform};
use model::{base, bend, chain, curve, id, quarter, ring, sketch, square, sweep};
use std::{fs, process::Command};

fn bytes(changes: &[EditChange]) -> Vec<u8> {
    serde_json::to_vec(&edit_request_json(changes)).expect("request")
}

fn cli(source: &Path, dst: &Path, changes: &[EditChange]) -> Result<()> {
    let file = dst.with_extension("json");
    fs::write(&file, bytes(changes))?;
    let v = Document::open_read_only(source)?.content_version()?;
    let output = Command::new(crate::creates::tests::ferritecad())
        .arg("edit")
        .arg(source)
        .arg("--expect-version")
        .arg(v.to_string())
        .arg("--request")
        .arg(file)
        .arg("-o")
        .arg(dst)
        .output()?;
    assert!(output.status.success(), "{output:?}");
    Ok(())
}

#[test]
fn sweep_rail_and_seal_send_the_cli_inputs_and_undo_once() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for shape in [bend(10.), ring(), model::frame(60., 40.)] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("start.fcad");
        base(&path, square(0.)?, shape, Transform::IDENTITY)?.close()?;
        let mut w = open(&path, Drawn::Native);
        let before = version(&w);
        enter(&mut w, id(10), ModelEdit::Sweep);
        let mut ui = Ui::new(&mut w);
        ui.press(&mut w, "Sketch 10", false);
        let frame = ui.settle(&mut w);
        assert!(
            text(&frame)
                .iter()
                .any(|s| s.contains("different sketches"))
        );
        assert!(
            w.creates
                .sketch
                .sweeps
                .form
                .as_ref()
                .expect("form")
                .draft
                .path
                .is_none()
        );
        ui.press(&mut w, "Sketch 20", false);
        let req = request(&mut w, &mut ui);
        let [
            EditChange::AddBody {
                object,
                feature_object,
                ..
            },
        ] = &req.changes[..]
        else {
            panic!("new body")
        };
        let expected = [EditChange::AddBody {
            object: *object,
            name: Some("Body 1".into()),
            feature_object: *feature_object,
            feature_name: Some("Sweep 1".into()),
            feature: FeatureAddition::Sweep {
                profile: id(10),
                path: id(20),
                operation: NewBody,
                reversed: false,
            },
        }];
        assert_eq!(bytes(&req.changes), bytes(&expected));
        cli(&path, &dir.path().join("peer.fcad"), &expected)?;
        assert!(apply(&mut w, req));
        enter(&mut w, id(20), ModelEdit::Sketch);
        assert!(
            !text(&ui.settle(&mut w))
                .iter()
                .any(|t| t.starts_with("Open ends"))
        );
        ui.press(&mut w, "Cancel", true);
        w.step(true);
        assert_eq!(before, version(&w));
    }
    Ok(())
}

#[test]
fn sweep_cli_edit_has_no_initial_changes_and_replaces_both_sketches_and_direction() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("start.fcad");
    let mut doc = base(&path, square(0.)?, bend(10.), Transform::IDENTITY)?;
    let mut wide = square(0.2)?;
    let mut seal = ring();
    for (i, c) in wide.curves.iter_mut().chain(&mut seal.curves).enumerate() {
        c.id = curve(90 + i);
    }
    doc.write_changes(&[sketch(30, wide), sketch(40, seal)])?;
    doc.close()?;
    let saved = dir.path().join("saved.fcad");
    cli(&path, &saved, &[sweep(NewBody, false)])?;
    let mut w = open(&saved, Drawn::Native);
    let before = version(&w);
    enter(&mut w, id(7), ModelEdit::EditSweep);
    let mut ui = Ui::new(&mut w);
    let frame = ui.settle(&mut w);
    let draft = &w.creates.sketch.sweeps.form.as_ref().expect("edit").draft;
    assert!(
        draft
            .changes(&[], ferritecad_ui::Language::English)?
            .is_empty()
    );
    assert!(text(&frame).iter().any(|s| s.contains("nothing to apply")));
    ui.press(&mut w, "Apply", true);
    assert!(w.creates.sketch.sweeps.take_request().is_none());
    choose(&mut ui, &mut w, "Sketch 20", "Sketch 40");
    ui.press(&mut w, "Section", true);
    ui.press(&mut w, "Sketch 30", false);
    ui.press(&mut w, "Reverse", false);
    let req = request(&mut w, &mut ui);
    let expected = [
        EditChange::SetSweepProfile {
            object: id(7),
            profile: id(30),
        },
        EditChange::SetSweepPath {
            object: id(7),
            path: id(40),
        },
        EditChange::SetReversed {
            object: id(7),
            reversed: true,
        },
    ];
    assert_eq!(bytes(&req.changes), bytes(&expected));
    cli(&saved, &dir.path().join("peer.fcad"), &expected)?;
    assert!(apply(&mut w, req));
    w.step(true);
    assert_eq!(version(&w), before);
    Ok(())
}

#[test]
fn sweep_refuses_then_repairs_a_stored_failure_and_new_paths() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for (spine, reason) in [
        (
            chain(vec![
                model::line(10, [0., 0.], [0., 20.]),
                model::line(11, [0., 20.], [0., 10.]),
            ]),
            "180°",
        ),
        (quarter(0.5), "radius"),
        (chain(vec![model::line(10, [0., 2.], [0., 5.])]), "2 mm"),
    ] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("repair.fcad");
        let mut doc = base(&path, square(0.)?, spine, Transform::IDENTITY)?;
        let mut valid = quarter(15.);
        valid.curves[0].id = curve(50);
        doc.write_changes(&[sketch(30, valid)])?;
        doc.close()?;
        {
            let mut w = open(&path, Drawn::Native);
            let original = version(&w);
            enter(&mut w, id(10), ModelEdit::Sweep);
            let mut ui = Ui::new(&mut w);
            w.creates.sketch.sweeps.choose_sketch(id(20));
            let req = request(&mut w, &mut ui);
            assert!(!apply(&mut w, req));
            assert_eq!(original, version(&w));
            assert!(w.sessions.status.contains(reason), "{}", w.sessions.status);
            assert!(w.creates.sketch.sweeps.active());
            w.creates.sketch.sweeps.choose_sketch(id(30));
            let req = request(&mut w, &mut ui);
            assert!(apply(&mut w, req));
        }
        let mut doc = Document::open(&path)?;
        doc.write_changes(&[sweep(NewBody, false)])?;
        doc.close()?;
        let mut w = open(&path, Drawn::Native);
        enter(&mut w, id(7), ModelEdit::EditSweep);
        let mut ui = Ui::new(&mut w);
        w.creates.sketch.sweeps.choose_sketch(id(30));
        let req = request(&mut w, &mut ui);
        assert_eq!(
            bytes(&req.changes),
            bytes(&[EditChange::SetSweepPath {
                object: id(7),
                path: id(30)
            }])
        );
        assert!(apply(&mut w, req));
    }
    Ok(())
}

#[test]
fn sweep_cut_targets_the_chosen_plate_in_a_two_body_file() -> Result<()> {
    use ferritecad_fixtures::result_sets::{extrusion, rectangle};
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plates.fcad");
    let mut doc = base(&path, square(0.)?, quarter(10.), Transform::IDENTITY)?;
    doc.write_changes(&[sketch(50, rectangle(id(21), [-20., -5.], [5., 20.])?)])?;
    for (n, name) in [(2, "First"), (4, "Second")] {
        doc.write_changes(&[EditChange::AddBody {
            object: id(n),
            name: Some(name.into()),
            feature_object: id(n + 1),
            feature_name: None,
            feature: extrusion(id(50), NewBody, 5.)?,
        }])?;
    }
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    enter(&mut w, id(10), ModelEdit::Sweep);
    let mut ui = Ui::new(&mut w);
    w.creates.sketch.sweeps.choose_sketch(id(20));
    ui.press(&mut w, "Cut", true);
    choose(&mut ui, &mut w, "body 'First'", "body 'Second'");
    let req = request(&mut w, &mut ui);
    let expected = [EditChange::AddFeature {
        object: feature_id(&req),
        body: id(4),
        name: Some("Sweep 1".into()),
        feature: FeatureAddition::Sweep {
            profile: id(10),
            path: id(20),
            operation: Cut,
            reversed: false,
        },
    }];
    assert_eq!(bytes(&req.changes), bytes(&expected));
    cli(&path, &dir.path().join("peer.fcad"), &expected)?;
    assert!(apply(&mut w, req));
    Ok(())
}

#[test]
fn sweep_pick_follows_the_solved_line_in_viewport_pixels() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bend.fcad");
    base(&path, square(0.)?, bend(10.), Transform::IDENTITY)?.close()?;
    let mut w = open(&path, Drawn::Native);
    enter(&mut w, id(10), ModelEdit::Sweep);
    let editor = &mut w.creates.sketch.sweeps;
    let mut view = ferritecad_ui::ViewportInput::new();
    view.resize(400, 400);
    editor.fit_inputs(&mut view)?;
    let mut camera = *view.camera();
    for point in [[0., 0., 0.], [-20., 0., 20.]] {
        let xy = camera.project_point(point).expect("framed");
        assert!(xy.iter().all(|v| (0.0..400.0).contains(v)));
    }
    camera.look_from(ferritecad_viewport::StandardView::Front);
    for scale in [1, 2] {
        camera.resize(400 * scale, 400 * scale);
        camera.frame(([-25., -2., -5.], [5., 2., 25.]))?;
        let [x, y] = camera.project_point([0., 0., 5.]).expect("project");
        editor.pick(
            &camera,
            egui::pos2(x as f32 + 5. * scale as f32, y as f32),
            scale as f32,
        );
        let draft = &mut editor.form.as_mut().expect("form").draft;
        assert_eq!(draft.path.take(), Some(id(20)));
        editor.pick(
            &camera,
            egui::pos2(x as f32 + 8. * scale as f32, y as f32),
            scale as f32,
        );
        assert!(editor.form.as_ref().expect("form").draft.path.is_none());
    }
    Ok(())
}

#[test]
fn preview_mitred_frame_then_cancel() -> Result<()> {
    if native() {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("frame.fcad");
        base(
            &file,
            square(0.)?,
            model::frame(60., 40.),
            Transform::IDENTITY,
        )?
        .close()?;
        let mut w = open(&file, Drawn::Native);
        enter(&mut w, id(10), ModelEdit::Sweep);
        let mut ui = Ui::new(&mut w);
        ui.press(&mut w, "Sketch 20", false);
        crate::sessions::preview::tests::cancel_changed(&mut w, &mut ui);
    }
    Ok(())
}

#[test]
fn preview_shows_the_inner_wall_and_both_annular_caps() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("profile.fcad");
    let peer = dir.path().join("tube.fcad");
    let mut section = ferritecad_fixtures::datum_planes::circle(id(11), [0., 0.], 2.)?;
    let mut bore = ferritecad_fixtures::datum_planes::circle(id(11), [0., 0.], 1.)?;
    bore.curves[0].id = curve(98);
    section.curves.extend(bore.curves);
    let rail = model::polyline(&[[0., 0.], [0., 10.]]);
    base(&file, section, rail, Transform::IDENTITY)?.close()?;
    let mut w = open(&file, Drawn::Native);
    let original = version(&w);
    enter(&mut w, id(10), ModelEdit::Sweep);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Sketch 20", false);
    // The pick identities include the proposed body and feature IDs.
    ui.settle(&mut w);
    let change = ui.preview.as_ref().expect("preview request");
    cli(&file, &peer, &change.changes)?;
    let expected = w.picture(&peer).expect("CLI result").snapshot;
    let preview = crate::sessions::preview::tests::compute(&mut w, &mut ui).expect("tube");
    assert_eq!(preview.face_count(), 4);
    assert_eq!(preview, expected);
    ui.press(&mut w, "Cancel", true);
    ui.settle(&mut w);
    assert!(ui.preview.is_none());
    assert_eq!(version(&w), original);
    Ok(())
}
