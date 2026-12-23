// SPDX-License-Identifier: MIT
//! Compare the light in the inspection pass and the marks on the display.

use super::*;
use ferritecad_viewport::{Projection, StandardView};

fn cube_renderer() -> Option<Renderer> {
    match Renderer::new() {
        Ok(renderer) => Some(renderer),
        Err(error) if error.kind() == ErrorKind::Unsupported => {
            ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
            None
        }
        Err(error) => panic!("a renderer failed after adapter discovery: {error}"),
    }
}

fn shaded_cube() -> Arc<RenderSnapshot> {
    let shape = ShapeHandle::new(SessionId::new(), 1);
    let mut mesh = Mesh {
        positions: Vec::new(),
        normals: Vec::new(),
        indices: Vec::new(),
        faces: Vec::new(),
        edges: None,
        topological_vertices: None,
    };
    for face in 0..6 {
        let axis = (face / 2) as usize;
        let sign = if face % 2 == 0 { 1. } else { -1. };
        let mut normal = [0.; 3];
        normal[axis] = sign;
        for (x, y) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
            let mut point = normal;
            point[(axis + 1) % 3] = x;
            point[(axis + 2) % 3] = y * sign;
            mesh.positions.extend(point);
            mesh.normals.extend(normal);
        }
        mesh.indices
            .extend([0, 1, 2, 0, 2, 3].map(|i| face as u32 * 4 + i));
        mesh.faces.push(MeshFaceRange {
            face: SubShapeHandle::new(shape, SubShapeKind::Face, face),
            first_index: face as u32 * 6,
            index_count: 6,
        });
    }
    let mut builder = SnapshotBuilder::new();
    let shape = builder.add_mesh(&mesh).expect("pack the six faces");
    builder
        .place(shape, None, &Transform::IDENTITY, [0.8; 3])
        .expect("place cube");
    Arc::new(builder.build())
}

#[test]
fn the_light_follows_the_camera_and_separates_isometric_cube_faces() {
    use StandardView::{Back, Bottom, Front, Isometric, Left, Right, Top};

    let Some(mut renderer) = cube_renderer() else {
        return;
    };
    let snapshot = shaded_cube();
    let mut camera = Camera::new();
    camera.resize(160, 160);
    camera.frame(snapshot.bounds().expect("cube")).expect("fit");
    let prepared = renderer.prepare(snapshot).expect("upload");
    let mut draw = |camera: &Camera| {
        renderer
            .render(
                &prepared,
                camera,
                Marked::Nothing,
                Hovered::Nothing,
                &Visibility::default(),
            )
            .expect("draw cube")
    };
    for projection in [Projection::Perspective, Projection::Orthographic] {
        camera.set_projection(projection);
        let mut seen = Vec::new();
        let mut levels = Vec::new();
        for view in [Front, Back, Left, Right, Top, Bottom] {
            camera.look_from(view);
            let frame = draw(&camera);
            let face = frame.hit_at(80, 80).face();
            assert_ne!(face, FacePickId::NOTHING);
            assert!(!seen.contains(&face));
            seen.push(face);
            levels.push(frame.colour_at(80, 80).expect("centre")[1]);
        }
        assert!(
            levels[0] > 140 && levels.iter().all(|v| v.abs_diff(levels[0]) <= 1),
            "{levels:?}"
        );

        camera.look_from(Isometric);
        let frame = draw(&camera);
        let mut counts = [0; 256];
        for y in 0..160 {
            for x in 0..160 {
                if frame.hit_at(x, y).face() != FacePickId::NOTHING {
                    let [r, g, b, _] = frame.colour_at(x, y).expect("inside");
                    if r == g && g == b && g > 0 {
                        counts[usize::from(g)] += 1;
                    }
                }
            }
        }
        let levels = (0..256).filter(|&v| counts[v] > 100).collect::<Vec<_>>();
        assert_eq!(levels.len(), 3, "{levels:?}");
        assert!(
            levels.windows(2).all(|pair| pair[1] - pair[0] > 20),
            "{levels:?}"
        );
    }
}

#[test]
fn the_marked_top_of_the_cube_stands_out_against_both_sides_and_black() {
    let Some(mut renderer) = cube_renderer() else {
        return;
    };
    let snapshot = shaded_cube();
    let mut camera = Camera::new();
    camera.resize(160, 160);
    camera.frame(snapshot.bounds().expect("cube")).expect("fit");
    camera.look_from(StandardView::Isometric);
    let prepared = renderer.prepare(snapshot).expect("upload");
    let top = prepared.snapshot().face_of(0, 4).expect("positive Z");
    for projection in [Projection::Perspective, Projection::Orthographic] {
        camera.set_projection(projection);
        let ids = renderer
            .render(
                &prepared,
                &camera,
                Marked::Nothing,
                Hovered::Nothing,
                &Visibility::default(),
            )
            .expect("cube identities");
        // Use the centre of each projected face, away from ink and silhouette pixels.
        let centres = [4, 0, 3].map(|ordinal| {
            let face = prepared
                .snapshot()
                .face_of(0, ordinal)
                .expect("visible face");
            let (mut sx, mut sy, mut n) = (0, 0, 0);
            for y in 0..160 {
                for x in 0..160 {
                    if ids.hit_at(x, y).face() == face {
                        sx += x;
                        sy += y;
                        n += 1;
                    }
                }
            }
            assert!(n > 100);
            let (x, y) = (sx / n, sy / n);
            assert_eq!(ids.hit_at(x, y).face(), face);
            ((160 * y + x) * 4) as usize
        });
        use wgpu::TextureFormat::{Bgra8Unorm, Bgra8UnormSrgb};
        for format in [Bgra8Unorm, Bgra8UnormSrgb] {
            let mut levels = |selection, hover| {
                let pixels =
                    marked_pixels(&mut renderer, &prepared, &camera, format, selection, hover);
                centres.map(|i| pixels[i + 1])
            };
            let normal = levels(Marked::Nothing, Hovered::Nothing);
            let selected = levels(Marked::Face(top), Hovered::Nothing);
            let hovered = levels(Marked::Nothing, Hovered::Face(top));
            for marked in [selected, hovered] {
                assert_eq!(marked[1..], normal[1..]);
                for other in [0, normal[0], normal[1], normal[2]] {
                    assert!(marked[0].abs_diff(other) >= 12, "{normal:?} {marked:?}");
                }
            }
            assert!(selected[0].abs_diff(hovered[0]) >= 12);
        }
    }
}
