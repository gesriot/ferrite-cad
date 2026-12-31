// SPDX-License-Identifier: MIT
use super::*;
use crate::{
    combine_model::{base, block, id},
    feature_parity::{compare, native},
    sessions::{
        preview::tests::{cancel_changed, receive},
        tests::tabs::{Drawn, Window},
    },
    sketch_mode::tests::{
        widgets::Ui,
        window::{apply, enter, open, version},
    },
};
use ferritecad_scene::SceneItem;
use ferritecad_ui::ModelEdit;

fn fixture(path: &Path) -> Result<Window> {
    let mut doc = base(path)?;
    doc.write_changes(&block(10, 0., 20., 10.)?)?;
    doc.close()?;
    Ok(open(path, Drawn::Native))
}

fn begin(w: &mut Window, ui: &mut Ui, link: Option<CopySource>) {
    let row = match link {
        Some(CopySource::Feature(id_feature)) => (id_feature, Some(id(10)), None),
        _ => (id(10), None, None),
    };
    let nav = w.tabs.model_navigation(w.sessions.tab());
    nav.picture = false;
    nav.selected = Some(row);
    ui.press(w, if link.is_some() { "Copy…" } else { "Move…" }, false);
    assert_eq!(form(w).link, link);
}

fn form(w: &mut Window) -> &mut Form {
    w.creates
        .sketch
        .placement
        .form
        .as_deref_mut()
        .expect("form")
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

#[test]
fn a_move_matches_cli_and_undo_redo_replaces_one_step() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("part.fcad");
    let mut w = fixture(&path)?;
    let before = version(&w);
    let mut ui = Ui::new(&mut w);
    begin(&mut w, &mut ui, None);
    form(&mut w).xyz = ["900".into(), "-2".into(), "2 mm + 3 mm".into()];
    let feature = form(&mut w).object;
    let changes = form(&mut w).changes()?;
    submit(&mut w, &mut ui);
    at(&w, id(10), [900., -2., 5.], [920., 8., 15.])?;
    let after = version(&w);
    w.step(true);
    assert_eq!(version(&w), before);
    w.step(false);
    assert_eq!(version(&w), after);
    compare(&mut w, &path, &changes, feature, 6, 2000.)
}

#[test]
fn a_negative_turn_about_a_sketch_line_is_right_handed() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("turn.fcad");
    let mut w = fixture(&path)?;
    let mut ui = Ui::new(&mut w);
    begin(&mut w, &mut ui, None);
    ui.press(&mut w, "Rotate", false);
    let curve = ferritecad_types::StableEntityId::from_bytes(id(1000).to_bytes())?;
    let axis = Ref::Curve {
        sketch: id(11),
        curve,
    };
    let f = form(&mut w);
    f.axis = Some(axis);
    f.angle = "-170".into();
    let changes = f.changes()?;
    let object = f.object;
    submit(&mut w, &mut ui);
    let (s, c) = (-170_f32).to_radians().sin_cos();
    at(
        &w,
        id(10),
        [0., 10. * c, 10. * (s + c)],
        [20., -10. * s, 0.],
    )?;
    enter(&mut w, object, ModelEdit::EditMove);
    assert_eq!(form(&mut w).axis, Some(axis));
    assert!(form(&mut w).changes()?.is_empty());
    ui.press(&mut w, "Cancel", true);
    compare(&mut w, &path, &changes, object, 6, 2000.)
}

#[test]
fn a_body_copy_follows_a_later_step_while_a_feature_copy_stays_at_the_branch() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("branch.fcad");
    let mut w = fixture(&path)?;
    let mut ui = Ui::new(&mut w);
    let mut ids = vec![];
    for (link, offset) in [
        (CopySource::Body(id(10)), "30"),
        (CopySource::Feature(id(12)), "60"),
    ] {
        begin(&mut w, &mut ui, Some(link));
        let f = form(&mut w);
        f.xyz[0] = offset.into();
        ids.push((f.body, f.object));
        submit(&mut w, &mut ui);
    }
    begin(&mut w, &mut ui, None);
    form(&mut w).xyz[2] = "25".into();
    submit(&mut w, &mut ui);
    at(&w, ids[0].0, [30., 0., 25.], [50., 10., 35.])?;
    at(&w, ids[1].0, [60., 0., 0.], [80., 10., 10.])?;
    w.apply(12.);
    at(&w, ids[0].0, [30., 0., 25.], [50., 10., 37.])?;
    at(&w, ids[1].0, [60., 0., 0.], [80., 10., 12.])?;
    enter(&mut w, ids[1].1, ModelEdit::EditCopy);
    w.creates.sketch.placement.row(ids[1].0);
    assert!(
        form(&mut w)
            .problem
            .as_ref()
            .is_some_and(|s| s.contains("depends"))
    );
    assert!(form(&mut w).changes()?.is_empty());
    w.creates.sketch.placement.row(id(10));
    form(&mut w).xyz[2] = "2".into();
    let before = version(&w);
    submit(&mut w, &mut ui);
    at(&w, ids[1].0, [60., 0., 27.], [80., 10., 39.])?;
    w.step(true);
    assert_eq!(version(&w), before);
    Ok(())
}

#[test]
fn cancel_and_close_do_not_install_the_late_picture() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("cancel.fcad");
    let mut w = fixture(&path)?;
    let mut ui = Ui::new(&mut w);
    begin(&mut w, &mut ui, None);
    form(&mut w).xyz[1] = "30".into();
    cancel_changed(&mut w, &mut ui);
    begin(&mut w, &mut ui, Some(CopySource::Body(id(10))));
    let tab = w.sessions.tab();
    form(&mut w).xyz[0] = "22".into();
    let second = tmp.path().join("second.fcad");
    base(&second)?.close()?;
    w.open(&second);
    assert!(!w.creates.sketch.placement.active());
    w.switch(tab);
    assert_eq!(form(&mut w).xyz[0], "22");
    ui.settle(&mut w);
    let (address, result) = receive(&mut w.sessions, ui.preview.take().expect("input"));
    ui.press(&mut w, "Cancel", true);
    w.sessions.cancel_preview();
    assert!(
        w.sessions
            .finish_preview(address, result, |_| Ok(()))
            .is_none()
    );
    assert!(!w.sessions.dirty());
    Ok(())
}

#[test]
fn inch_literals_and_formulas_preserve_untouched_expressions() -> Result<()> {
    assert_eq!(
        crate::quantity::Inputs::default()
            .value("2", Unit::Inch, None)?
            .value(),
        50.8
    );
    let formula = Expression::new("width * 2", 50.8)?;
    assert_eq!(text(&formula, Unit::Inch), "width * 2");
    assert_eq!(
        crate::quantity::Inputs::default().value("width * 2", Unit::Inch, Some(&formula))?,
        formula
    );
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
fn picked_parallel_faces_preserve_the_gap_to_the_opposite_wall() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("align.fcad");
    let mut doc = base(&path)?;
    doc.write_changes(&block(10, 0., 20., 10.)?)?;
    doc.write_changes(&block(20, 30., 20., 25.)?)?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let picture = w.picture(&path)?;
    let mut ui = Ui::new(&mut w);
    begin(&mut w, &mut ui, None);
    for (body, z) in [(10, 10.), (20, 25.)] {
        let i = picture
            .catalogue
            .iter()
            .position(|e| matches!(e.item, SceneItem::Body(b) if b==id(body)))
            .expect("body");
        let hit = cap(&picture.snapshot, i, z);
        w.creates
            .sketch
            .placement
            .click(&w.scene, &picture.snapshot, hit, None);
    }
    let f = form(&mut w);
    let object = f.object;
    assert_eq!(f.method, Method::Align);
    let changes = f.changes()?;
    submit(&mut w, &mut ui);
    let model = w.picture(w.sessions.export_source().expect("source").path())?;
    let index = model
        .catalogue
        .iter()
        .position(|e| matches!(e.item,SceneItem::Body(b) if b==id(10)))
        .expect("moved");
    let (min, max) = model
        .snapshot
        .bounds_of(model.snapshot.pick_of(index).expect("id"))
        .expect("bounds");
    assert_eq!([min[2], max[2]], [15., 25.]);
    compare(&mut w, &path, &changes, object, 6, 2000.)
}

#[test]
fn missing_axis_names_the_field_and_a_new_pick_repairs_it() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("broken.fcad");
    let mut doc = base(&path)?;
    doc.write_changes(&block(10, 0., 20., 10.)?)?;
    let entity = ferritecad_document::EntityReference::new(ferritecad_document::ReferenceMeaning {
        producer: id(12),
        kind: ferritecad_document::EntityKind::Edge,
        digest: ferritecad_types::ContentHash::from_bytes([0; 32]),
        selection: ferritecad_document::Selection::One,
    });
    doc.write_changes(&[EditChange::AddFeature {
        object: id(13),
        body: id(10),
        name: Some("Tilt".into()),
        feature: FeatureAddition::MoveBody {
            motion: Motion::Rotate {
                axis: Ref::Model {
                    result: id(12),
                    entity,
                },
                angle: Expression::constant(0.2)?,
            },
        },
    }])?;
    doc.close()?;
    let Some(mut gpu) = crate::feature_input::tests::renderer() else {
        return Ok(());
    };
    let mut w = open(&path, Drawn::Native);
    enter(&mut w, id(13), ModelEdit::EditMove);
    let mut ui = Ui::new(&mut w);
    let scene = crate::sessions::tests::add_fillet::form_picking::live_scene(&mut gpu, &path);
    let input = crate::feature_input::tests::ready(&mut gpu, &mut w, &scene);
    let shown = input.scene(&scene);
    let p = &mut w.creates.sketch.placement;
    p.inspect(&w.sessions, &ui.ctx);
    let start = std::time::Instant::now();
    let check = p.references.as_ref().expect("read");
    while check.answer.get().is_none() {
        assert!(start.elapsed().as_secs() < 15);
        std::thread::yield_now();
    }
    let message = check
        .failure(p.form.as_ref().expect("edit"))
        .expect("broken");
    assert!(
        message.contains("Axis") && message.contains("Pick a replacement"),
        "{message}"
    );
    let s = shown.prepared.snapshot();
    let hit = crate::Hovered::Edge(s.edge_of(0, 0).expect("earlier edge"));
    assert_eq!(p.hover(shown, s, hit), hit);
    p.click(shown, s, hit, None);
    assert!(form(&mut w).problem.is_none());
    submit(&mut w, &mut ui);
    Ok(())
}

#[test]
fn the_saved_copy_and_its_source_match_cli() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("copy.fcad");
    let mut w = fixture(&path)?;
    let mut ui = Ui::new(&mut w);
    begin(&mut w, &mut ui, Some(CopySource::Feature(id(12))));
    let f = form(&mut w);
    f.xyz[0] = "30".into();
    let changes = f.changes()?;
    let object = f.object;
    submit(&mut w, &mut ui);
    compare(&mut w, &path, &changes, object, 6, 2000.)
}

#[test]
fn put_the_lower_support_on_the_top_face_of_another_body() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("stack.fcad");
    let mut doc = base(&path)?;
    doc.write_changes(&block(10, 0., 20., 10.)?)?;
    let placement =
        ferritecad_types::Transform::from_translation(ferritecad_types::Vec3::new(0., 0., 30.)?)?;
    doc.write_changes(&[EditChange::AddDatumPlane {
        object: id(2),
        name: None,
        plane: ferritecad_document::DatumPlane::Fixed { placement },
    }])?;
    let mut other = block(20, 0., 20., 25.)?;
    let EditChange::AddSketch { sketch, .. } = &mut other[0] else {
        return Err(CadError::input("Expected a sketch first."));
    };
    sketch.plane = id(2);
    doc.write_changes(&other)?;
    doc.close()?;
    let mut w = open(&path, Drawn::Native);
    let picture = w.picture(&path)?;
    let mut ui = Ui::new(&mut w);
    begin(&mut w, &mut ui, None);
    w.creates.sketch.placement.row(id(1));
    let i = picture
        .catalogue
        .iter()
        .position(|e| matches!(e.item,SceneItem::Body(b) if b==id(20)))
        .expect("support");
    let hit = cap(&picture.snapshot, i, 55.);
    w.creates
        .sketch
        .placement
        .click(&w.scene, &picture.snapshot, hit, None);
    let f = form(&mut w);
    let changes = f.changes()?;
    let object = f.object;
    submit(&mut w, &mut ui);
    at(&w, id(20), [0., 0., 30.], [20., 10., 55.])?;
    at(&w, id(10), [0., 0., 55.], [20., 10., 65.])?;
    compare(&mut w, &path, &changes, object, 6, 2000.)
}

#[test]
fn resize_accepts_shrinkage_and_reports_unequal_factors() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut w = fixture(&root.path().join("scale.fcad"))?;
    let mut ui = Ui::new(&mut w);
    w.tabs.model_navigation(w.sessions.tab()).selected = Some((id(10), None, None));
    ui.press(&mut w, "Scale…", false);
    ui.press(&mut w, "Compensate for shrinkage", true);
    ui.type_value(&mut w, "0 %", "1.5 %");
    let Motion::Scale { center, factors } = form(&mut w).motion()? else {
        unreachable!()
    };
    assert_eq!(center, ScaleCenter::Body);
    assert!(
        factors
            .iter()
            .all(|f| (f.value() - 1. / 0.985).abs() < 1e-12)
    );
    ui.press(&mut w, "Per axis", true);
    let labels = crate::sketch_mode::tests::widgets::text(&ui.settle(&mut w));
    assert!(labels.iter().any(|t| t.contains("ellipses")), "{labels:?}");
    Ok(())
}

#[test]
fn scale_preview_apply_undo_and_reopen_match_cli() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("initial.fcad");
    let saved = root.path().join("scaled.fcad");
    let mut w = fixture(&path)?;
    let mut ui = Ui::new(&mut w);
    let original = version(&w);
    w.tabs.model_navigation(w.sessions.tab()).selected = Some((id(10), None, None));
    ui.press(&mut w, "Scale…", false);
    ui.press(&mut w, "Compensate for shrinkage", true);
    ui.type_value(&mut w, "0 %", "1.5 %");
    let feature = form(&mut w).object;
    assert!(crate::sessions::preview::tests::compute(&mut w, &mut ui).is_some());
    assert_eq!(version(&w), original);
    w.sessions.cancel_preview();
    submit(&mut w, &mut ui);
    let scaled = version(&w);
    let tree = &w.scene.edit_source.as_ref().expect("part").model_tree;
    let row = tree.rows.iter().find(|r| r.id.0 == feature).expect("scale");
    assert_eq!(row.kind, "Scale");
    let k = 1. / 0.985_f32;
    at(
        &w,
        id(10),
        [10. * (1. - k), 5. * (1. - k), 5. * (1. - k)],
        [10. * (1. + k), 5. * (1. + k), 5. * (1. + k)],
    )?;
    w.step(true);
    assert_eq!(version(&w), original);
    at(&w, id(10), [0.; 3], [20., 10., 10.])?;
    w.step(false);
    assert_eq!(version(&w), scaled);
    assert!(
        w.save(ferritecad_jobs::SaveTarget::As(saved.clone()))
            .published
    );
    drop(w);
    let mut w = open(&saved, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    enter(&mut w, feature, ModelEdit::EditScale);
    assert_eq!(form(&mut w).method, Method::Scale);
    assert!(form(&mut w).changes()?.is_empty());
    ui.press(&mut w, "Per axis", true);
    ui.press(&mut w, "Origin", true);
    form(&mut w).xyz = ["150 %".into(), "0.75".into(), "2".into()];
    let changes = form(&mut w).changes()?;
    assert!(matches!(changes.as_slice(),[EditChange::SetMotion{object,..}] if *object==feature));
    submit(&mut w, &mut ui);
    at(&w, id(10), [0.; 3], [30., 7.5, 20.])?;
    compare(&mut w, &saved, &changes, feature, 6, 4500.)
}
