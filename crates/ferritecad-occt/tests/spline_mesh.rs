// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/naming.rs"]
mod naming;
use ferritecad_document::{
    Point2, SketchConstraint, SketchConstraintRule, SketchCurve, SketchGeometry, SketchPointRef,
    SketchPointSelector as At, SketchTangency, SplinePoint,
};
use ferritecad_kernel::*;
use ferritecad_occt::{OcctKernel, is_available};
use ferritecad_types::{Result, StableEntityId as Id};
use std::f64::consts::FRAC_PI_2;

type Span = [PlanarPoint; 4];

fn profile(clamped: bool) -> Result<(Profile, Id, Vec<Span>)> {
    let points = [(4., 0.), (5., 2.5), (6., 4.), (11., 5.), (16., 1.)].map(|(x, y)| SplinePoint {
        id: Id::new(),
        at: Point2 { x, y },
    });
    let id = Id::new();
    let line = |x, y, z| SketchCurve {
        id: Id::new(),
        construction: false,
        geometry: SketchGeometry::Line {
            start: Point2 { x, y },
            end: Point2 { x, y: z },
        },
    };
    let curves = [
        SketchCurve {
            id,
            construction: false,
            geometry: SketchGeometry::Spline {
                closed: false,
                points: points.to_vec(),
            },
        },
        line(4., -5., 0.),
        line(16., 1., -3.),
    ];
    let rules = [(0, 1, At::End), (4, 2, At::Start)].map(|(p, i, at)| SketchConstraint {
        id: Id::new(),
        rule: SketchConstraintRule::Tangent(SketchTangency::SplineEnd {
            spline: SketchPointRef::new(id, At::SplinePoint(points[p].id)),
            neighbour: SketchPointRef::new(curves[i].id, at),
        }),
    });
    let fit = curves[0].fit_spline(&curves, if clamped { &rules } else { &[] }, 1e-7)?;
    let geometry = ferritecad_eval::fitted_spline_geometry(&fit, false)?;
    let SegmentGeometry::Spline(s) = &geometry else {
        unreachable!()
    };
    let spans = s.spans.clone();
    let p = |x, y| PlanarPoint { x, y };
    let mut edges = vec![ProfileSegment::new(id, geometry)];
    for g in [
        SegmentGeometry::line(p(16., 1.), p(16., -3.))?,
        SegmentGeometry::arc(p(14., -3.), 2., 0., -FRAC_PI_2)?,
        SegmentGeometry::line(p(14., -5.), p(4., -5.))?,
        SegmentGeometry::line(p(4., -5.), p(4., 0.))?,
    ] {
        edges.push(ProfileSegment::new(Id::new(), g));
    }
    Ok((
        Profile::new(SketchPlane::world_xy(), ProfileLoop::new(edges)?, vec![])?,
        id,
        spans,
    ))
}

// Closest point on each cubic in power form. Project onto the chord
// to start Newton iteration on (C(t) - p) dot C'(t) = 0.
fn distance(x: f64, y: f64, spans: &[Span]) -> f64 {
    let mut best = f64::INFINITY;
    for &[a, b, c, d] in spans {
        // The fixture is monotone in x.
        if x < a.x - best || x > d.x + best {
            continue;
        }
        let (u, v) = (d.x - a.x, d.y - a.y);
        let mut t = (((x - a.x) * u + (y - a.y) * v) / (u * u + v * v)).clamp(0., 1.);
        let coeff = |p: f64, a: f64, b: f64, c: f64, d: f64| {
            (
                a - p,
                3. * (b - a),
                3. * (a - 2. * b + c),
                d - a + 3. * (b - c),
            )
        };
        let cx = coeff(x, a.x, b.x, c.x, d.x);
        let cy = coeff(y, a.y, b.y, c.y, d.y);
        for _ in 0..9 {
            let eval = |(a, b, c, d): (f64, f64, f64, f64)| {
                (
                    a + t * (b + t * (c + t * d)),
                    b + t * (2. * c + 3. * t * d),
                    2. * c + 6. * t * d,
                )
            };
            let (px, dx, ddx) = eval(cx);
            let (py, dy, ddy) = eval(cy);
            best = best.min((px * px + py * py).sqrt());
            let next =
                (t - (px * dx + py * dy) / (dx * dx + dy * dy + px * ddx + py * ddy)).clamp(0., 1.);
            if (next - t).abs() < 1e-12 {
                break;
            }
            t = next;
        }
    }
    best
}

#[test]
fn spline_walls_follow_the_requested_deflection() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut kernel = OcctKernel::new()?;
    let ctx = OperationContext::default();
    for turn in [false, true] {
        for clamped in [false, true] {
            let (profile, id, spans) = profile(clamped)?;
            let shape = if turn {
                kernel
                    .revolve(
                        &RevolveRequest::new(
                            profile,
                            RevolveAxis::PlaneY,
                            RevolveTurn::Partial(PartialTurn::new(FRAC_PI_2)?),
                        ),
                        &ctx,
                    )?
                    .shape
            } else {
                kernel
                    .extrude(
                        &ExtrudeRequest::new(profile, ExtrudeExtent::blind(5.)?, false),
                        &ctx,
                    )?
                    .shape
            };
            let side = naming::generated(
                &mut kernel,
                shape,
                NamingInput::Curve(id),
                SubShapeKind::Face,
            );
            assert_eq!(side.len(), 1);
            let archive = kernel.encode_shape_with(shape, &side)?;
            for (linear, angle) in [(0.01, 0.5), (0.001, 0.05), (0.0002, 0.02)] {
                let mesh = kernel.tessellate(
                    shape,
                    &TessellationParams::new(linear, angle, false)?,
                    &ctx,
                )?;
                let r = mesh
                    .faces
                    .iter()
                    .find(|r| r.face == side[0])
                    .expect("spline wall");
                let indices =
                    &mesh.indices[r.first_index as usize..(r.first_index + r.index_count) as usize];
                let mut worst = 0_f64;
                for tri in indices.as_chunks::<3>().0 {
                    let [a, b, c] = [0, 1, 2].map(|i| {
                        [0, 1, 2].map(|j| f64::from(mesh.positions[3 * tri[i] as usize + j]))
                    });
                    for [u, v, w] in [[0.5, 0.5, 0.], [0., 0.5, 0.5], [0.5, 0., 0.5], [1. / 3.; 3]]
                    {
                        let [x, y, z] = [0, 1, 2].map(|j| u * a[j] + v * b[j] + w * c[j]);
                        worst = worst.max(distance(if turn { x.hypot(z) } else { x }, y, &spans));
                    }
                }
                let triangles = indices.len() / 3;
                eprintln!(
                    "turn={turn} clamped={clamped} linear={linear} triangles={triangles} worst={worst:.9}"
                );
                assert!(
                    worst <= 1.5 * linear,
                    "wall deviation {worst} mm at {linear} mm"
                );
                if linear == 0.01 {
                    // Unmodified Watson, in the same order as the loops above.
                    let baseline = [[354, 470], [2692, 3484]];
                    assert!(triangles <= 2 * baseline[turn as usize][clamped as usize]);
                }
            }
            assert_eq!(archive, kernel.encode_shape_with(shape, &side)?);
            kernel.release(shape);
        }
    }
    Ok(())
}
