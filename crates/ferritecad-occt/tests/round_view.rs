// SPDX-License-Identifier: MIT
use ferritecad_kernel::{
    DrawingPart, GeometryKernel, Mesh, OperationContext, PlanarPoint, Profile, ProfileLoop,
    ProfileSegment, RevolveAxis, RevolveRequest, RevolveTurn, SegmentGeometry, SketchPlane,
    TessellationParams,
};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Result, StableEntityId, Transform, Vec3};
use std::{
    collections::HashSet,
    f64::consts::{FRAC_PI_2, FRAC_PI_6},
};

fn solid(major: f64, radius: f64) -> Result<RevolveRequest> {
    let center = PlanarPoint::new(major, 0.)?;
    let segment = |g| ProfileSegment::new(StableEntityId::new(), g);
    let outer = if major == 0. {
        let arc = SegmentGeometry::arc(center, radius, -FRAC_PI_2, FRAC_PI_2)?;
        let axis = SegmentGeometry::line(arc.end()?, arc.start()?)?;
        ProfileLoop::new(vec![segment(arc), segment(axis)])?
    } else {
        ProfileLoop::closed_curve(segment(SegmentGeometry::circle(center, radius)?))?
    };
    let profile = Profile::new(SketchPlane::world_xy(), outer, vec![])?;
    Ok(RevolveRequest::new(
        profile,
        RevolveAxis::PlaneY,
        RevolveTurn::Full,
    ))
}

// Check the packed coordinates, including both sides of each seam and
// the pole fans. A shared link must occur exactly once in each direction.
fn check(mesh: &Mesh, major: f64, radius: f64) -> f64 {
    let points = mesh.positions.as_chunks::<3>().0;
    let mut links = HashSet::new();
    let key = |p: [f32; 3]| p.map(|v| if v == 0. { 0 } else { v.to_bits() });
    let mut worst = 0f64;
    let mut sample = |[x, y, z]: [f64; 3]| {
        worst = worst.max(((x.hypot(z) - major).hypot(y) - radius).abs());
    };
    for tri in mesh.indices.as_chunks::<3>().0 {
        let p = tri.map(|v| points[v as usize]);
        let xyz = p.map(|v| v.map(f64::from));
        for i in 0..3 {
            let j = (i + 1) % 3;
            assert!(links.insert((key(p[i]), key(p[j]))));
            sample(xyz[i]);
            sample(std::array::from_fn(|k| (xyz[i][k] + xyz[j][k]) / 2.));
        }
        sample(std::array::from_fn(|k| {
            (xyz[0][k] + xyz[1][k] + xyz[2][k]) / 3.
        }));
    }
    assert!(!links.is_empty());
    assert!(
        links
            .iter()
            .all(|&(a, b)| a != b && links.contains(&(b, a)))
    );
    worst
}

#[test]
fn round_views_are_closed_and_dimensions_follow_the_rotated_surface() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let default = TessellationParams::default();
    for (major, r) in [(0., 10.), (15., 5.), (0., 300.), (300., 180.)] {
        let shape = k.revolve(&solid(major, r)?, &ctx)?.shape;
        for angle in [0., FRAC_PI_6] {
            let placement = Transform::from_rotation(Vec3::Z, angle)?;
            let [lo, hi] = k.measurement_bounds(DrawingPart { shape, placement })?;
            let spans = [major * angle.cos() + r, major * angle.sin() + r, major + r];
            for i in 0..3 {
                assert!(
                    (lo[i] + spans[i]).abs() < 1e-6 && (hi[i] - spans[i]).abs() < 1e-6,
                    "{major}/{r}, angle {angle}: {lo:?}..{hi:?} vs {spans:?}"
                );
            }
        }
        let diagonal = (2. * (major + r).powi(2) + r * r).sqrt() * 2.;
        let view = default.for_view(k.view_diagonal(shape).expect("extent"));
        assert!((view.linear_deflection() - (diagonal * 5e-5).max(0.01)).abs() < 1e-10);
        let mesh = k.tessellate_for_view(shape, &view, &ctx)?;
        mesh.validate()?;
        assert_eq!(mesh.faces.len(), 1);
        let edges = mesh.edges.as_ref().expect("seams and poles");
        let vertices = mesh.topological_vertices.as_ref().expect("corners");
        assert_eq!(edges.ranges.len(), if major == 0. { 3 } else { 2 });
        assert_eq!(vertices.ranges.len(), if major == 0. { 2 } else { 1 });
        let error = check(&mesh, major, r);
        if diagonal > 200. {
            assert!(view.angular_deflection() <= 0.2);
            assert!(error <= view.linear_deflection(), "{major}/{r}: {error}");
        } else {
            assert_eq!(view, default);
            assert_eq!(mesh, k.tessellate(shape, &default, &ctx)?);
        }
        k.release(shape);
    }
    Ok(())
}
