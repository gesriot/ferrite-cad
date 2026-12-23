// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/naming.rs"]
mod naming;
use ferritecad_document::Point2;
use ferritecad_kernel::*;
use ferritecad_occt::{OcctKernel, is_available};
use ferritecad_types::{Result, StableEntityId};
use std::f64::consts::PI;

fn segment(points: &[(f64, f64)], closed: bool) -> Result<ProfileSegment> {
    let coords: Vec<_> = points.iter().map(|&(x, y)| Point2 { x, y }).collect();
    Ok(ProfileSegment::new(
        StableEntityId::new(),
        ferritecad_eval::spline_geometry(&coords, closed)?,
    ))
}

fn check(
    k: &mut OcctKernel,
    shape: ShapeHandle,
    id: StableEntityId,
    faces: u64,
    volume: f64,
) -> Result<()> {
    let side = naming::generated(k, shape, NamingInput::Curve(id), SubShapeKind::Face);
    assert_eq!(side.len(), 1);
    let (bytes, slots) = k.encode_shape_with(shape, &side)?;
    let (restored, found) = k.decode_shape_with(&bytes, &slots)?;
    for (body, name) in [(shape, side[0]), (restored, found[0])] {
        k.validate_solids(body)?;
        let (n, v) = k.shape_stats(body)?;
        assert_eq!(n, faces);
        assert!((v / volume - 1.).abs() < 1e-7, "{v} vs {volume}");
        let Measurement::Body {
            volume: measured, ..
        } = k.measure(body, None)?
        else {
            unreachable!()
        };
        assert!(
            (measured / volume - 1.).abs() <= 1e-7,
            "{measured} vs {volume}"
        );
        if body == shape {
            let (after, names) = k.encode_shape_with(shape, &side)?;
            assert_eq!(bytes, after);
            assert_eq!(slots, names);
            assert_eq!(
                side,
                naming::generated(k, shape, NamingInput::Curve(id), SubShapeKind::Face)
            );
        }
        let mesh = k.tessellate(
            body,
            &TessellationParams::default(),
            &OperationContext::default(),
        )?;
        assert!(
            mesh.faces
                .iter()
                .any(|r| r.face == name && r.index_count > 0)
        );
    }
    k.release(restored);
    Ok(())
}

// Green's theorem. The degree-five terms cancel, so a three-node
// Gauss rule integrates the remaining polynomial exactly on every span.
fn area(curve: &ProfileSegment) -> f64 {
    let SegmentGeometry::Spline(s) = &curve.geometry else {
        unreachable!()
    };
    let mut area = 0.;
    for span in &s.spans {
        for (t, w) in [
            (0.5, 8.),
            (0.5 - 0.6_f64.sqrt() / 2., 5.),
            (0.5 + 0.6_f64.sqrt() / 2., 5.),
        ] {
            let u = 1. - t;
            let sum = |weights: [f64; 4]| {
                span.iter()
                    .zip(weights)
                    .fold(PlanarPoint::ORIGIN, |a, (b, w)| PlanarPoint {
                        x: a.x + b.x * w,
                        y: a.y + b.y * w,
                    })
            };
            let p = sum([u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t]);
            let d = sum([
                -3. * u * u,
                3. * u * u - 6. * u * t,
                6. * u * t - 3. * t * t,
                3. * t * t,
            ]);
            area += w * (p.x * d.y - p.y * d.x) / 36.;
        }
    }
    area.abs()
}

#[test]
fn revolving_a_closed_cubic_sweeps_the_area_along_its_centroid() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let curve = segment(&[(20., -4.), (25., 0.), (20., 4.), (15., 0.)], true)?;
    let id = curve.label;
    let volume = area(&curve) * 40. * PI;
    let profile = Profile::new(
        SketchPlane::world_xy(),
        ProfileLoop::closed_curve(curve)?,
        vec![],
    )?;
    for (angle, faces, fraction) in [
        (RevolveTurn::Full, 1, 1.),
        (RevolveTurn::Partial(PartialTurn::new(0.7 * PI)?), 3, 0.35),
    ] {
        let turn = k
            .revolve(
                &RevolveRequest::new(profile.clone(), RevolveAxis::PlaneY, angle),
                &OperationContext::default(),
            )?
            .shape;
        check(&mut k, turn, id, faces, volume * fraction)?;
        k.release(turn);
    }
    Ok(())
}

fn irregular() -> Result<ProfileSegment> {
    segment(
        &[
            (0., 0.),
            (6., -1.),
            (10., 3.),
            (8., 7.),
            (4., 9.),
            (0., 8.),
            (-3., 3.),
        ],
        true,
    )
}

#[test]
fn spline_side_keeps_its_volume_when_both_caps_are_cut_obliquely() -> Result<()> {
    use ferritecad_types::{Point3, Vec3};
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let context = OperationContext::default();
    let curve = irregular()?;
    // Clip a tall prism to 3 + x/10 <= z <= 8 + x/10. Neither cap
    // survives, and the vertical thickness is 5 mm everywhere.
    let expected = area(&curve) * 5.;
    let prism = Profile::new(
        SketchPlane::world_xy(),
        ProfileLoop::closed_curve(curve)?,
        vec![],
    )?;
    let stock = k
        .extrude(
            &ExtrudeRequest::new(prism, ExtrudeExtent::blind(12.)?, false),
            &context,
        )?
        .shape;
    let xz = SketchPlane::new(Point3::new(0., 30., 0.)?, Vec3::X, Vec3::new(0., -1., 0.)?)?;
    let corners = [(-20., 1.), (20., 5.), (20., 10.), (-20., 6.), (-20., 1.)];
    let mut edges = vec![];
    for w in corners.windows(2) {
        edges.push(ProfileSegment::new(
            StableEntityId::new(),
            SegmentGeometry::line(
                PlanarPoint::new(w[0].0, w[0].1)?,
                PlanarPoint::new(w[1].0, w[1].1)?,
            )?,
        ));
    }
    let slab = Profile::new(xz, ProfileLoop::new(edges)?, vec![])?;
    let clip = k
        .extrude(
            &ExtrudeRequest::new(slab, ExtrudeExtent::blind(60.)?, false),
            &context,
        )?
        .shape;
    let body = k
        .boolean(
            &BooleanRequest::new(BooleanKind::Common, stock, clip)?,
            &context,
        )?
        .shape;
    let (bytes, slots) = k.encode_shape_with(body, &[])?;
    let (restored, _) = k.decode_shape_with(&bytes, &slots)?;
    for shape in [body, restored] {
        k.validate_solids(shape)?;
        let (count, actual) = k.shape_stats(shape)?;
        assert_eq!(count, 3);
        assert!(
            (actual / expected - 1.).abs() < 1e-7,
            "{actual} vs {expected}"
        );
        k.release(shape);
    }
    k.release(clip);
    k.release(stock);
    Ok(())
}

#[test]
fn closed_cubic_has_one_side_and_preserves_its_volume_through_a_cut() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let context = OperationContext::default();
    let curve = irregular()?;
    let id = curve.label;
    let extrude = |s| -> Result<_> {
        let profile = Profile::new(
            SketchPlane::world_xy(),
            ProfileLoop::closed_curve(s)?,
            vec![],
        )?;
        Ok(ExtrudeRequest::new(
            profile,
            ExtrudeExtent::blind(5.)?,
            false,
        ))
    };
    let volume = area(&curve) * 5.;
    assert!((volume - 500.34232264084).abs() < 1e-8);
    let tool = k.extrude(&extrude(curve)?, &context)?.shape;
    check(&mut k, tool, id, 3, volume)?;
    let disc = ProfileSegment::new(
        StableEntityId::new(),
        SegmentGeometry::circle(PlanarPoint::ORIGIN, 20.)?,
    );
    let target = k.extrude(&extrude(disc)?, &context)?.shape;
    let cut = k.boolean(
        &BooleanRequest::new(BooleanKind::Cut, target, tool)?,
        &context,
    )?;
    let (faces, remaining) = k.shape_stats(cut.shape)?;
    assert_eq!(faces, 4);
    assert!((remaining / (2000. * PI - volume) - 1.).abs() < 1e-7);
    assert!((cut.removed_volume / volume - 1.).abs() < 1e-7);
    for shape in [cut.shape, target, tool] {
        k.release(shape);
    }
    Ok(())
}

#[test]
fn a_sealed_cubic_cavity_measures_the_inner_shell() -> Result<()> {
    use ferritecad_types::{Point3, Vec3};

    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut kernel = OcctKernel::new()?;
    let context = OperationContext::default();
    let mut prism = |segment, z, height| -> Result<_> {
        let plane = SketchPlane::new(Point3::new(0., 0., z)?, Vec3::X, Vec3::Z)?;
        let profile = Profile::new(plane, ProfileLoop::closed_curve(segment)?, vec![])?;
        let request = ExtrudeRequest::new(profile, ExtrudeExtent::blind(height)?, false);
        Ok(kernel.extrude(&request, &context)?.shape)
    };
    let disk = ProfileSegment::new(
        StableEntityId::new(),
        SegmentGeometry::circle(PlanarPoint::ORIGIN, 20.)?,
    );
    let stock = prism(disk, -2., 9.)?;
    let curve = irregular()?;
    let expected = area(&curve) * 5.;
    let tool = prism(curve, 0., 5.)?;
    let request = BooleanRequest::new(BooleanKind::Cut, stock, tool)?;
    let shape = kernel.boolean(&request, &context)?.shape;
    let Measurement::Body {
        cavities,
        cavity_volume,
        volume,
        ..
    } = kernel.measure(shape, None)?
    else {
        unreachable!()
    };
    assert_eq!(cavities, 1);
    assert!(
        (cavity_volume / expected - 1.).abs() <= 1e-7,
        "{cavity_volume} vs {expected}"
    );
    assert!((volume / (3600. * PI - expected) - 1.).abs() <= 1e-7);
    for solid in [shape, tool, stock] {
        kernel.release(solid);
    }
    Ok(())
}

#[test]
fn collinear_points_sweep_as_one_straight_edge() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let curve = segment(&[(10., 0.), (10., 2.), (10., 5.), (10., 10.)], false)?;
    let id = curve.label;
    let mut segments = vec![curve];
    for (x, y, u, v) in [(10., 10., 5., 10.), (5., 10., 5., 0.), (5., 0., 10., 0.)] {
        segments.push(ProfileSegment::new(
            StableEntityId::new(),
            SegmentGeometry::line(PlanarPoint::new(x, y)?, PlanarPoint::new(u, v)?)?,
        ));
    }
    let profile = Profile::new(SketchPlane::world_xy(), ProfileLoop::new(segments)?, vec![])?;
    let prism = k
        .extrude(
            &ExtrudeRequest::new(profile.clone(), ExtrudeExtent::blind(5.)?, false),
            &ctx,
        )?
        .shape;
    check(&mut k, prism, id, 6, 250.)?;
    let turn = k
        .revolve(
            &RevolveRequest::new(profile, RevolveAxis::PlaneY, RevolveTurn::Full),
            &ctx,
        )?
        .shape;
    check(&mut k, turn, id, 4, 750. * PI)?;
    k.release(turn);
    k.release(prism);
    Ok(())
}
