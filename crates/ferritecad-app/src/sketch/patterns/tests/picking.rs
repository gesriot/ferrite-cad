// SPDX-License-Identifier: MIT
use super::*;
use crate::edge_selection::Kind::Edge;
use ferritecad_scene::EntityMeaning;
use ferritecad_viewport::{Hovered, Marked, Visibility};

fn circular_input(path: &Path) -> Result<BTreeSet<ContentHash>> {
    let mut doc = Document::create(path)?;
    base(&mut doc, circle(id(1), [0., 0.], 30.)?, 5.)?;
    drill(&mut doc, [20., 0.], 2.)?;
    let mut k = OcctKernel::new()?;
    let built = ferritecad_eval::rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let base = &built.topology().features[&id(3)];
    let rims = base
        .topology
        .entities(SubShapeKind::Edge)
        .filter(|e| k.pattern_axis(*e, false).is_err() && k.pattern_axis(*e, true).is_ok())
        .map(|e| base.entities[&e].digest)
        .collect();
    built.release_all(&mut k);
    doc.close()?;
    Ok(rims)
}

#[test]
fn native_rim_pixel_roundtrips_as_a_circular_axis_and_matches_the_cold_cli() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("disc.fcad");
    let rims = circular_input(&path)?;
    assert_eq!(rims.len(), 2);
    let (mut w, mut ui) = open_form(&path, id(2), ModelEdit::Pattern);
    add_source(&mut w, &mut ui, id(6));
    ui.press(&mut w, "Circular", true);
    ui.press(&mut w, "Selected edge", true);
    let scene = w.picture(&current(&w))?;
    let mut renderer = match crate::Renderer::new() {
        Ok(renderer) => renderer,
        Err(e) if e.kind() == ferritecad_types::ErrorKind::Unsupported => {
            ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    let picture = std::sync::Arc::new(scene.snapshot);
    let prepared = renderer.prepare(picture.clone())?;
    w.input.resize(320, 320);
    w.input.frame(picture.bounds().expect("disk bounds"))?;
    let pixels = renderer.render(
        &prepared,
        w.input.camera(),
        Marked::Nothing,
        Hovered::Nothing,
        &Visibility::new(&picture),
    )?;
    let names = (0..pixels.height())
        .flat_map(|y| (0..pixels.width()).map(move |x| (x, y)))
        .find_map(|(x, y)| {
            let selection = crate::selection_at(
                pixels.hit_at(x, y),
                &picture,
                &scene.faces,
                &scene.edges,
                &scene.vertices,
            );
            let Marked::Edge(edge) = selection.marked() else {
                return None;
            };
            let names = scene.edges.of(edge, &picture);
            let [m] = names else { return None };
            (m.producer == id(3) && rims.contains(&m.digest)).then_some(names)
        })
        .expect("one visible outer rim of the uncut disk");
    let v = Some(version(&w));
    w.creates
        .sketch
        .patterns
        .picker()
        .expect("edge picker")
        .receive(
            Edge,
            Edge.pick(v, v, Some(names), ferritecad_ui::Language::English),
        );
    ui.settle(&mut w);
    ui.type_value(&mut w, "2", "6");
    let req = request(&mut w, &mut ui, "Apply");
    let [
        EditChange::AddFeature {
            feature:
                FeatureAddition::Pattern {
                    transform:
                        PatternTransform::Circular {
                            axis: PatternAxis::Edge { reference },
                            ..
                        },
                    ..
                },
            ..
        },
    ] = req.changes[..]
    else {
        panic!("one circular edge pattern")
    };
    let meaning = ReferenceMeaning {
        producer: id(3),
        kind: EntityKind::Edge,
        digest: names[0].digest,
        selection: Selection::One,
    };
    assert_eq!(reference.meaning, meaning);
    let object = req.changes[0].object();
    compare(
        &path,
        &mut w,
        req,
        hole(),
        PatternTransform::Circular {
            axis: PatternAxis::Edge { reference },
            reversed: false,
            count: constant(6.),
            angle: constant(TAU),
        },
        4380. * PI,
        44,
    )?;
    assert_eq!(
        payload(&path.with_extension("saved.fcad"), object)?.edge(),
        Some(&reference)
    );
    enter(&mut w, object, ModelEdit::EditPattern);
    ui.press(&mut w, "Reversed", true);
    let edit = request(&mut w, &mut ui, "Apply");
    assert_eq!(
        edit.changes,
        [EditChange::SetPatternGeometry {
            object,
            geometry: PatternGeometry::Circular {
                axis: PatternAxis::Edge { reference },
                reversed: true,
            },
        }]
    );
    Ok(())
}

#[test]
fn native_stale_and_ambiguous_edge_picks_cannot_supply_a_direction() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("plate.fcad");
    plate(&path, 60.)?.close()?;
    let (mut w, mut ui) = open_form(&path, id(2), ModelEdit::Pattern);
    ui.press(&mut w, "Selected edge", true);
    let v = version(&w);
    let mut stale = v;
    stale.content = ContentHash::of_bytes(b"another version");
    let name = EntityMeaning {
        feature: id(6),
        producer: id(3),
        kind: SubShapeKind::Edge,
        digest: ContentHash::of_bytes(b"first"),
        description: "straight".into(),
    };
    let other = EntityMeaning {
        digest: ContentHash::of_bytes(b"second"),
        ..name.clone()
    };
    for (shown, names, expected) in [
        (
            stale,
            vec![name.clone()],
            "the scene is older than the document; wait for the current scene",
        ),
        (
            v,
            vec![name, other],
            "the selected edge has no single stored meaning",
        ),
    ] {
        w.creates
            .sketch
            .patterns
            .picker()
            .expect("edge picker")
            .receive(
                Edge,
                Edge.pick(
                    Some(shown),
                    Some(v),
                    Some(&names),
                    ferritecad_ui::Language::English,
                ),
            );
        ui.settle(&mut w);
        assert!(text(&ui.settle(&mut w)).contains(&expected.to_owned()));
        let draft = w.creates.sketch.patterns.form.as_ref().expect("draft");
        assert!(draft.edge.is_none());
        assert!(draft.geometry(ferritecad_ui::Language::English).is_err());
    }
    Ok(())
}

#[test]
fn a_saved_pattern_takes_an_edge_of_its_body() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("saved.fcad");
    let (mut w, mut ui) = saved(
        &path,
        &[EditChange::AddFeature {
            object: id(8),
            body: id(2),
            name: None,
            feature: FeatureAddition::Pattern {
                source: hole(),
                transform: linear(X, 2.),
            },
        }],
    )?;
    let mut renderer = match crate::Renderer::new() {
        Ok(renderer) => renderer,
        Err(e) if e.kind() == ferritecad_types::ErrorKind::Unsupported => {
            ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    let accepted =
        crate::sessions::tests::add_fillet::form_picking::live_scene(&mut renderer, &current(&w));
    let input = crate::feature_input::tests::ready(&mut renderer, &mut w, &accepted);
    let scene = input.scene(&accepted);
    let picture = scene.prepared.snapshot();
    let edge = (0..picture.meshes()[0].edge_count().expect("edges"))
        .filter_map(|i| picture.edge_of(0, i))
        .find(|edge| scene.edges.of(*edge, picture).len() == 1)
        .expect("named edge");
    ui.press(&mut w, "Selected edge", true);
    crate::edge_selection::update(
        &mut w.creates.sketch,
        scene,
        &w.sessions,
        true,
        false,
        [false; 2],
        [true; 2],
    );
    let shown = Some(version(&w));
    w.creates
        .sketch
        .picker()
        .expect("picker")
        .click(scene, shown, Marked::Edge(edge));
    let after = text(&ui.settle(&mut w));
    let form = w.creates.sketch.patterns.form.as_ref().expect("draft");
    assert!(form.edge.is_some(), "{after:?}");
    Ok(())
}
