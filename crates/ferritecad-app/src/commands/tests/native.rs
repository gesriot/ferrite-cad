// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_kernel::OperationContext;
use ferritecad_scene::{SceneItem, Selection};
use ferritecad_types::ErrorKind;
use ferritecad_viewport::{
    Camera, EdgePickId, FacePickId, Hovered, Marked, StandardView, VertexPickId, Visibility,
};
use ferritecad_viewport_gpu::Renderer;
use std::sync::Arc;

pub(super) fn renderer() -> Result<Option<Renderer>> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(None);
    }
    match Renderer::new() {
        Ok(renderer) => Ok(Some(renderer)),
        Err(error) if error.kind() == ErrorKind::Unsupported => {
            ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

#[test]
fn native_gpu_faces_vertices_and_fillet_edges_select_their_producer_and_expand_it() -> Result<()> {
    let Some(mut renderer) = renderer()? else {
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    let path = root.path().join("three-bodies.fcad");
    let model = ferritecad_fixtures::live_model::write(&path)?;
    let (loaded, tab) =
        crate::sessions::open_for_view(root.path(), &path, &OperationContext::default())?;
    let source: ExtrudeEditSource = loaded.edit_source.expect("facts").into();
    let snapshot = Arc::new(loaded.snapshot);
    assert_eq!(snapshot.meshes().len(), 3);
    let prepared = renderer.prepare(Arc::clone(&snapshot))?;
    let mut camera = Camera::new();
    camera.resize(480, 480);
    camera.frame(snapshot.bounds().expect("bodies"))?;
    let mut face_rows = Vec::new();
    let mut picked_fillet = false;
    let mut picked_vertex = false;
    for (index, entry) in loaded.catalogue.iter().enumerate() {
        let SceneItem::Body(body) = entry.item else {
            panic!("native Body");
        };
        let mut visibility = Visibility::new(&snapshot);
        visibility.isolate(
            Marked::Definition(snapshot.pick_of(index).expect("body")),
            &snapshot,
        );
        let mut picked_face = false;
        for view in [StandardView::Top, StandardView::Front, StandardView::Left] {
            camera.look_from(view);
            let frame = renderer.render(
                &prepared,
                &camera,
                Marked::Nothing,
                Hovered::Nothing,
                &visibility,
            )?;
            for (x, y) in (0..frame.height()).flat_map(|y| (0..frame.width()).map(move |x| (x, y)))
            {
                let hit = frame.hit_at(x, y);
                let edge = loaded.edges.of(hit.edge(), &snapshot);
                let face = loaded.faces.of(hit.face(), &snapshot);
                let vertex = loaded.vertices.of(hit.vertex(), &snapshot);
                let want_face = !picked_face
                    && face.len() == 1
                    && hit.face() != FacePickId::NOTHING
                    && hit.edge() == EdgePickId::NOTHING
                    && hit.vertex() == VertexPickId::NOTHING;
                let want_edge = !picked_fillet
                    && edge.len() == 1
                    && hit.vertex() == VertexPickId::NOTHING
                    && edge.iter().any(|m| m.producer == model.first);
                let want_vertex = !picked_vertex && vertex.len() == 1;
                if !want_face && !want_edge && !want_vertex {
                    continue;
                }
                let selection = crate::selection_at(
                    hit,
                    &snapshot,
                    &loaded.faces,
                    &loaded.edges,
                    &loaded.vertices,
                );
                let meanings = match &selection {
                    Selection::Face(_) if want_face => {
                        picked_face = true;
                        face
                    }
                    Selection::Edge(_) if want_edge => {
                        picked_fillet = true;
                        edge
                    }
                    Selection::Vertex(_) if want_vertex => {
                        picked_vertex = true;
                        vertex
                    }
                    Selection::Nothing
                    | Selection::Definition(_)
                    | Selection::Face(_)
                    | Selection::Edge(_)
                    | Selection::Vertex(_) => continue,
                };
                assert_eq!(
                    meanings.len(),
                    1,
                    "ordinary native entity needs one meaning"
                );
                let row = picked_row(&source, &selection, &loaded.catalogue, &snapshot)
                    .expect("unique producer")
                    .expect("model row");
                assert_eq!(row, (meanings[0].producer, Some(body), None));
                let mut navigation = ferritecad_ui::ModelNavigation::default();
                navigation
                    .collapsed
                    .extend(source.model_tree.rows.iter().map(|r| r.id));
                select_row(&source, &mut navigation, row);
                assert_eq!(navigation.selected, Some(row));
                assert!(!navigation.collapsed.contains(&row));
                let mut parent = source
                    .model_tree
                    .rows
                    .iter()
                    .find(|r| r.id == row)
                    .expect("row")
                    .parent;
                while let Some(key) = parent {
                    assert!(!navigation.collapsed.contains(&key));
                    parent = source
                        .model_tree
                        .rows
                        .iter()
                        .find(|r| r.id == key)
                        .expect("parent")
                        .parent;
                }
                if matches!(selection, Selection::Face(_)) {
                    face_rows.push(row);
                }
            }
        }
        assert!(picked_face, "every Body has a picked face");
    }
    assert_eq!(face_rows.len(), 3);
    assert!(
        picked_fillet,
        "an edge created by Fillet selects that Fillet"
    );
    assert!(picked_vertex, "a picked vertex selects its producer");
    assert_eq!(
        picked_row(&source, &Selection::Nothing, &loaded.catalogue, &snapshot),
        Ok(None)
    );
    let definition = Selection::Definition(snapshot.pick_of(0).expect("definition"));
    assert_eq!(
        picked_row(&source, &definition, &[], &snapshot),
        Err("The selection belongs to an older picture.".into())
    );
    assert_eq!(
        picked_row(&source, &definition, &loaded.catalogue, &snapshot),
        Err("The selected entity has no stored meaning; the tree selection is unchanged.".into())
    );
    drop(tab);
    Ok(())
}

#[test]
fn native_gpu_imported_entity_selects_the_stored_import_object() -> Result<()> {
    let Some(mut renderer) = renderer()? else {
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    let path = root.path().join("import.fcad");
    let step = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/step/canonical/01-single-part.step");
    let outcome = ferritecad_jobs::import_step_document(
        &ferritecad_jobs::ImportStepRequest {
            source: &step,
            destination: &path,
            name: Some("Imported part"),
            existing: ferritecad_jobs::Existing::Keep {
                advice: "choose another output",
            },
        },
        ferritecad_occt::OcctKernel::new,
        ferritecad_occt::OcctKernel::import_step,
        &OperationContext::default(),
    )?;
    let ferritecad_jobs::StepImportOutcome::Published(import) = outcome else {
        panic!("supported import");
    };
    {
        use crate::sessions::tests::tabs::Drawn;
        use crate::sketch_mode::tests::{widgets, window};
        let mut w = window::open(&path, Drawn::Native);
        let mut ui = widgets::Ui::new(&mut w);
        let labels = widgets::text(&ui.settle(&mut w));
        assert!(
            labels
                .iter()
                .any(|s| s.starts_with("≈ ") && s.contains(" × ")),
            "{labels:?}"
        );
    }
    let (loaded, tab) =
        crate::sessions::open_for_view(root.path(), &path, &OperationContext::default())?;
    let mut source: ExtrudeEditSource = loaded.edit_source.expect("facts").into();
    let snapshot = Arc::new(loaded.snapshot);
    let prepared = renderer.prepare(Arc::clone(&snapshot))?;
    let mut camera = Camera::new();
    camera.resize(240, 240);
    camera.frame(snapshot.bounds().expect("import bounds"))?;
    let frame = renderer.render(
        &prepared,
        &camera,
        Marked::Nothing,
        Hovered::Nothing,
        &Visibility::new(&snapshot),
    )?;
    let hit = (0..frame.height())
        .flat_map(|y| (0..frame.width()).map(move |x| (x, y)))
        .map(|(x, y)| frame.hit_at(x, y))
        .find(|h| h.face() != FacePickId::NOTHING)
        .expect("imported face visible");
    let selection = crate::selection_at(
        hit,
        &snapshot,
        &loaded.faces,
        &loaded.edges,
        &loaded.vertices,
    );
    assert_eq!(
        picked_row(&source, &selection, &loaded.catalogue, &snapshot).expect("import object"),
        Some((import.object_id, None, None))
    );
    let mut record = source
        .objects
        .iter()
        .find(|o| o.id == import.object_id)
        .expect("stored import")
        .clone();
    record.id = ObjectId::new();
    source.model_tree.rows.clear();
    assert_eq!(
        picked_row(&source, &selection, &loaded.catalogue, &snapshot),
        Err("The producer is not in the displayed model tree.".into())
    );
    source.objects.push(record);
    assert_eq!(
        picked_row(&source, &selection, &loaded.catalogue, &snapshot),
        Err("Several import objects own this source; the tree selection is unchanged.".into())
    );
    source.objects.retain(|o| {
        !matches!(
            o.payload,
            ferritecad_document::ObjectPayload::ImportedStep(_)
        )
    });
    assert_eq!(
        picked_row(&source, &selection, &loaded.catalogue, &snapshot),
        Err("The selected import is no longer in the document.".into())
    );
    drop(tab);
    Ok(())
}

#[test]
fn section_of_a_step_assembly_keeps_all_four_copies_independent() -> Result<()> {
    let Some(mut renderer) = renderer()? else {
        return Ok(());
    };
    let root = tempfile::tempdir()?;
    let path = root.path().join("import.fcad");
    let step = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/step/canonical/03-nested-assembly.step");
    let outcome = ferritecad_jobs::import_step_document(
        &ferritecad_jobs::ImportStepRequest {
            source: &step,
            destination: &path,
            name: Some("Imported part"),
            existing: ferritecad_jobs::Existing::Keep {
                advice: "choose another output",
            },
        },
        ferritecad_occt::OcctKernel::new,
        ferritecad_occt::OcctKernel::import_step,
        &OperationContext::default(),
    )?;
    let ferritecad_jobs::StepImportOutcome::Published(_) = outcome else {
        panic!("supported import");
    };
    let (loaded, tab) =
        crate::sessions::open_for_view(root.path(), &path, &OperationContext::default())?;

    let scene = Arc::new(loaded.snapshot);
    assert_eq!((scene.meshes().len(), scene.draws().len()), (1, 4));
    let mut prepared = renderer.prepare(scene.clone())?;
    let mut camera = Camera::new();
    camera.resize(512, 512);
    let bounds = scene.bounds().expect("assembly");
    camera.frame(bounds)?;
    camera.look_from(StandardView::Top);
    camera.set_projection(ferritecad_viewport::Projection::Orthographic);
    let visible = Visibility::new(&scene);
    let (lo, hi) = scene.meshes()[0].bounds();
    let centre = std::array::from_fn::<_, 3, _>(|i| (lo[i] + hi[i]) * 0.5);
    let centres = scene
        .draws()
        .iter()
        .map(|draw| {
            let m = draw.transform;
            std::array::from_fn(|i| {
                f64::from(
                    m[i] * centre[0] + m[i + 4] * centre[1] + m[i + 8] * centre[2] + m[i + 12],
                )
            })
        })
        .collect::<Vec<[f64; 3]>>();
    let mut w = crate::sessions::tests::tabs::Window::new(
        crate::sessions::tests::tabs::Drawn::Native,
        None,
    );
    w.sessions.adopt(tab);
    let nav = w.tabs.model_navigation(w.sessions.tab());
    nav.picture = true;
    let ctx = egui::Context::default();
    w.scene.edit_source = loaded.edit_source.clone().map(Into::into);
    let sample = |renderer: &mut Renderer,
                  prepared: &ferritecad_viewport_gpu::PreparedSnapshot,
                  i: usize|
     -> Result<_> {
        let [x, y] = camera
            .project_point(centres[i])
            .expect("copy")
            .map(|v| v as u32);
        let (hit, draw) = renderer.placed_hit(prepared, &camera, &visible, x, y, 1.)?;
        assert_eq!(draw, Some(i));
        Ok(crate::dimension::target(
            hit,
            draw,
            &scene,
            &loaded.catalogue,
            &loaded.faces,
            &loaded.edges,
            &loaded.vertices,
        )
        .expect("placed element"))
    };
    w.sessions
        .measure_pick(Some(sample(&mut renderer, &prepared, 0)?), false, nav);
    for _ in 0..2000 {
        w.sessions.measure_selection(&w.scene, &scene, nav, &ctx);
        if nav.step_plane.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!((nav.step_plane.expect("STEP plane").offset.abs() - 20.).abs() < 1e-7);
    let section = |normal, offset| Some(ferritecad_viewport::SectionPlane { normal, offset });
    renderer.set_section(&mut prepared, section([0., 0., 1.], centres[0][2]))?;
    let cut = renderer.render_for_picking(&prepared, &camera, &visible)?;
    let mut colours = std::collections::HashSet::new();
    for &point in &centres {
        let [x, y] = camera.project_point(point).expect("copy").map(|v| v as u32);
        let hit = renderer.pointer_hit(&prepared, &camera, &visible, x, y, 1.)?;
        assert_eq!(hit, cut.hit_at(x, y));
        assert_eq!(Some(hit.definition()), scene.pick_of(0));
        assert_eq!(hit.face(), FacePickId::NOTHING);
        colours.insert(cut.colour_at(x, y));
    }
    assert_eq!(colours.len(), 4);
    for i in 0..2 {
        let target = sample(&mut renderer, &prepared, i)?;
        assert!(matches!(
            target,
            ferritecad_scene::ElementRef::Step { part: None, .. }
        ));
        assert_eq!(w.sessions.measure_pick(Some(target), i == 1, nav), i == 1);
    }
    for _ in 0..2000 {
        w.sessions.measure_selection(&w.scene, &scene, nav, &ctx);
        if nav.dimension.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert_eq!(nav.dimension.as_ref().expect("two copies").minimum, "10 mm");
    let mid = f64::from(bounds.0[0] + bounds.1[0]) * 0.5;
    renderer.set_section(&mut prepared, section([1., 0., 0.], mid))?;
    let half = renderer.render_for_picking(&prepared, &camera, &visible)?;
    for &point in &centres {
        let [x, y] = camera.project_point(point).expect("copy").map(|v| v as u32);
        assert_eq!(
            half.pick_at(x, y) != ferritecad_viewport::PickId::NOTHING,
            point[0] < mid
        );
    }
    Ok(())
}
