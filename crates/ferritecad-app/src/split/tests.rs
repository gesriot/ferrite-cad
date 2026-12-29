// SPDX-License-Identifier: MIT
use super::*;
use crate::{
    combine_model::{base, block, id},
    feature_parity::{compare, native},
    sessions::{
        preview::tests::{cancel_changed, compute},
        tests::tabs::{Drawn, Window},
    },
    sketch_mode::tests::{
        widgets::Ui,
        window::{apply, enter, open, version},
    },
};
use ferritecad_scene::SceneItem;
use ferritecad_ui::ModelEdit;

use ferritecad_document::{CopySource, DatumPlane, Expression, Motion, ShellDirection};
use ferritecad_types::{Transform, Vec3};

fn fixture(path: &Path, hollow: bool) -> Result<Window> {
    let mut doc = base(path)?;
    doc.write_changes(&block(10, 0., 20., 10.)?)?;
    if hollow {
        doc.write_changes(&[EditChange::AddFeature {
            object: id(13),
            body: id(10),
            name: None,
            feature: FeatureAddition::Shell {
                faces: vec![],
                direction: ShellDirection::Inward,
                thickness_mm: Expression::constant(1.)?,
            },
        }])?;
        let zero = Expression::constant(0.)?;
        doc.write_changes(&[EditChange::AddBody {
            object: id(20),
            feature_object: id(21),
            name: Some("Lid".into()),
            feature_name: None,
            feature: FeatureAddition::CopyBody {
                source: CopySource::Feature(id(13)),
                motion: Motion::Translate {
                    x: zero.clone(),
                    y: zero.clone(),
                    z: zero,
                },
            },
        }])?;
    }
    for (n, z) in [(30, 7.), (31, 10.)] {
        doc.write_changes(&[EditChange::AddDatumPlane {
            object: id(n),
            name: None,
            plane: DatumPlane::Fixed {
                placement: Transform::from_translation(Vec3::new(0., 0., z)?)?,
            },
        }])?;
    }
    doc.close()?;
    Ok(open(path, Drawn::Native))
}

fn begin(w: &mut Window, ui: &mut Ui, n: usize) {
    let nav = w.tabs.model_navigation(w.sessions.tab());
    nav.picture = false;
    nav.selected = Some((id(n), None, None));
    ui.press(w, "Bodies", false);
    ui.press(w, "Split…", false);
    w.creates.sketch.split.row(id(30));
}

fn form(w: &mut Window) -> &mut Form {
    w.creates.sketch.split.form.as_deref_mut().expect("form")
}

fn submit(w: &mut Window, ui: &mut Ui) {
    ui.press(w, "Apply", true);
    let req = w.creates.sketch.take_model_request().expect("one request");
    assert!(apply(w, req));
}

fn at(w: &Window, body: ObjectId, lo: [f32; 3], hi: [f32; 3]) -> Result<()> {
    let scene = w.picture(w.sessions.export_source().expect("file").path())?;
    let i = scene
        .catalogue
        .iter()
        .position(|e| matches!(e.item, SceneItem::Body(b) if b==body))
        .expect("body");
    let s = &scene.snapshot;
    let (min, max) = s.bounds_of(s.pick_of(i).expect("address")).expect("bounds");
    for (value, want) in min.into_iter().chain(max).zip(lo.into_iter().chain(hi)) {
        assert!(
            (value - want).abs() < 0.0001,
            "{min:?} {max:?} vs {lo:?} {hi:?}"
        );
    }
    Ok(())
}

fn cap(s: &ferritecad_viewport::RenderSnapshot, i: usize, z: f32) -> crate::Hovered {
    let id = (0..s.face_count())
        .filter_map(|n| s.face_of(i, n))
        .find(|&face| {
            let (a, b) = s.bounds_of_face(face).expect("face");
            a[2] == z && b[2] == z
        })
        .expect("cap");
    crate::Hovered::Face(id)
}

#[test]
fn split_both_edit_keep_one_and_undo() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("solid.fcad");
    let mut w = fixture(&path, false)?;
    let mut ui = Ui::new(&mut w);
    begin(&mut w, &mut ui, 10);
    let split = form(&mut w).object;
    let mut changes = form(&mut w).changes()?;
    submit(&mut w, &mut ui);
    at(&w, id(10), [0.; 3], [20., 10., 10.])?;
    let both = version(&w);
    enter(&mut w, split, ModelEdit::EditSplit);
    assert!(form(&mut w).changes()?.is_empty());
    w.creates.sketch.split.row(split);
    assert!(
        form(&mut w)
            .problem
            .as_ref()
            .is_some_and(|s| s.contains("depends"))
    );
    w.creates.sketch.split.row(id(30));
    ui.press(&mut w, "Positive", false);
    changes.extend(form(&mut w).changes()?);
    submit(&mut w, &mut ui);
    at(&w, id(10), [0., 0., 7.], [20., 10., 10.])?;
    let lid = version(&w);
    w.step(true);
    assert_eq!(version(&w), both);
    w.step(false);
    assert_eq!(version(&w), lid);
    compare(&mut w, &path, &changes, split, 6, 600.)
}

#[test]
fn a_touching_face_does_not_cut_or_leave_a_ghost() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("touch.fcad");
    let mut w = fixture(&path, false)?;
    let before = version(&w);
    let mut ui = Ui::new(&mut w);
    begin(&mut w, &mut ui, 10);
    ui.press(&mut w, "Negative", false);
    assert!(compute(&mut w, &mut ui).is_some());
    let scene = w.picture(&path)?;
    let face = cap(&scene.snapshot, 0, 10.);
    w.creates
        .sketch
        .split
        .click(&w.scene, &scene.snapshot, face, None);
    assert!(matches!(form(&mut w).plane, Some(Ref::Model { .. })));
    assert!(compute(&mut w, &mut ui).is_none());
    assert!(w.sessions.displayed_trial().is_none());
    ui.press(&mut w, "Cancel", true);
    assert_eq!(before, version(&w));
    Ok(())
}

#[test]
fn a_box_and_lid_keep_opposite_sides_of_the_same_shell() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for (body, side, z0, z1, volume) in [
        (10, "Negative", 0., 7., 536.),
        (20, "Positive", 7., 10., 312.),
    ] {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("shell.fcad");
        let mut w = fixture(&path, true)?;
        let mut ui = Ui::new(&mut w);
        begin(&mut w, &mut ui, body);
        ui.press(&mut w, side, false);
        let split = form(&mut w).object;
        let changes = form(&mut w).changes()?;
        ui.press(&mut w, "Apply", true);
        let request = w.creates.sketch.take_model_request().expect("one request");
        assert!(crate::sketch_mode::tests::window::apply_checking_scene(
            &mut w,
            request,
            Ok(()),
            crate::feature_parity::check_boxes
        ));
        at(&w, id(body), [0., 0., z0], [20., 10., z1])?;
        compare(&mut w, &path, &changes, split, 11, volume)?;
    }
    Ok(())
}

#[test]
fn cancelling_a_split_does_not_change_the_file() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("cancel.fcad");
    let mut w = fixture(&path, false)?;
    let mut ui = Ui::new(&mut w);
    begin(&mut w, &mut ui, 10);
    ui.press(&mut w, "Positive", false);
    cancel_changed(&mut w, &mut ui);
    Ok(())
}

#[test]
fn discarded_material_tracks_the_directed_plane_and_only_the_matching_preview() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("sides.fcad");
    let mut w = fixture(&path, false)?;
    let mut ui = Ui::new(&mut w);
    begin(&mut w, &mut ui, 10);
    let ctx = egui::Context::default();
    let split = &mut w.creates.sketch.split;
    split.bind(&w.scene.catalogue);
    split.inspect(&w.sessions, &ctx);
    let read = split
        .form
        .as_ref()
        .expect("draft")
        .read
        .as_ref()
        .expect("plane")
        .answer
        .clone();
    for (side, sign) in [("Negative", -1.), ("Positive", 1.), ("Both", 0.)] {
        ui.press(&mut w, side, false);
        assert!(compute(&mut w, &mut ui).is_some());
        let feedback = w.sessions.preview_feedback();
        let request = w.sessions.shown_preview();
        let split = &w.creates.sketch.split;
        assert!(read.get().expect("plane read precedes preview").is_ok());
        assert!(split.ghost(&feedback, None).is_none());
        assert!(split.ghost(&Feedback::Pending, request).is_none());
        let ghost = split.ghost(&feedback, request);
        if sign == 0. {
            assert!(ghost.is_none());
        } else {
            assert_eq!(
                ghost,
                Some((
                    0,
                    SectionPlane {
                        normal: [0., 0., sign],
                        offset: 7. * sign
                    }
                ))
            );
        }
    }
    Ok(())
}
