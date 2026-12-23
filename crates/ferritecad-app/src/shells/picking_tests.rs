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
        Kind::Face.pick(Some(v), Some(v), Some(&[name, other])),
        Err("the selected face has no single stored meaning".into())
    );
    assert_eq!(
        Kind::Face.pick(Some(v), Some(v), None),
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
    let label = format!("Extrude · face {:.6}", meaning.digest.to_string());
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
