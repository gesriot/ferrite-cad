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
        projection: None,
        id: Id::new(),
        construction: false,
        geometry: SketchGeometry::Line {
            start: Point2 { x, y },
            end: Point2 { x, y: z },
        },
    };
    let curves = [
        SketchCurve {
            projection: None,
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
fn distance(x: f64, y: f64, spans: &[Span], along_y: bool) -> f64 {
    let mut best = f64::INFINITY;
    for &[a, b, c, d] in spans {
        // Use the monotone coordinate of this fixture.
        let (s, low, high) = if along_y {
            (y, a.y, d.y)
        } else {
            (x, a.x, d.x)
        };
        if s < low - best || s > high + best {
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
                let (triangles, worst) = measure(&mesh, side[0], |x, y, z| {
                    distance(if turn { x.hypot(z) } else { x }, y, &spans, false)
                });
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

fn measure(
    mesh: &Mesh,
    face: SubShapeHandle,
    error: impl Fn(f64, f64, f64) -> f64,
) -> (usize, f64) {
    let r = mesh
        .faces
        .iter()
        .find(|r| r.face == face)
        .expect("spline wall");
    let indices = &mesh.indices[r.first_index as usize..(r.first_index + r.index_count) as usize];
    let mut worst = 0_f64;
    for tri in indices.as_chunks::<3>().0 {
        let [a, b, c] = [0, 1, 2]
            .map(|i| [0, 1, 2].map(|j| f64::from(mesh.positions[3 * tri[i] as usize + j])));
        for [u, v, w] in [[0.5, 0.5, 0.], [0., 0.5, 0.5], [0.5, 0., 0.5], [1. / 3.; 3]] {
            let [x, y, z] = [0, 1, 2].map(|j| u * a[j] + v * b[j] + w * c[j]);
            worst = worst.max(error(x, y, z));
        }
    }
    let triangles = indices.len() / 3;
    (triangles, worst)
}

fn polygon(plane: SketchPlane, points: &[(f64, f64)]) -> Result<Profile> {
    let mut lines = vec![];
    for pair in points.windows(2) {
        let [(x, y), (u, v)] = [pair[0], pair[1]];
        lines.push(ProfileSegment::new(
            Id::new(),
            SegmentGeometry::line(PlanarPoint::new(x, y)?, PlanarPoint::new(u, v)?)?,
        ));
    }
    Profile::new(plane, ProfileLoop::new(lines)?, vec![])
}

fn check_wall(
    k: &mut OcctKernel,
    shape: ShapeHandle,
    faces: &[SubShapeHandle],
    spans: &[Span],
    label: &str,
    baseline: &[usize],
) -> Result<()> {
    assert_eq!(faces.len(), baseline.len());
    let archive = k.encode_shape_with(shape, faces)?;
    let ctx = OperationContext::default();
    for (linear, angle) in [(0.01, 0.5), (0.001, 0.05)] {
        let mesh = k.tessellate(shape, &TessellationParams::new(linear, angle, false)?, &ctx)?;
        for (i, &face) in faces.iter().enumerate() {
            // The two vertical Sweep walls are the unit offsets of the spine.
            // Its radius of curvature exceeds one throughout the test.
            let offset = faces.len() == 2;
            let (triangles, worst) = measure(&mesh, face, |x, y, _| {
                (distance(x, y, spans, offset) - if offset { 1. } else { 0. }).abs()
            });
            eprintln!("{label} wall={i} linear={linear} triangles={triangles} worst={worst:.9}");
            assert!(
                worst <= 1.5 * linear,
                "{label} deviation {worst} at {linear}"
            );
            if linear == 0.01 {
                assert!(triangles <= 2 * baseline[i]);
            }
        }
    }
    assert_eq!(archive, k.encode_shape_with(shape, faces)?);
    Ok(())
}

#[test]
fn trimmed_cubic_walls() -> Result<()> {
    use ferritecad_types::{Point3, Vec3};
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let plane = SketchPlane::new(Point3::new(0., 10., 0.)?, Vec3::X, Vec3::new(0., -1., 0.)?)?;
    let hole = Profile::new(
        plane,
        ProfileLoop::closed_curve(ProfileSegment::new(
            Id::new(),
            SegmentGeometry::circle(PlanarPoint::new(11., 2.5)?, 1.)?,
        ))?,
        vec![],
    )?;
    // The cut leaves the top at z = 3 + x/10.
    let slope = polygon(plane, &[(0., 3.), (20., 5.), (20., 8.), (0., 8.), (0., 3.)])?;
    // The polygons OCCT refills around the edges of two slots held chords
    // 3.5 times the requested deflection.
    let slot = |x: f64, z: f64, w: f64, h: f64| {
        let (l, r, b, t) = (x - w, x + w, z - h, z + h);
        polygon(plane, &[(l, b), (r, b), (r, t), (l, t), (l, b)])
    };
    let slots = vec![slot(11.7, 12.8, 1.5, 1.1)?, slot(10.9, 4.1, 0.6, 3.)?];
    for (label, height, cuts, baseline) in [
        ("hole", 5., vec![hole], 645),
        ("slope", 5., vec![slope], 434),
        ("slots", 20., slots, 3885),
    ] {
        let (stock, id, spans) = profile(false)?;
        let mut extrude = |p, d| -> Result<_> {
            Ok(k.extrude(
                &ExtrudeRequest::new(p, ExtrudeExtent::blind(d)?, false),
                &ctx,
            )?
            .shape)
        };
        let mut shape = extrude(stock, height)?;
        let tools = cuts
            .into_iter()
            .map(|cut| extrude(cut, 20.))
            .collect::<Result<Vec<_>>>()?;
        let mut walls =
            naming::generated(&mut k, shape, NamingInput::Curve(id), SubShapeKind::Face);
        for tool in tools {
            assert_eq!(walls.len(), 1);
            let cut = k
                .boolean(&BooleanRequest::new(BooleanKind::Cut, shape, tool)?, &ctx)?
                .shape;
            walls = naming::outputs(
                &k.naming_history(cut)?,
                NamingInput::SubShape(walls[0]),
                NamingRelation::Modified,
                SubShapeKind::Face,
            );
            k.release(shape);
            k.release(tool);
            shape = cut;
        }
        check_wall(&mut k, shape, &walls, &spans, label, &[baseline])?;
        k.release(shape);
    }
    Ok(())
}

#[test]
fn swept_offset_walls() -> Result<()> {
    use ferritecad_types::{ObjectId, Point3, Vec3};
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    for long in [false, true] {
        let points: Vec<_> = if long {
            (0..10)
                .map(f64::from)
                .map(|i| (5. * (0.5 * i).sin(), 4. * i))
                .collect()
        } else {
            vec![(0., 0.), (-1., 7.), (-5., 15.), (-6., 22.)]
        };
        let points: Vec<_> = points
            .into_iter()
            .map(|(x, y)| SplinePoint {
                id: Id::new(),
                at: Point2 { x, y },
            })
            .collect();
        let first = points[0].id;
        let curves = [
            SketchCurve {
                projection: None,
                id: Id::new(),
                construction: false,
                geometry: SketchGeometry::Line {
                    start: Point2 { x: 0., y: -10. },
                    end: Point2 { x: 0., y: 0. },
                },
            },
            SketchCurve {
                projection: None,
                id: Id::new(),
                construction: false,
                geometry: SketchGeometry::Spline {
                    points,
                    closed: false,
                },
            },
        ];
        let rules = [SketchConstraint {
            id: Id::new(),
            rule: SketchConstraintRule::Tangent(SketchTangency::SplineEnd {
                spline: SketchPointRef::new(curves[1].id, At::SplinePoint(first)),
                neighbour: SketchPointRef::new(curves[0].id, At::End),
            }),
        }];
        let fit = curves[1].fit_spline(&curves, &rules, 1e-7)?;
        let g = ferritecad_eval::fitted_spline_geometry(&fit, false)?;
        let SegmentGeometry::Spline(s) = &g else {
            unreachable!()
        };
        let spans = s.spans.clone();
        let plane = SketchPlane::new(Point3::new(0., -10., 0.)?, Vec3::X, Vec3::new(0., -1., 0.)?)?;
        let profile = polygon(
            plane,
            &[(-1., -1.5), (1., -1.5), (1., 1.5), (-1., 1.5), (-1., -1.5)],
        )?;
        let planes = [ObjectId::new(), ObjectId::new()];
        let path = vec![
            ProfileSegment::new(
                curves[0].id,
                SegmentGeometry::line(PlanarPoint::new(0., -10.)?, PlanarPoint::new(0., 0.)?)?,
            ),
            ProfileSegment::new(curves[1].id, g),
        ];
        let section = [1, 3].map(|i| profile.outer().segments()[i].label);
        let shape = k
            .sweep_path(
                &SweepPathRequest {
                    profile,
                    path_plane: SketchPlane::world_xy(),
                    path,
                    planes,
                    closed: false,
                    mitres: Vec::new(),
                    reversed: false,
                },
                &OperationContext::default(),
            )?
            .shape;
        let mut generated = |plane, curve| {
            naming::generated(
                &mut k,
                shape,
                NamingInput::Section {
                    plane,
                    curve,
                    end: None,
                },
                SubShapeKind::Face,
            )
        };
        let sides = generated(planes[1], curves[1].id);
        let walls = section.map(|id| {
            *generated(planes[0], id)
                .iter()
                .find(|f| sides.contains(f))
                .expect("paired wall")
        });
        check_wall(
            &mut k,
            shape,
            &walls,
            &spans,
            if long { "long" } else { "short" },
            if long { &[92, 94] } else { &[52, 52] },
        )?;
        k.release(shape);
    }
    Ok(())
}

#[test]
fn spline_on_each_side_of_a_mitre_keeps_its_deflection() -> Result<()> {
    use ferritecad_types::{ObjectId, Point3, Vec3};
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    for clamped in [false, true] {
        let (section, id, spans) = profile(clamped)?;
        let planes = [ObjectId::new(), ObjectId::new()];
        let runs = [Id::new(), Id::new()];
        let p = |x, y| PlanarPoint { x, y };
        let path = vec![
            ProfileSegment::new(runs[0], SegmentGeometry::line(p(0., 0.), p(0., 30.))?),
            ProfileSegment::new(runs[1], SegmentGeometry::line(p(0., 30.), p(-30., 30.))?),
        ];
        let shape = k
            .sweep_path(
                &SweepPathRequest {
                    profile: section,
                    path_plane: SketchPlane::new(Point3::ORIGIN, Vec3::X, Vec3::new(0., -1., 0.)?)?,
                    path,
                    planes,
                    closed: false,
                    reversed: false,
                    mitres: vec![[0., 1.], [1., 0.]],
                },
                &ctx,
            )?
            .shape;
        let mut faces = |plane, curve| {
            naming::generated(
                &mut k,
                shape,
                NamingInput::Section {
                    plane,
                    curve,
                    end: None,
                },
                SubShapeKind::Face,
            )
        };
        let walls = faces(planes[0], id);
        assert_eq!(walls.len(), 2);
        let pair = runs.map(|run| {
            faces(planes[1], run)
                .into_iter()
                .find(|f| walls.contains(f))
                .expect("one spline wall per run")
        });
        assert_ne!(pair[0], pair[1]);
        for (linear, angle) in [(0.01, 0.5), (0.001, 0.05), (0.0002, 0.02)] {
            let mesh =
                k.tessellate(shape, &TessellationParams::new(linear, angle, false)?, &ctx)?;
            for (i, face) in pair.into_iter().enumerate() {
                // The second run rotates the section's +X axis into +Z.
                let (triangles, worst) = measure(&mesh, face, |x, y, z| {
                    distance(if i == 0 { x } else { z - 30. }, y, &spans, false)
                });
                assert!(triangles > 0);
                eprintln!("mitre {i} clamped={clamped} linear={linear} worst={worst:.9}");
                assert!(worst <= linear, "wall deviation {worst} mm at {linear} mm");
            }
        }
        k.release(shape);
    }
    Ok(())
}
