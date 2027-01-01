// SPDX-License-Identifier: MIT
//! Resolve real pixels against a plate while a rounded result is displayed.
use super::*;
use crate::fillets::tests::{click, frame, painted, radius};
use ferritecad_kernel::{OperationContext, TessellationParams};
use ferritecad_viewport::{Camera, Hovered, Marked, PixelRect, StandardView, Visibility};

fn snapshot(path: &Path) -> ferritecad_scene::LoadedScene {
    let mut kernel = ferritecad_occt::OcctKernel::new().expect("kernel");
    ferritecad_scene::snapshot_of(
        path,
        &mut kernel,
        |k, bytes| k.import_step(bytes),
        &TessellationParams::default(),
        &OperationContext::default(),
    )
    .expect("scene")
}

pub(crate) fn live_scene(
    renderer: &mut crate::Renderer,
    path: &Path,
) -> crate::LiveScene<crate::PreparedSnapshot> {
    let loaded = snapshot(path);
    let picture = std::sync::Arc::new(loaded.snapshot);
    crate::LiveScene {
        // Preserve the accepted body counts and geometry labels used by the window.
        edit_source: loaded.edit_source.map(Into::into),
        document: Some(path.to_owned()),
        prepared: renderer.prepare(picture.clone()).expect("upload"),
        catalogue: loaded.catalogue,
        faces: loaded.faces,
        edges: loaded.edges,
        vertices: loaded.vertices,
        visibility: Visibility::new(&picture),
        selection: crate::Selection::Nothing,
        hovered: Hovered::Nothing,
        sketch_solves: loaded.sketch_solves,
        sketches: Default::default(),
    }
}

fn preview(
    ctx: &egui::Context,
    editor: &mut crate::sketch::Editor,
) -> crate::sessions::preview::Request {
    let mut out = ctx.run_ui(Default::default(), |ui| {
        editor.fillets.draw(ui, false, &mut editor.preview);
    });
    out.textures_delta.clear();
    editor.take_preview(true).expect("valid fillet")
}

#[test]
fn four_picks_remove_the_second_during_preview_and_apply_the_visible_list() {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return;
    }
    let mut renderer = match crate::Renderer::new() {
        Ok(renderer) => renderer,
        Err(e) if e.kind() == ferritecad_types::ErrorKind::Unsupported => {
            ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
            return;
        }
        Err(e) => panic!("renderer: {e}"),
    };
    let root = tempfile::tempdir().expect("directory");
    let path = root.path().join("plate.fcad");
    ferritecad_fixtures::write_plate(&path).expect("plate");
    let mut sessions = crate::cuts::tests::add_session::opened(&path);
    let reading = crate::sketch_facts::read(&path).expect("facts");
    let body = reading.fillet_bodies[0].body;
    let current = Some(reading.version);
    let scene = live_scene(&mut renderer, &path);
    let picture = scene.prepared.snapshot().clone();
    let mut camera = Camera::new();
    camera.resize(800, 800);
    camera.look_from(StandardView::Top);
    camera
        .frame(picture.bounds().expect("bounds"))
        .expect("frame");
    let mut editor = crate::sketch::Editor::default();
    assert!(editor.fillets.begin(&path, &reading, body));
    crate::edge_selection::update(
        &mut editor,
        &scene,
        &sessions,
        true,
        false,
        [false; 2],
        [true; 2],
    );
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, &mut editor.fillets, false);
    }
    radius(&ctx, &mut editor.fillets, "4");
    let points = [
        [30., 40., 10.],
        [60., 20., 10.],
        [30., 0., 10.],
        [0., 20., 10.],
    ];
    let pick =
        |renderer: &mut crate::Renderer, preview: Option<&crate::PreparedSnapshot>, point| {
            let [x, y] = camera.project_point(point).expect("on screen");
            let hit = renderer
                .pointer_hit(
                    scene.pictures(preview).pick,
                    &camera,
                    &scene.visibility,
                    x.round() as u32,
                    y.round() as u32,
                    1.,
                )
                .expect("patch");
            crate::selection_at(hit, &picture, &scene.faces, &scene.edges, &scene.vertices).marked()
        };
    let mut edges = Vec::new();
    for point in points {
        let mark = pick(&mut renderer, None, point);
        let Marked::Edge(id) = mark else {
            panic!("edge at {point:?}, got {mark:?}")
        };
        let names = scene.edges.of(id, &picture);
        edges.push(
            crate::edge_selection::Kind::Edge
                .pick(
                    current,
                    current,
                    Some(names),
                    ferritecad_ui::Language::English,
                )
                .expect("name")
                .reference,
        );
        editor
            .picker()
            .expect("picker")
            .click(&scene, current, mark);
        frame(&ctx, &mut editor.fillets, false);
    }
    let overlay = ctx.run_ui(Default::default(), |ui| {
        editor.picker().expect("picker").paint(
            ui.ctx(),
            &camera,
            PixelRect::new(0, 0, 800, 800),
            &picture,
            &scene.visibility,
            None,
        );
    });
    for point in points {
        let [x, y] = camera.project_point(point).expect("screen");
        let middle = egui::pos2(x as f32, y as f32);
        assert!(
            overlay.shapes.iter().any(
                |s| matches!(s.shape, egui::Shape::LineSegment { points: [a, b], stroke }
                    if stroke.width == 3.5 && a.lerp(b, 0.5).distance(middle) < 1.)
            ),
            "missing mark at {point:?}"
        );
    }
    // Hold back the result of the four-edge trial. Repainting the same
    // request, including after a rejected click, must never dispatch it twice.
    let now = std::time::Instant::now();
    let deadline = sessions
        .preview(Some(preview(&ctx, &mut editor)), now, |_, _| {
            panic!("debounce")
        })
        .expect("timer");
    let (tx, rx) = mpsc::channel();
    sessions.preview(
        Some(preview(&ctx, &mut editor)),
        deadline,
        move |address, result| {
            tx.send((address, result)).expect("reply");
        },
    );
    let (address, late) = rx
        .recv_timeout(std::time::Duration::from_secs(60))
        .expect("worker");
    let trial = late.as_ref().expect("rounded").scene().expect("candidate");
    let candidate = renderer
        .prepare(trial.snapshot.clone().into())
        .expect("upload");
    // A plane 1 mm under the top cuts the input right up to its
    // boundary. At the same pixel the rounded preview exposes a real face.
    let mut base = renderer.prepare(picture.clone()).expect("input");
    let mut candidate = candidate;
    let plane = Some(ferritecad_viewport::SectionPlane {
        normal: [0., 0., 1.],
        offset: 9.,
    });
    let mut top = camera;
    top.set_projection(ferritecad_viewport::Projection::Orthographic);
    let [x, y] = top
        .project_point([30., 0.6, 9.])
        .expect("rim")
        .map(|v| v as u32);
    for (model, cap) in [(&mut base, true), (&mut candidate, false)] {
        renderer.set_section(model, plane).expect("section");
        let frame = renderer
            .render_for_picking(model, &top, &Visibility::default())
            .expect("draw");
        let hit = frame.hit_at(x, y);
        assert_ne!(hit.definition(), ferritecad_viewport::PickId::NOTHING);
        assert_eq!(hit.face() == ferritecad_viewport::FacePickId::NOTHING, cap);
        renderer.set_section(model, None).expect("whole");
    }
    let mark = pick(&mut renderer, Some(&candidate), [30., 38., 9.]);
    editor
        .picker()
        .expect("picker")
        .click(&scene, current, mark);
    assert!(painted(
        &frame(&ctx, &mut editor.fillets, false),
        "Choose an edge"
    ));
    assert!(
        sessions
            .preview(Some(preview(&ctx, &mut editor)), deadline, |_, _| panic!(
                "duplicate trial"
            ))
            .is_none()
    );
    let mark = pick(&mut renderer, Some(&candidate), points[1]);
    editor
        .picker()
        .expect("picker")
        .click(&scene, current, mark);
    let remaining = preview(&ctx, &mut editor);
    assert_eq!(remaining, preview(&ctx, &mut editor));
    assert!(
        sessions
            .preview(Some(preview(&ctx, &mut editor)), deadline, |_, _| panic!(
                "debounce"
            ))
            .is_some()
    );
    assert!(
        sessions
            .finish_preview::<()>(address, late, |_| panic!("restored removed edge"))
            .is_none()
    );
    edges.remove(1);
    click(&ctx, &mut editor.fillets, "Apply");
    let request = editor.fillets.take_add_request().expect("three remaining");
    assert_eq!(remaining.changes, request.changes);
    let meanings = |list: &[ferritecad_document::EntityReference]| {
        list.iter().map(|e| e.meaning).collect::<Vec<_>>()
    };
    assert_eq!(meanings(&request.fillet().edges), meanings(&edges));
    let peer = root.path().join("peer.fcad");
    peer_add(
        &path,
        body,
        &EdgeFillet {
            edges,
            radius_mm: 4.,
        },
        &peer,
    );
    assert!(matches!(add(&mut sessions, &request), Edited::Show(_)));
    let applied = sessions.export_path().expect("applied");
    assert_allowlist(&path, &applied, body, &request.fillet());
    let mut map = BTreeMap::new();
    pair_fillets(&mut map, 1, &path, &applied, &path, &peer);
    same_model(&applied, &peer, &map, "three edge picks against CLI");
    let a = snapshot(&applied).snapshot;
    let b = snapshot(&peer).snapshot;
    assert_eq!(a.meshes()[0].vertices(), b.meshes()[0].vertices());
    assert_eq!(a.meshes()[0].indices(), b.meshes()[0].indices());
}

#[test]
fn clear_forms_19_three_rows_find_their_own_rounded_faces_in_both_directions() {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return;
    }
    let Some(mut renderer) = crate::feature_input::tests::renderer() else {
        return;
    };
    let root = tempfile::tempdir().expect("directory");
    let path = root.path().join("plate.fcad");
    ferritecad_fixtures::write_plate(&path).expect("plate");
    let mut sessions = crate::cuts::tests::add_session::opened(&path);
    let mut scene = live_scene(&mut renderer, &path);
    let reading = scene.edit_source.as_ref().expect("model");
    let mut editor = crate::sketch::Editor::default();
    assert!(
        editor
            .fillets
            .begin(&path, reading, reading.fillet_bodies[0].body)
    );
    crate::edge_selection::update(
        &mut editor,
        &scene,
        &sessions,
        true,
        false,
        [false; 2],
        [true; 2],
    );
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, &mut editor.fillets, false);
    }
    let mut inputs = Vec::new();
    for (i, xy) in [[0., 0.], [60., 0.], [60., 40.]].into_iter().enumerate() {
        let corner = crate::feature_tests::fixture_corner(reading, xy);
        inputs.push(corner.reference.meaning);
        editor.picker().expect("picker").receive(
            crate::edge_selection::Kind::Edge,
            Ok(crate::feature_facts::PickedEdge {
                reference: corner.reference,
                description: String::new(),
            }),
        );
        frame(&ctx, &mut editor.fillets, false);
        if i == 1 {
            radius(&ctx, &mut editor.fillets, "100");
            let (id, reply) =
                crate::sessions::preview::tests::receive(&mut sessions, preview(&ctx, &mut editor));
            assert!(sessions.finish_preview(id, reply, |_| Ok(())).is_none());
            radius(&ctx, &mut editor.fillets, "5");
        }
    }
    let (_id, reply) =
        crate::sessions::preview::tests::receive(&mut sessions, preview(&ctx, &mut editor));
    let trial = reply.as_ref().expect("preview").scene().expect("geometry");
    let feature = editor.fillets.feature().expect("fillet");
    let picker = editor.picker().expect("picker");
    picker.bind_rounds(feature, Some(trial));
    let snap = &trial.snapshot;
    let prepared = renderer
        .prepare(std::sync::Arc::new(snap.clone()))
        .expect("upload trial");
    let mut camera = Camera::new();
    camera.resize(480, 480);
    camera.frame(snap.bounds().expect("part")).expect("camera");
    camera.look_from(StandardView::Isometric);
    let image = renderer
        .render(
            &prepared,
            &camera,
            Marked::Nothing,
            Hovered::Nothing,
            &Visibility::new(snap),
        )
        .expect("trial pixels");
    for (i, meaning) in inputs.iter().enumerate() {
        let xy = [[0., 0.], [60., 0.], [60., 40.]][i];
        let (edge, face) = editor
            .picker()
            .expect("picker")
            .round_for_test(*meaning)
            .expect("visible round");
        let (lo, hi) = snap.bounds_of_face(face).expect("patch");
        for axis in 0..2 {
            assert!(
                lo[axis] <= xy[axis] + 0.01 && hi[axis] >= xy[axis] - 0.01,
                "mark on a different corner"
            );
        }
        let name = trial.faces.of(face, snap);
        assert_eq!(
            name[0].digest,
            ferritecad_scene::fillet_face_digest(feature, meaning.digest)
        );
        let input = scene.prepared.snapshot();
        assert_eq!(scene.edges.of(edge, input)[0].digest, meaning.digest);
        let hit = (0..image.height())
            .flat_map(|y| (0..image.width()).map(move |x| (x, y)))
            .map(|(x, y)| image.hit_at(x, y))
            .find(|hit| hit.face() == face)
            .expect("round on screen");
        let hover = editor.picker().expect("picker").round_input(snap, hit);
        assert_eq!(hover, Some(Hovered::Edge(edge)));
        let row = format!("{}. ", i + 1);
        let out = frame(&ctx, &mut editor.fillets, false);
        assert!(!painted(&out, "– missing"));
        let at = crate::fillets::tests::find(&out, &row).expect("numbered row");
        crate::fillets::tests::run(
            &ctx,
            &mut editor.fillets,
            vec![egui::Event::PointerMoved(at)],
            false,
        );
        assert_eq!(
            editor.picker().expect("picker").highlighted(),
            Some(Marked::Edge(edge))
        );
        scene.hovered = hover.expect("preview hover");
        crate::edge_selection::update(
            &mut editor,
            &scene,
            &sessions,
            true,
            false,
            [false; 2],
            [true; 2],
        );
        editor
            .picker()
            .expect("picker")
            .bind_rounds(feature, Some(trial));
        crate::fillets::tests::run(
            &ctx,
            &mut editor.fillets,
            vec![egui::Event::PointerGone],
            false,
        );
        assert_eq!(
            editor.picker().expect("picker").highlighted(),
            Some(Marked::Edge(edge))
        );
        scene.hovered = Hovered::Nothing;
        crate::edge_selection::update(
            &mut editor,
            &scene,
            &sessions,
            true,
            false,
            [false; 2],
            [true; 2],
        );
        editor
            .picker()
            .expect("picker")
            .bind_rounds(feature, Some(trial));
    }
}
