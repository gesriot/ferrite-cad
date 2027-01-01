// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_scene::EntityMeaning;

#[test]
fn a_face_with_several_meanings_cannot_supply_a_reference() {
    let v = DocumentVersion {
        document_id: ferritecad_types::DocumentId::new(),
        content: ferritecad_types::ContentHash::of_bytes(b"revision"),
    };
    let name = EntityMeaning {
        feature: id(3),
        producer: id(3),
        kind: SubShapeKind::Face,
        digest: ferritecad_types::ContentHash::of_bytes(b"first"),
        description: "top".into(),
    };
    let other = EntityMeaning {
        digest: ferritecad_types::ContentHash::of_bytes(b"second"),
        ..name.clone()
    };
    assert_eq!(
        Kind::Face.pick(
            Some(v),
            Some(v),
            Some(&[name, other]),
            ferritecad_ui::Language::English
        ),
        Err("the selected face has no single stored meaning".into())
    );
    assert_eq!(
        Kind::Face.pick(Some(v), Some(v), None, ferritecad_ui::Language::English),
        Err("select a face in the viewport first".into())
    );
}

#[test]
fn native_face_pixel_adds_its_stored_name_once_and_rejects_a_stale_scene() {
    if !native() {
        return;
    }
    let f = Fixture::new(Blank::Box);
    let mut w = open(&f.path, Drawn::Native);
    enter(&mut w, f.body, ModelEdit::Shell);
    let mut ui = Ui::new(&mut w);
    use crate::sketch_mode::tests::widgets::rect;
    let before = ui.settle(&mut w);
    assert!(text(&before).contains(&"Click a face in the viewport".into()));
    let hint = rect(&before, "Click a face in the viewport", false);
    let scene = w.picture(&path(&w)).expect("visible picture");
    let mut renderer = match crate::Renderer::new() {
        Ok(renderer) => renderer,
        Err(e) if e.kind() == ferritecad_types::ErrorKind::Unsupported => {
            ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let picture = std::sync::Arc::new(scene.snapshot);
    let prepared = renderer
        .prepare(picture.clone())
        .expect("upload the picture");
    w.input.resize(320, 320);
    w.input
        .frame(picture.bounds().expect("box bounds"))
        .expect("frame the box");
    let pixels = renderer
        .render(
            &prepared,
            w.input.camera(),
            Marked::Nothing,
            ferritecad_viewport::Hovered::Nothing,
            &ferritecad_viewport::Visibility::new(&picture),
        )
        .expect("render the pick buffer");
    let expected = [f.top.meaning, f.bottom.meaning, f.side.meaning];
    let (marked, meaning) = (0..pixels.height())
        .flat_map(|y| (0..pixels.width()).map(move |x| (x, y)))
        .find_map(|(x, y)| {
            let hit = pixels.hit_at(x, y);
            let selection =
                crate::selection_at(hit, &picture, &scene.faces, &scene.edges, &scene.vertices);
            let Marked::Face(face) = selection.marked() else {
                return None;
            };
            let [m] = scene.faces.of(face, &picture) else {
                return None;
            };
            expected
                .iter()
                .find(|r| r.producer == m.producer && r.digest == m.digest)
                .map(|r| (Marked::Face(face), *r))
        })
        .expect("a pixel inside a named face");
    let current = version(&w);
    let mut stale = current;
    stale.content = ferritecad_types::ContentHash::of_bytes(b"another revision");
    let Marked::Face(face) = marked else {
        panic!("face")
    };
    let choose = |w: &mut Window, shown| {
        let input = Kind::Face.pick(
            Some(shown),
            Some(current),
            Some(scene.faces.of(face, &picture)),
            ferritecad_ui::Language::English,
        );
        w.creates
            .sketch
            .picker()
            .expect("picker")
            .receive(Kind::Face, input);
    };
    choose(&mut w, stale);
    let after = ui.settle(&mut w);
    assert_eq!(hint, rect(&after, "Click a face in the viewport", false));
    assert!(
        text(&ui.settle(&mut w)).contains(
            &"the scene is older than the document; wait for the current scene".to_owned()
        )
    );
    assert!(
        w.creates
            .sketch
            .shells
            .form
            .as_ref()
            .expect("Shell draft")
            .faces
            .is_empty()
    );
    let label = w
        .scene
        .edit_source
        .as_ref()
        .expect("source")
        .model_tree
        .labels
        .geometry(
            meaning.producer,
            ferritecad_document::EntityKind::Face,
            meaning.digest,
        )
        .expect("face label")
        .to_owned();
    choose(&mut w, current);
    assert!(text(&ui.settle(&mut w)).contains(&label));
    choose(&mut w, current);
    assert!(!text(&ui.settle(&mut w)).contains(&label));
    choose(&mut w, current);
    assert!(text(&ui.settle(&mut w)).contains(&label));
    ui.type_value(&mut w, "1", "2");
    let req = request(&mut w, &mut ui, "Apply");
    let [
        EditChange::AddFeature {
            feature: FeatureAddition::Shell { faces, .. },
            ..
        },
    ] = &req.changes[..]
    else {
        panic!("Shell addition");
    };
    assert_eq!(
        faces.iter().map(|r| r.meaning).collect::<Vec<_>>(),
        [meaning]
    );
}

#[test]
fn a_saved_shell_takes_another_face_of_its_body() {
    if !native() {
        return;
    }
    let f = Fixture::new(Blank::Box);
    let mut w = f.saved(f.top, constant(1.));
    let mut renderer = match crate::Renderer::new() {
        Ok(renderer) => renderer,
        Err(e) if e.kind() == ferritecad_types::ErrorKind::Unsupported => {
            ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let accepted =
        crate::sessions::tests::add_fillet::form_picking::live_scene(&mut renderer, &path(&w));
    let input = crate::feature_input::tests::ready(&mut renderer, &mut w, &accepted);
    let scene = input.scene(&accepted);
    let picture = scene.prepared.snapshot();
    let side = (0..picture.meshes()[0].face_count())
        .filter_map(|i| picture.face_of(0, i))
        .find(|face| {
            matches!(scene.faces.of(*face, picture), [m] if m.digest == f.side.meaning.digest)
        })
        .expect("side face");
    let mut ui = Ui::new(&mut w);
    ui.settle(&mut w);
    let current = Some(version(&w));
    crate::edge_selection::update(
        &mut w.creates.sketch,
        scene,
        &w.sessions,
        true,
        false,
        [false; 2],
        [true; 2],
    );
    w.creates
        .sketch
        .picker()
        .expect("picker")
        .click(scene, current, Marked::Face(side));
    let after = text(&ui.settle(&mut w));
    let label = w
        .scene
        .edit_source
        .as_ref()
        .expect("source")
        .model_tree
        .labels
        .reference(f.side);
    assert!(after.contains(&label), "{after:?}");
}

#[test]
fn two_openings_click_through_the_rim_and_compare_apply_with_cli() {
    check_openings(false);
}

#[test]
fn consumed_shell_picks_a_cap_and_matches_cli() {
    check_openings(true);
}

fn check_openings(consumed: bool) {
    if !native() {
        return;
    }
    let Some(mut renderer) = crate::feature_input::tests::renderer() else {
        return;
    };
    let f = Fixture::new(Blank::Box);
    let mut doc = Document::open(&f.path).expect("blank");
    doc.write_changes(&[f.addition(
        id(20),
        vec![f.top, f.bottom],
        constant(1.),
        ShellDirection::Inward,
    )])
    .expect("open both caps");
    if consumed {
        crate::combine::tests::consume(&mut doc, id(1), f.body).expect("consume shell");
    }
    doc.close().expect("close");
    let mut w = open(&f.path, Drawn::Native);
    enter(&mut w, id(20), ModelEdit::EditShell);
    let original = version(&w);
    let accepted =
        crate::sessions::tests::add_fillet::form_picking::live_scene(&mut renderer, &path(&w));
    let input = crate::feature_input::tests::ready(&mut renderer, &mut w, &accepted);
    let scene = input.scene(&accepted);
    if consumed {
        assert_eq!(crate::combine::tests::visible(scene), [f.body]);
    }
    let picture = scene.prepared.snapshot();
    let mut camera = ferritecad_viewport::Camera::new();
    camera.resize(400, 400);
    camera.look_from(ferritecad_viewport::StandardView::Top);
    camera
        .frame(scene.visibility.bounds(picture).expect("box"))
        .expect("frame");
    let hit = renderer
        .pointer_hit(&scene.prepared, &camera, &scene.visibility, 200, 200, 1.)
        .expect("centre");
    let cap =
        crate::selection_at(hit, picture, &scene.faces, &scene.edges, &scene.vertices).marked();
    let Marked::Face(top) = cap else {
        panic!("opening")
    };
    assert_eq!(scene.faces.of(top, picture)[0].digest, f.top.meaning.digest);
    let side = (0..picture.face_count())
        .filter_map(|i| picture.face_of(0, i))
        .find(|id| matches!(scene.faces.of(*id,picture),[m] if m.digest==f.side.meaning.digest))
        .expect("side");
    let mut ui = Ui::new(&mut w);
    ui.settle(&mut w);
    let picker = w.creates.sketch.picker().expect("picker");
    for mark in [cap, Marked::Face(side)] {
        picker.click(scene, Some(original), mark);
    }
    ui.settle(&mut w);
    if consumed {
        let (address, step) = crate::sessions::preview::tests::receive(
            &mut w.sessions,
            ui.preview.take().expect("preview"),
        );
        w.sessions
            .finish_preview(address, step, |loaded| {
                let shown = input.preview_visibility(loaded);
                let visible: Vec<_> = loaded
                    .catalogue
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| shown.shows(*i, &loaded.snapshot))
                    .map(|(_, entry)| &entry.item)
                    .collect();
                assert_eq!(visible, [&ferritecad_scene::SceneItem::Body(f.body)]);
                Ok(())
            })
            .expect("preview of the edited shell");
        assert_eq!(version(&w), original);
    }
    let req = request(&mut w, &mut ui, "Apply");
    let [EditChange::SetFaces { faces, .. }] = &req.changes[..] else {
        panic!("only faces")
    };
    assert_eq!(
        faces.iter().map(|r| r.meaning).collect::<Vec<_>>(),
        [f.bottom.meaning, f.side.meaning]
    );
    f.peer(&req.changes, 0);
    assert!(apply(&mut w, req));
    assert_eq!(
        measure(&path(&w), id(20)),
        measure(&f.dir.path().join("peer.fcad"), id(20))
    );
    w.step(true);
    assert_eq!(version(&w), original);
}

#[test]
fn unavailable_input_keeps_the_opening_list_editable() {
    if !native() {
        return;
    }
    let Some(mut renderer) = crate::feature_input::tests::renderer() else {
        return;
    };
    let f = Fixture::new(Blank::Box);
    let mut d = Document::open(&f.path).expect("blank");
    d.write_changes(&[
        f.addition(id(20), vec![f.top], constant(100.), ShellDirection::Inward),
        f.addition(id(21), vec![f.side], constant(1.), ShellDirection::Inward),
    ])
    .expect("failed predecessor");
    d.close().expect("close");
    let mut w = open(&f.path, Drawn::Native);
    enter(&mut w, id(21), ModelEdit::EditShell);
    let accepted =
        crate::sessions::tests::add_fillet::form_picking::live_scene(&mut renderer, &f.path);
    let mut input = crate::feature_input::Input::default();
    let (address, reply) = crate::feature_input::tests::start(&mut input, &mut w, &accepted)
        .recv_timeout(std::time::Duration::from_secs(60))
        .expect("answer");
    input.finish(
        address,
        reply,
        &mut renderer,
        &accepted,
        ferritecad_ui::Language::English,
    );
    input.sync(
        &mut w.creates.sketch,
        &mut w.sessions,
        &accepted,
        ferritecad_ui::Language::English,
        |_, _| panic!("retried"),
    );
    let mut ui = Ui::new(&mut w);
    let labels = text(&ui.settle(&mut w));
    assert!(
        labels.iter().any(|s| s.contains("Cannot prepare")),
        "{labels:?}"
    );
    ui.press(&mut w, "Remove face", false);
    assert!(!text(&ui.settle(&mut w)).contains(&"Remove face".into()));
    assert!(!w.sessions.dirty());
}

#[test]
fn failed_shell_can_still_pick_on_the_last_successful_solid() {
    if !native() {
        return;
    }
    let Some(mut renderer) = crate::feature_input::tests::renderer() else {
        return;
    };
    let f = Fixture::new(Blank::Box);
    let mut w = f.saved(f.top, constant(100.));
    let scene =
        crate::sessions::tests::add_fillet::form_picking::live_scene(&mut renderer, &f.path);
    let input = crate::feature_input::tests::ready(&mut renderer, &mut w, &scene);
    let solid = input.scene(&scene).prepared.snapshot();
    assert_eq!(solid.face_count(), 6);
    let mut ui = Ui::new(&mut w);
    ui.settle(&mut w);
    ui.type_value(&mut w, "100", "1");
    let req = request(&mut w, &mut ui, "Apply");
    assert!(apply(&mut w, req));
}

#[test]
fn native_reference_index_distinguishes_the_back_of_the_box_and_a_stale_picture() {
    if !native() {
        return;
    }
    let f = Fixture::new(Blank::Box);
    let w = open(&f.path, Drawn::Native);
    let scene = w.picture(&path(&w)).expect("box");
    let snapshot = &scene.snapshot;
    let index =
        crate::references::Index::new(snapshot, &scene.faces, &scene.edges, &scene.vertices);
    let cylinder = Fixture::new(Blank::Cylinder);
    let changed = w.picture(&cylinder.path).expect("different picture");
    let other = w.picture(&path(&w)).expect("cold box");
    let labels = &scene.edit_source.as_ref().expect("model").model_tree.labels;
    let cold = &other
        .edit_source
        .as_ref()
        .expect("cold model")
        .model_tree
        .labels;
    for (face, prefix) in [
        (f.top, "Top of"),
        (f.bottom, "Bottom of"),
        (f.side, "Side of"),
    ] {
        let label = labels.reference(face);
        assert!(label.starts_with(prefix), "{label}");
        assert_eq!(label, cold.reference(face));
        let ru = crate::language::messages::geometry(ferritecad_ui::Language::Russian, &label);
        let expected = if face == f.top {
            "Верхняя грань"
        } else if face == f.bottom {
            "Нижняя грань"
        } else {
            "Боковая грань"
        };
        assert!(
            ru.starts_with(expected) && !ru.contains(" from ") && !ru.contains("Line "),
            "{label} -> {ru}"
        );
        assert_eq!(
            index.get(snapshot, face.meaning),
            Some(Marked::Face(face_in(&scene, face)))
        );
        assert_eq!(
            index.get(&other.snapshot, face.meaning),
            index.get(snapshot, face.meaning)
        );
        assert_eq!(index.get(&changed.snapshot, face.meaning), None);
    }
}
