// SPDX-License-Identifier: MIT
use super::*;
use crate::holes::hole_model::{add, centre, hole, plate};
use ferritecad_viewport::{Projection, StandardView, VertexPickId};
use std::sync::Arc;

#[test]
fn pointer_readback_matches_every_pixel_and_follows_scene_changes() {
    let Some((dir, scene)) = native_plate_with_named_sweep_edges() else {
        return;
    };
    let mut renderer = renderer_or_skip!();
    let path = dir.path().join("bored.fcad");
    // Leave a 0.5 mm web between the through hole and the outside edge.
    plate(
        &path,
        ferritecad_types::Unit::Millimeter,
        10.,
        vec![centre(0, 3.5, 20.).expect("centre")],
    )
    .expect("plate")
    .write_changes(&[add(hole("through"))])
    .expect("through hole");
    let bored = snapshot_of(
        &path,
        &mut OcctKernel::new().expect("kernel"),
        |kernel: &mut OcctKernel, bytes: &[u8]| kernel.import_step(bytes),
        &TessellationParams::default(),
        &ferritecad_kernel::OperationContext::default(),
    )
    .expect("hole snapshot");
    assert!(bored.snapshot.edge_count() > scene.snapshot.edge_count());

    for (i, picture) in [scene.snapshot, bored.snapshot].into_iter().enumerate() {
        let picture = Arc::new(picture);
        let prepared = renderer.prepare(Arc::clone(&picture)).expect("uploads");
        let mut visibility = Visibility::new(&picture);
        let mut camera = Camera::new();
        camera.resize(43, 35);
        camera
            .frame(picture.bounds().expect("bounds"))
            .expect("frame");
        camera.look_from(StandardView::Isometric);
        if i == 1 {
            camera.set_projection(Projection::Orthographic);
            camera.look_from(StandardView::Top);
        }
        let first = renderer
            .pointer_hit(&prepared, &camera, &visibility, 21, 17, 1.)
            .expect("first query after opening");
        let full = renderer
            .render_for_picking(&prepared, &camera, &visibility)
            .expect("full frame");
        assert_eq!(first, full.pointer_hit(21, 17, 1.));
        assert_ne!(first, Hit::NOTHING);
        for scale in [1., 2.] {
            let mut silhouette = false;
            let mut edge = false;
            for y in 0..camera.height() {
                for x in 0..camera.width() {
                    let expected = full.pointer_hit(x, y, scale);
                    silhouette |= full.pick_at(x, y) == PickId::NOTHING
                        && expected.vertex() != VertexPickId::NOTHING;
                    edge |= expected.edge() != EdgePickId::NOTHING;
                    assert_eq!(
                        renderer
                            .pointer_hit(&prepared, &camera, &visibility, x, y, scale)
                            .expect("pointer"),
                        expected,
                        "scene {i} ({x},{y}) at {scale}x"
                    );
                }
            }
            assert!(silhouette && edge);
        }
        // First query after a camera change must work without a window draw
        // (or even a reference render) updating the shared uniforms first.
        camera.orbit(0.71, -0.43);
        let rotated = renderer
            .pointer_hit(&prepared, &camera, &visibility, 21, 17, 2.)
            .expect("rotated");
        let reference = renderer
            .render_for_picking(&prepared, &camera, &visibility)
            .expect("rotated frame");
        assert_eq!(rotated, reference.pointer_hit(21, 17, 2.));
        assert_ne!(rotated, Hit::NOTHING);
        assert!(visibility.hide(Marked::Definition(rotated.definition()), &picture));
        assert_eq!(
            renderer
                .pointer_hit(&prepared, &camera, &visibility, 21, 17, 2.)
                .expect("hidden"),
            Hit::NOTHING
        );
    }
}

#[test]
fn pointer_readback_large_viewport_resize_and_restore() {
    let Some((_dir, scene)) = native_plate_with_named_sweep_edges() else {
        return;
    };
    let mut renderer = renderer_or_skip!();
    let picture = Arc::new(scene.snapshot);
    let prepared = renderer.prepare(Arc::clone(&picture)).expect("uploads");
    let visibility = Visibility::new(&picture);
    let mut camera = Camera::new();
    camera
        .frame(picture.bounds().expect("bounds"))
        .expect("frame");
    for (width, height) in [(957, 711), (1291, 825), (0, 0), (957, 711)] {
        camera.resize(width, height);
        if !camera.is_drawable() {
            assert_eq!(
                renderer
                    .pointer_hit(&prepared, &camera, &visibility, 0, 0, 1.)
                    .expect("minimised"),
                Hit::NOTHING
            );
            continue;
        }
        let full = renderer
            .render_for_picking(&prepared, &camera, &visibility)
            .expect("full");
        for scale in [1., 2.] {
            let corners = [
                (0, 0),
                (0, height - 1),
                (width - 1, 0),
                (width - 1, height - 1),
                (width, height),
            ];
            let samples = (0..257).map(|n| ((n * 331) % width, (n * 79) % height));
            for (x, y) in corners.into_iter().chain(samples) {
                assert_eq!(
                    renderer
                        .pointer_hit(&prepared, &camera, &visibility, x, y, scale)
                        .expect("pointer"),
                    full.pointer_hit(x, y, scale),
                    "{width}x{height} ({x},{y}) at {scale}x"
                );
            }
        }
    }
}
