// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_viewport::SectionPlane;

const XY: SectionPlane = SectionPlane {
    normal: [0., 0., 1.],
    offset: 0.,
};

// A closed cube, optionally with a closed cylindrical cavity. Separate
// vertices on every face, including the end disks, as on a tessellated solid.
fn solid(parts: &[([f32; 3], f32)], void: bool) -> Mesh {
    let shape = ShapeHandle::new(SessionId::new(), 1);
    let mut mesh = Mesh {
        positions: vec![],
        indices: vec![],
        normals: vec![],
        faces: vec![],
        edges: None,
        topological_vertices: None,
    };
    let mut face = |points: &[[f32; 3]]| {
        let first = mesh.indices.len() as u32;
        let base = (mesh.positions.len() / 3) as u32;
        for &p in points {
            mesh.positions.extend(p);
            mesh.normals.extend([0., 0., 1.]);
        }
        for i in 2..points.len() as u32 {
            mesh.indices.extend([base, base + i - 1, base + i]);
        }
        mesh.faces.push(MeshFaceRange {
            face: SubShapeHandle::new(shape, SubShapeKind::Face, mesh.faces.len() as u64),
            first_index: first,
            index_count: mesh.indices.len() as u32 - first,
        });
    };
    for &(centre, r) in parts {
        for axis in 0..3 {
            for side in [-r, r] {
                face(&[[-r, -r], [r, -r], [r, r], [-r, r]].map(|[u, v]| {
                    let mut p = centre;
                    p[axis] += side;
                    p[(axis + 1) % 3] += u;
                    p[(axis + 2) % 3] += v;
                    p
                }));
            }
        }
    }
    if void {
        let ring = |z| {
            (0..128)
                .map(|i| {
                    let t = std::f32::consts::TAU * (i as f32) / 128.;
                    [4. * t.cos(), 4. * t.sin(), z]
                })
                .collect::<Vec<_>>()
        };
        let (a, b) = (ring(-6.), ring(6.));
        face(&a);
        face(&b);
        for i in 0..128 {
            let j = (i + 1) % 128;
            face(&[a[i], a[j], b[j], b[i]]);
        }
    }
    mesh
}

fn setup(
    renderer: &mut Renderer,
    meshes: &[Mesh],
    placements: &[(usize, Transform)],
) -> (ferritecad_viewport_gpu::PreparedSnapshot, Camera) {
    let mut builder = SnapshotBuilder::new();
    let parts: Vec<_> = meshes
        .iter()
        .map(|m| builder.add_mesh(m).expect("pack"))
        .collect();
    for (i, t) in placements {
        builder.place(parts[*i], None, t, [0.5; 3]).expect("place");
    }
    let snapshot = Arc::new(builder.build());
    let mut camera = Camera::new();
    camera.resize(640, 640);
    camera
        .frame(snapshot.bounds().expect("solid"))
        .expect("frame");
    camera.look_from(StandardView::Top);
    camera.set_projection(Projection::Orthographic);
    (renderer.prepare(snapshot).expect("upload"), camera)
}

fn cap(frame: &Frame, x: u32, y: u32) -> bool {
    let hit = frame.hit_at(x, y);
    hit.definition() != PickId::NOTHING && hit.face() == FacePickId::NOTHING
}

#[test]
fn the_cut_is_material_minus_the_cavity_and_owns_depth_in_both_pick_paths() {
    let mut renderer = renderer_or_skip!();
    let (mut scene, mut camera) = setup(
        &mut renderer,
        &[solid(&[([0.; 3], 10.)], true)],
        &[(0, Transform::IDENTITY)],
    );
    let visible = Visibility::default();
    let original = renderer
        .render_for_picking(&scene, &camera, &visible)
        .expect("original");
    let top = original.hit_at(320, 320).face();
    assert_ne!(top, FacePickId::NOTHING);
    for slope in [0., 0.5] {
        let plane = SectionPlane {
            normal: [slope, 0., 1.],
            offset: 0.,
        };
        renderer
            .set_section(&mut scene, Some(plane))
            .expect("slice");
        let frame = renderer
            .render_for_picking(&scene, &camera, &visible)
            .expect("cut");
        // Look squarely down the plane normal. A tilted cut elongates
        // both the rectangle and the ellipse by sec(theta).
        let mut square = camera;
        square.orbit(0., -(slope as f32).atan());
        let direct = renderer
            .render_for_picking(&scene, &square, &visible)
            .expect("normal view");
        let measured =
            pixels_of(&direct, cap).len() as f64 * f64::from(square.world_per_pixel()).powi(2);
        let area = (400. - 16. * std::f64::consts::PI) * (1. + slope * slope).sqrt();
        assert!(
            (measured - area).abs() < area * 0.012,
            "{slope}: {measured} vs {area}"
        );
        let x = 320 + (7. / camera.world_per_pixel()) as u32;
        assert!(cap(&frame, x, 320));
        let inner = frame.hit_at(320, 320).face();
        assert_ne!(inner, FacePickId::NOTHING);
        assert_ne!(inner, top);
        let [r, g, b, _] = frame.colour_at(x, 320).expect("inside");
        assert!(r > g && g > b);
        for projection in [Projection::Perspective, Projection::Orthographic] {
            camera.set_projection(projection);
            let full = renderer
                .render_for_picking(&scene, &camera, &visible)
                .expect("read");
            for px in [320, x] {
                let hit = renderer
                    .pointer_hit(&scene, &camera, &visible, px, 320, 2.)
                    .expect("pointer");
                assert_eq!(hit, full.hit_at(px, 320));
                assert_eq!(
                    hit.face(),
                    if px == 320 {
                        inner
                    } else {
                        FacePickId::NOTHING
                    }
                );
                assert_ne!(hit.definition(), PickId::NOTHING);
            }
        }
    }
    let plane = SectionPlane { offset: 2., ..XY };
    renderer
        .set_section(&mut scene, Some(plane.flipped()))
        .expect("flip");
    let reverse = renderer
        .render_for_picking(&scene, &camera, &visible)
        .expect("reverse");
    assert_eq!(reverse.hit_at(320, 320).face(), top);
    assert_eq!(plane.flipped().distance([0., 0., 2.]), 0.);
    renderer.set_section(&mut scene, None).expect("off");
    let restored = renderer
        .render_for_picking(&scene, &camera, &visible)
        .expect("whole");
    assert_eq!(original.colour(), restored.colour());
}

#[test]
fn nested_and_intersecting_caps_have_a_single_owner_even_at_an_angle() {
    let mut renderer = renderer_or_skip!();
    let small = solid(&[([0.; 3], 4.)], false);
    let large = solid(&[([0.; 3], 10.)], false);
    for dx in [0., 8.] {
        let (mut scene, mut camera) = setup(
            &mut renderer,
            &[small.clone(), large.clone()],
            &[(0, moved(dx, 0., 0.)), (1, Transform::IDENTITY)],
        );
        renderer.set_section(&mut scene, Some(XY)).expect("section");
        camera.look_from(StandardView::Isometric);
        let mut visibility = Visibility::new(scene.snapshot());
        let inner = scene.snapshot().pick_of(0).expect("inner");
        let outer = scene.snapshot().pick_of(1).expect("outer");
        let [x, y] = camera
            .project_point([dx - 1., 0., 0.])
            .expect("overlap")
            .map(|x| x as u32);
        let frame = renderer
            .render_for_picking(&scene, &camera, &visibility)
            .expect("overlap");
        for i in x - 10..=x + 10 {
            for j in y - 10..=y + 10 {
                assert_eq!(frame.pick_at(i, j), inner);
                assert!(cap(&frame, i, j));
            }
        }
        let hit = renderer
            .pointer_hit(&scene, &camera, &visibility, x, y, 1.)
            .expect("tool");
        assert_eq!(hit.definition(), inner);
        assert!(visibility.hide(Marked::Definition(inner), scene.snapshot()));
        let bare = renderer
            .render_for_picking(&scene, &camera, &visibility)
            .expect("outer");
        assert_eq!(bare.pick_at(x, y), outer);
        assert_ne!(frame.colour_at(x, y), bare.colour_at(x, y));
    }
}

#[test]
fn a_mirrored_placement_and_two_islands_never_bridge_the_gap() {
    let mut renderer = renderer_or_skip!();
    let reflection = Transform::from_rows([[-1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.]])
        .expect("mirror");
    let (mut scene, camera) = setup(
        &mut renderer,
        &[solid(&[([-6., 0., 0.], 4.), ([6., 0., 0.], 4.)], false)],
        &[(0, reflection)],
    );
    let visible = Visibility::default();
    for (normal, offset, expected) in [
        ([0., 0., 1.], 0., 128.),
        ([0., 0., 1.], -4., 0.),
        ([0., 0., 1.], 4., 0.),
        ([0., 0., 1.], -5., 0.),
        ([0., 0., 1.], 5., 0.),
        // Through two opposite edges of both boxes.
        ([0., 1., 1.], 0., 128.),
        // Through a vertex of the left box. The projected cut is half a square.
        ([1., 1., 1.], -10., 32.),
    ] {
        renderer
            .set_section(&mut scene, Some(SectionPlane { normal, offset }))
            .expect("slice");
        let frame = renderer
            .render_for_picking(&scene, &camera, &visible)
            .expect("draw");
        let measured = pixels_of(&frame, cap).len() as f32 * camera.world_per_pixel().powi(2);
        assert!(
            (measured - expected).abs() < 2.,
            "{normal:?} {offset}: {measured}"
        );
        assert_eq!(frame.pick_at(320, 320), PickId::NOTHING);
        if normal == XY.normal {
            let x = 320 + (6. / camera.world_per_pixel()) as u32;
            assert_eq!(frame.pick_at(x, 320) == PickId::NOTHING, offset <= -4.);
            assert_eq!(
                renderer
                    .pointer_hit(&scene, &camera, &visible, x, 320, 1.)
                    .expect("pick"),
                frame.hit_at(x, 320)
            );
        }
    }
}

#[test]
fn a_cap_covers_the_coplanar_face_of_an_overlapping_body() {
    let mut renderer = renderer_or_skip!();
    let (mut scene, mut camera) = setup(
        &mut renderer,
        &[
            solid(&[([0., 0., -4.], 4.)], false),
            solid(&[([0.; 3], 10.)], false),
        ],
        &[(0, Transform::IDENTITY), (1, Transform::IDENTITY)],
    );
    // The top of the small box lies on the plane, so it has no cap.
    renderer.set_section(&mut scene, Some(XY)).expect("section");
    let outer = scene.snapshot().pick_of(1).expect("outer");
    let visible = Visibility::default();
    for view in [StandardView::Isometric, StandardView::Top] {
        camera.look_from(view);
        let [x, y] = camera
            .project_point([0.; 3])
            .expect("middle")
            .map(|v| v as u32);
        let frame = renderer
            .render_for_picking(&scene, &camera, &visible)
            .expect("overlap");
        for i in x - 40..=x + 40 {
            for j in y - 20..=y + 20 {
                assert_eq!(frame.pick_at(i, j), outer, "{i} {j}");
                assert!(cap(&frame, i, j));
            }
        }
        let hit = renderer
            .pointer_hit(&scene, &camera, &visible, x, y, 2.)
            .expect("pointer");
        assert_eq!(hit.definition(), outer);
        assert_eq!(hit.face(), FacePickId::NOTHING);
    }
}

#[test]
fn a_discarded_half_tints_only_the_window_and_never_owns_a_pick() {
    let mut renderer = renderer_or_skip!();
    let (input, camera) = setup(
        &mut renderer,
        &[solid(&[([0.; 3], 10.)], false)],
        &[(0, Transform::IDENTITY)],
    );
    let (mut preview, _) = setup(
        &mut renderer,
        &[solid(&[([0.; 3], 4.)], false)],
        &[(0, Transform::IDENTITY)],
    );
    let visible = Visibility::default();
    let colour = |r: &mut Renderer, p: &ferritecad_viewport_gpu::PreparedSnapshot| {
        let image = r
            .draw_window_image(
                p,
                &camera,
                Marked::Nothing,
                Hovered::Nothing,
                &visible,
                (640, 640),
                PixelRect::new(0, 0, 640, 640),
            )
            .expect("draw");
        [200, 320, 440].map(|x| image.colour_at(x, 320).expect("inside"))
    };
    let original = colour(&mut renderer, &preview);
    let hits = |r: &mut Renderer, p: &ferritecad_viewport_gpu::PreparedSnapshot| {
        let frame = r.render_for_picking(p, &camera, &visible).expect("read");
        [200, 320, 440].map(|x| frame.hit_at(x, 320).definition())
    };
    let picked = hits(&mut renderer, &preview);
    assert_eq!(picked[0], PickId::NOTHING);
    let left = SectionPlane {
        normal: [1., 0., 0.],
        offset: 0.,
    };
    for (plane, tint, clear) in [(left, 0, 2), (left.flipped(), 2, 0)] {
        renderer
            .set_ghost(&mut preview, &input, Some((0, plane)))
            .expect("half");
        let shown = colour(&mut renderer, &preview);
        assert_ne!(shown[tint], original[tint]);
        assert_eq!(shown[clear], original[clear]);
        assert_eq!(hits(&mut renderer, &preview), picked);
    }
    renderer
        .set_ghost(&mut preview, &input, None)
        .expect("remove");
    assert_eq!(colour(&mut renderer, &preview), original);
}

#[test]
fn an_overlapping_copy_does_not_hide_triangles_of_a_discarded_side() {
    let mut renderer = renderer_or_skip!();
    let mut cube = || {
        setup(
            &mut renderer,
            &[solid(&[([0.; 3], 10.)], false)],
            &[(0, Transform::IDENTITY)],
        )
    };
    let (input, mut camera) = cube();
    let (mut preview, _) = cube();
    camera.look_from(StandardView::Isometric);
    camera.set_projection(Projection::Perspective);
    let draw = |r: &mut Renderer, p: &ferritecad_viewport_gpu::PreparedSnapshot| {
        r.draw_window_image(
            p,
            &camera,
            Marked::Nothing,
            Hovered::Nothing,
            &Visibility::default(),
            (640, 640),
            PixelRect::new(0, 0, 640, 640),
        )
        .expect("draw")
    };
    let original = draw(&mut renderer, &preview);
    renderer
        .set_ghost(&mut preview, &input, Some((0, XY.flipped())))
        .expect("upper half");
    let shown = draw(&mut renderer, &preview);
    for i in -8..=8 {
        let along = f64::from(i);
        for j in 1..=8 {
            let z = f64::from(j);
            for point in [[10., along, z], [along, -10., z]] {
                let [x, y] = camera
                    .project_point(point)
                    .expect("visible")
                    .map(|a| a as u32);
                assert_ne!(
                    shown.colour_at(x, y),
                    original.colour_at(x, y),
                    "untinted sample at {point:?}"
                );
            }
        }
    }
}
