// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_kernel::{DrawingPart, DrawingView, LineKind, Mesh};
use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

fn opening(x: f64, y: f64, radius: f64, length: f64) -> Result<ProfileLoop> {
    let segment = |g| ProfileSegment::new(StableEntityId::new(), g);
    let left = PlanarPoint::new(x, y)?;
    if length == 0. {
        return ProfileLoop::closed_curve(segment(SegmentGeometry::circle(left, radius)?));
    }
    let right = PlanarPoint::new(x + length, y)?;
    let end = SegmentGeometry::arc(right, radius, -FRAC_PI_2, FRAC_PI_2)?;
    let start = SegmentGeometry::arc(left, radius, FRAC_PI_2, PI + FRAC_PI_2)?;
    ProfileLoop::new(vec![
        segment(SegmentGeometry::line(start.end()?, end.start()?)?),
        segment(end.clone()),
        segment(SegmentGeometry::line(end.end()?, start.start()?)?),
        segment(start),
    ])
}

// Check the *packed* surface, including the junctions between the planar
// caps and the separate wall faces. Each directed link must occur once
// and have its reverse, whatever diagonal was chosen inside a face.
fn caps(mesh: &Mesh) -> Option<[f64; 2]> {
    let mut links = HashMap::new();
    let mut areas = [0.; 2];
    let points = mesh.positions.as_chunks::<3>().0;
    for tri in mesh.indices.as_chunks::<3>().0 {
        let p = tri.map(|i| points[i as usize]);
        for i in 0..3 {
            let a = p[i].map(f32::to_bits);
            let b = p[(i + 1) % 3].map(f32::to_bits);
            if a == b || links.insert((a, b), ()).is_some() {
                return None;
            }
        }
        let [a, b, c] = p.map(|v| v.map(f64::from));
        if a[2] == b[2] && b[2] == c[2] {
            let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
            let side = usize::from(a[2] > 0.);
            if cross == 0. || (cross > 0.) != (side == 1) {
                return None;
            }
            areas[side] += cross.abs() * 0.5;
        }
    }
    links
        .keys()
        .all(|&(a, b)| links.contains_key(&(b, a)))
        .then_some(areas)
}

#[test]
fn perforated_planes_stay_closed_in_the_view_and_whole_on_sheets() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut kernel = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let params = TessellationParams::default();
    let outer = rectangle(60., 60., 3.)?.request.profile().outer().clone();
    let mut seed = 20261230_u32;
    let mut random = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        f64::from(seed) / f64::from(u32::MAX)
    };
    for trial in 0..300 {
        let mut holes = Vec::new();
        let mut area = 3600.;
        let mut perimeter = 0.;
        let phase = TAU * random();
        let radius = 0.7 + random();
        let count = 16 + trial % 7;
        for i in 0..count {
            let x = 5. + 10. * (i % 5) as f64;
            let y = 5. + 10. * (i / 5) as f64;
            let (x, y, r, length) = match trial % 4 {
                0 => (x + random(), y + random(), 0.5 + random(), 0.),
                1 => (x, y + random(), 0.6 + random(), 2. + random()),
                2 if i < 2 => (x, y, 5. - 0.0002 - random() * 0.002, 0.),
                2 => (x, y, radius, random()),
                _ => {
                    let angle = phase + TAU * i as f64 / count as f64;
                    (30. + 20. * angle.cos(), 30. + 20. * angle.sin(), radius, 0.)
                }
            };
            area -= PI * r * r + 2. * r * length;
            perimeter += TAU * r + 2. * length;
            holes.push(opening(x, y, r, length)?);
        }
        let profile = Profile::new(SketchPlane::world_xy(), outer.clone(), holes)?;
        let request = ExtrudeRequest::new(profile, ExtrudeExtent::blind(3.)?, false);
        let shape = kernel.extrude(&request, &ctx)?.shape;
        assert_eq!(kernel.solid_count(shape)?, 1);
        let mut mesh = kernel.tessellate_for_view(shape, &params, &ctx)?;
        for cap in caps(&mesh).unwrap_or_else(|| panic!("open mesh at trial {trial}")) {
            assert!(
                (cap - area).abs() <= perimeter * params.linear_deflection(),
                "trial {trial}: {cap} vs {area}"
            );
        }
        if trial < 4 {
            let export = kernel.tessellate(shape, &params, &ctx)?;
            assert!(
                mesh.faces
                    .iter()
                    .map(|f| f.face)
                    .eq(export.faces.iter().map(|f| f.face))
            );
            let picks = |m: &Mesh| {
                let points = m.positions.as_chunks::<3>().0;
                let locations =
                    |ids: &[u32]| ids.iter().map(|&i| points[i as usize]).collect::<Vec<_>>();
                let edges = m.edges.as_ref().expect("named edges");
                let vertices = m.topological_vertices.as_ref().expect("named vertices");
                (
                    edges.ranges.clone(),
                    locations(&edges.segments),
                    vertices.ranges.clone(),
                    locations(&vertices.occurrences),
                )
            };
            assert_eq!(picks(&mesh), picks(&export));
            mesh.indices.truncate(mesh.indices.len() - 3);
            assert!(caps(&mesh).is_none());
        }
        // A sheet samples the same plane more finely and hides its lines.
        let part = DrawingPart {
            shape,
            placement: Transform::IDENTITY,
        };
        for scale in [0.2, 1., 5.] {
            let lines = kernel.sheet_drawing(&[part], &[DrawingView::Top], scale, &ctx)?;
            let drawn: f64 = lines.views[0]
                .iter()
                .filter(|l| l.kind == LineKind::Visible)
                .map(|l| (l.end[0] - l.start[0]).hypot(l.end[1] - l.start[1]))
                .sum();
            assert!(
                (0. ..=0.011 * perimeter).contains(&(240. + perimeter - drawn + 1e-6)),
                "trial {trial} at {scale}: drew {drawn} of {}",
                240. + perimeter
            );
        }
        kernel.release(shape);
    }
    Ok(())
}
