// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::{
    DatumPlane, EditChange, EndCondition, Expression, FeatureAddition, SolidOperation,
};
use ferritecad_fixtures::datum_planes::{boss, circle};

#[test]
fn native_face_and_offset_sketches_follow_their_bodies_in_the_window_scene() {
    if !native() {
        return;
    }
    let f = fixture();
    let mut document = Document::open(&f.file).expect("document");
    let mut kernel = ferritecad_occt::OcctKernel::new().expect("kernel");
    let supported = boss(&document, &mut kernel).expect("support fixture");
    document.write_changes(&supported.changes).expect("boss");
    let (plane, sketch) = (ObjectId::new(), ObjectId::new());
    document
        .write_changes(&[
            EditChange::AddDatumPlane {
                object: plane,
                name: None,
                plane: DatumPlane::Offset {
                    from: supported.plane,
                    distance_mm: Expression::constant(10.).expect("offset"),
                },
            },
            EditChange::AddSketch {
                object: sketch,
                name: None,
                sketch: circle(plane, [45., 20.], 1.).expect("circle"),
            },
            EditChange::AddBody {
                object: ObjectId::new(),
                name: None,
                feature_object: ObjectId::new(),
                feature_name: None,
                feature: FeatureAddition::Extrude {
                    profile: sketch,
                    regions: vec![],
                    operation: SolidOperation::NewBody,
                    reversed: false,
                    end_condition: EndCondition::Blind {
                        distance: Expression::constant(2.).expect("height"),
                    },
                },
            },
        ])
        .expect("offset body");
    document.close().expect("close");
    let mut s = open(&f);
    let mut renderer = match ferritecad_viewport_gpu::Renderer::new() {
        Ok(renderer) => renderer,
        Err(e) if e.kind() == ferritecad_types::ErrorKind::Unsupported => {
            ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
            return;
        }
        Err(e) => panic!("renderer failed: {e}"),
    };
    for height in [12., 20.] {
        if height == 20. {
            apply_native(&mut s, f.feature, height);
        }
        let path = s
            .session
            .as_ref()
            .expect("session")
            .current()
            .path()
            .to_owned();
        let (tx, rx) = mpsc::channel();
        let worker = cold_scene(path, CancelToken::new(), move |scene| {
            tx.send(scene).expect("scene");
        });
        let scene = rx
            .recv_timeout(std::time::Duration::from_secs(120))
            .expect("worker")
            .expect("built scene");
        worker.join().expect("joined");
        assert!(scene.rebuild.all_built());
        for (id, z) in [(supported.sketch, height), (sketch, height + 10.)] {
            let presentation = scene
                .sketch_presentations
                .iter()
                .find(|p| p.sketch() == id)
                .expect("sketch presentation");
            let drawing = ferritecad_scene::sketch_drawing(presentation).expect("drawing");
            assert!(
                drawing
                    .strokes()
                    .iter()
                    .flat_map(|s| s.points())
                    .all(|p| (f64::from(p[2]) - z).abs() < 1e-5)
            );
        }
        let snapshot = Arc::new(scene.snapshot);
        let bounds = snapshot.bounds().expect("bounds");
        assert!((f64::from(bounds.1[2]) - (height + 12.)).abs() < 1e-5);
        let drawings = ferritecad_scene::sketch_drawings(&scene.sketch_presentations)
            .expect("window drawings");
        let plain = renderer
            .prepare(Arc::clone(&snapshot))
            .expect("upload bodies");
        let prepared = renderer
            .prepare(Arc::clone(&snapshot))
            .expect("upload bodies");
        let prepared = renderer
            .prepare_sketches(prepared, &drawings)
            .expect("upload sketches");
        let mut view = crate::ViewportInput::new();
        view.resize(320, 320);
        view.frame(bounds).expect("frame");
        let visibility = crate::Visibility::new(&snapshot);
        // A face-supported profile stays selectable through the boss it produced.
        let witness = scene
            .sketch_presentations
            .iter()
            .find(|p| p.sketch() == supported.sketch)
            .expect("boss profile")
            .curves()[0]
            .id();
        let accepted = crate::sketch::accepted::Accepted::new(None, scene.sketch_presentations);
        let mut camera = *view.camera();
        camera.resize(960, 720);
        camera.frame(bounds).expect("frame");
        assert!(camera.look_along([0., 0., 1.], [0., 1., 0.]));
        let pixel = camera
            .project_point([25., 20., height])
            .expect("boss centre");
        let (hit, _) = renderer
            .placed_hit(
                &plain,
                &camera,
                &visibility,
                pixel[0] as u32,
                pixel[1] as u32,
                1.,
            )
            .expect("solid in front");
        assert_ne!(hit.face(), ferritecad_viewport::FacePickId::NOTHING);
        assert_eq!(
            accepted.pick(&camera, pixel, 1.),
            Some((supported.sketch, Some(witness)))
        );
        let plain_frame = renderer
            .render(
                &plain,
                view.camera(),
                crate::Marked::Nothing,
                crate::Hovered::Nothing,
                &visibility,
            )
            .expect("bodies");
        let sketch_frame = renderer
            .render(
                &prepared,
                view.camera(),
                crate::Marked::Nothing,
                crate::Hovered::Nothing,
                &visibility,
            )
            .expect("sketches and bodies");
        assert_ne!(
            plain_frame.colour(),
            sketch_frame.colour(),
            "sketches change visible pixels"
        );
    }
}

#[test]
fn native_geometric_planes_supply_drawings_and_only_the_angle_has_a_value_slot() {
    use ferritecad_document::{
        DatumEnd, DatumReference as R, ExpressionSlot, ObjectPayload, SketchPointRef,
        SketchPointSelector,
    };
    if !native() {
        return;
    }
    let f = fixture();
    let mut d = Document::open(&f.file).expect("open plate");
    let (sketch, profile) = d
        .objects()
        .expect("objects")
        .into_iter()
        .find_map(|o| match o.payload {
            ObjectPayload::Sketch(p) => Some((o.id, p)),
            _ => None,
        })
        .expect("plate profile");
    let base = R::Plane {
        object: profile.plane,
    };
    let line = R::Curve {
        sketch,
        curve: profile.curves[0].id,
    };
    let points = [0, 1, 2].map(|i| R::Point {
        sketch,
        point: SketchPointRef {
            curve: profile.curves[i].id,
            at: SketchPointSelector::Start,
        },
    });
    let angle = ObjectId::new();
    let planes = [
        DatumPlane::Angle {
            base,
            line,
            angle: Expression::constant(0.5).expect("finite tilt"),
        },
        DatumPlane::Points {
            points: Box::new(points),
        },
        DatumPlane::Midplane {
            first: base,
            second: R::Plane { object: angle },
        },
        DatumPlane::Normal {
            curve: line,
            end: DatumEnd::End,
        },
    ];
    let mut pairs = vec![];
    let mut changes = vec![];
    for (i, plane) in planes.into_iter().enumerate() {
        let id = if i == 0 { angle } else { ObjectId::new() };
        let drawing = ObjectId::new();
        pairs.push((id, drawing));
        changes.extend([
            EditChange::AddDatumPlane {
                object: id,
                name: Some(format!("Support {i}")),
                plane,
            },
            EditChange::AddSketch {
                object: drawing,
                name: None,
                sketch: circle(id, [2., 1.], 1.).expect("circle"),
            },
        ]);
    }
    d.write_changes(&changes).expect("supports");
    d.close().expect("close");
    let s = open(&f);
    let path = s
        .session
        .as_ref()
        .expect("session")
        .current()
        .path()
        .to_owned();
    let (tx, rx) = mpsc::channel();
    let worker = cold_scene(path, CancelToken::new(), move |scene| {
        tx.send(scene).expect("send scene")
    });
    let scene = rx
        .recv_timeout(std::time::Duration::from_secs(120))
        .expect("receive scene")
        .expect("load scene");
    worker.join().expect("worker");
    assert!(scene.rebuild.all_built());
    let source = scene.edit_source.as_ref().expect("source");
    for (id, sketch) in pairs {
        let (_, frame) = scene
            .datum_planes
            .iter()
            .find(|(n, _)| *n == id)
            .expect("frame");
        let shown = scene
            .sketch_presentations
            .iter()
            .find(|p| p.sketch() == sketch)
            .expect("drawing");
        assert_eq!(shown.plane(), *frame);
        assert!(
            !ferritecad_scene::sketch_drawing(shown)
                .expect("strokes")
                .strokes()
                .is_empty()
        );
        let slots: Vec<_> = source
            .expression_slots
            .iter()
            .filter(|s| s.object == id)
            .map(|s| s.slot)
            .collect();
        assert_eq!(
            slots,
            if id == angle {
                vec![ExpressionSlot::DatumAngle]
            } else {
                vec![]
            }
        );
    }
}
