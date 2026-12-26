// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_kernel::{
    Between, LocatedElement, Relation, ShapeHandle, ShellRequest, SubShapeHandle,
    SubShapeKind as Kind,
};

fn body(shape: ShapeHandle) -> LocatedElement {
    LocatedElement {
        shape,
        part: None,
        world: Transform::IDENTITY,
    }
}
fn part(h: SubShapeHandle) -> LocatedElement {
    LocatedElement {
        part: Some(h),
        ..body(h.shape())
    }
}
fn placed(e: LocatedElement, world: Transform) -> LocatedElement {
    LocatedElement { world, ..e }
}
fn shift(x: f64, y: f64, z: f64) -> Result<Transform> {
    Transform::from_translation(Vec3::new(x, y, z)?)
}
fn close(x: f64, y: f64) {
    assert!((x - y).abs() <= 1e-7, "{x} vs {y}");
}
fn angle(m: Between, degrees: f64) {
    let Some(Relation::Angle {
        radians,
        rays: [a, b],
    }) = m.relation
    else {
        panic!("{m:?}")
    };
    assert!((radians - degrees.to_radians()).abs() <= 1e-9, "{m:?}");
    let dot: f64 = a.into_iter().zip(b).map(|(x, y)| x * y).sum();
    assert!((dot - radians.cos()).abs() < 1e-9);
}
fn horizontal(k: &mut OcctKernel, shape: ShapeHandle, z: f64) -> Result<LocatedElement> {
    for f in k.shape_topology(shape)?.entities(Kind::Face) {
        if let Ok((p, n, _)) = k.face_plane(f)
            && n[2].abs() > 0.999
            && (p[2] - z).abs() < 1e-9
        {
            return Ok(part(f));
        }
    }
    Err(CadError::input("missing horizontal face"))
}
#[test]
fn wall_void_material_contact_and_intersection() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let blank = k.extrude(&rectangle(40., 30., 20.)?.request, &ctx)?.shape;
    let shell = k
        .shell_faces(&ShellRequest::new(blank, &[], 3.)?, &ctx)?
        .shape;
    let outer = horizontal(&mut k, shell, 20.)?;
    let inner = horizontal(&mut k, shell, 17.)?;
    let rotation = Transform::from_rotation(Vec3::Y, 0.64)?.then(&shift(900., 0., 0.)?)?;
    let m = k.measure_between([placed(outer, rotation), placed(inner, rotation)], &ctx)?;
    close(m.distance, 3.);
    let Some(Relation::ParallelPlanes(gap)) = m.relation else {
        panic!("{m:?}")
    };
    close(gap, 3.);
    close(m.delta()[2], -3. * 0.64_f64.cos());
    close(m.delta()[0], -3. * 0.64_f64.sin());
    let cube = k.extrude(&rectangle(1., 1., 1.)?.request, &ctx)?.shape;
    for (x, distance) in [(10., 6.), (1., 0.), (-1., 0.), (-0.5, 0.), (-6., 5.)] {
        let m = k.measure_between([body(shell), placed(body(cube), shift(x, 10., 9.)?)], &ctx)?;
        close(m.distance, distance);
    }
    let tilt = Transform::from_rotation(Vec3::X, 150f64.to_radians())?;
    angle(k.measure_between([outer, placed(inner, tilt)], &ctx)?, 30.);
    for s in [cube, shell, blank] {
        k.release(s);
    }
    Ok(())
}

#[test]
fn bounded_edges_and_their_unbounded_supports() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let block = k.extrude(&rectangle(40., 30., 20.)?.request, &ctx)?.shape;
    let bottom = horizontal(&mut k, block, 0.)?;
    let topology = k.shape_topology(block)?;
    let edge = part(
        topology
            .entities(Kind::Edge)
            .find(|e| {
                let [a, b] = k
                    .analytic_edge(*e)
                    .expect("line")
                    .ends
                    .map(|p| k.vertex_point(p).expect("point"));
                a.z == 0. && b.z == 0. && a.y == 0. && b.y == 0.
            })
            .expect("X edge"),
    );
    let skew = Transform::from_rotation(Vec3::Z, 30f64.to_radians())?.then(&shift(5., -5., 7.)?)?;
    let m = k.measure_between([edge, placed(edge, skew)], &ctx)?;
    angle(m, 30.);
    close(m.distance, 7.);
    close(m.points[0][2], 0.);
    close(m.points[1][2], 7.);
    let m = k.measure_between([edge, placed(edge, shift(44., 3., 0.)?)], &ctx)?;
    close(m.distance, 5.);
    let Some(Relation::ParallelLines(gap)) = m.relation else {
        panic!("{m:?}")
    };
    close(gap, 3.);
    for deg in [0_f64, 30., 90.] {
        let line = placed(edge, Transform::from_rotation(Vec3::Y, deg.to_radians())?);
        angle(k.measure_between([bottom, line], &ctx)?, deg);
        angle(k.measure_between([line, bottom], &ctx)?, deg);
    }
    let ctx = OperationContext::default();
    ctx.cancel().cancel();
    assert!(matches!(
        k.measure_between([edge, bottom], &ctx),
        Err(CadError::Cancelled)
    ));
    k.release(block);
    Ok(())
}

fn perforated(k: &mut OcctKernel, count: usize) -> Result<ShapeHandle> {
    let rect = rectangle(110., 100., 10.)?;
    let holes = (0..count)
        .map(|i| {
            let x = 5. + (i % 20) as f64 * 5.;
            let y = 5. + (i / 20) as f64 * 5. + (i % 7) as f64 * 0.1;
            ProfileLoop::closed_curve(ProfileSegment::new(
                StableEntityId::new(),
                SegmentGeometry::circle(PlanarPoint::new(x, y)?, 1.)?,
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let profile = Profile::new(
        SketchPlane::world_xy(),
        rect.request.profile().outer().clone(),
        holes,
    )?;
    Ok(k.extrude(
        &ExtrudeRequest::new(profile, ExtrudeExtent::blind(10.)?, false),
        &OperationContext::default(),
    )?
    .shape)
}

#[test]
fn holes_and_the_origin() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let shape = perforated(&mut k, 2)?;
    // The entire small face projects into a hole. The plane separation
    // alone would put the closest point in air.
    let small = k.extrude(&rectangle(1., 1., 1.)?.request, &ctx)?.shape;
    let square = placed(horizontal(&mut k, small, 0.)?, shift(4.5, 4.5, 12.)?);
    let plate = horizontal(&mut k, shape, 10.)?;
    let gap = k.measure_between([square, plate], &ctx)?;
    close(gap.distance, 2_f64.hypot(1. - 0.5_f64.sqrt()));
    let Some(Relation::ParallelPlanes(d)) = gap.relation else {
        panic!("{gap:?}")
    };
    close(d, 2.);
    k.release(small);
    let t = k.shape_topology(shape)?;
    let cylinders: Vec<_> = t
        .entities(Kind::Face)
        .filter(|&f| k.cylinder_axis(f).is_ok())
        .map(part)
        .collect();
    let circles: Vec<_> = t
        .entities(Kind::Edge)
        .filter(|&e| k.analytic_edge(e).ok().is_some_and(|a| a.circle.is_some()))
        .map(part)
        .collect();
    assert_eq!((cylinders.len(), circles.len()), (2, 4));
    let spacing = 5_f64.hypot(0.1);
    let m = k.measure_between([cylinders[0], cylinders[1]], &ctx)?;
    close(m.distance, spacing - 2.);
    let Some(Relation::Axes(d)) = m.relation else {
        panic!("{m:?}")
    };
    close(d, spacing);
    for a in circles.iter().copied().chain([cylinders[0]]) {
        let mut gaps = vec![];
        for b in &circles {
            let Some(Relation::Axes(x)) = k.measure_between([a, *b], &ctx)?.relation else {
                panic!("axes")
            };
            gaps.push(x);
        }
        gaps.sort_by(f64::total_cmp);
        for (x, y) in gaps.into_iter().zip([0., 0., spacing, spacing]) {
            close(x, y);
        }
    }
    let origin = part(
        t.entities(Kind::Vertex)
            .find(|&p| k.vertex_point(p).expect("vertex") == ferritecad_types::Point3::ORIGIN)
            .expect("origin"),
    );
    for c in cylinders {
        let [x, y, _] = k.cylinder_axis(c.part.expect("face"))?.0;
        let m = k.measure_between([origin, c], &ctx)?;
        assert_eq!(m.points[0], [0.; 3]);
        close(m.distance, x.hypot(y) - 1.);
        close((m.points[1][0] - x).hypot(m.points[1][1] - y), 1.);
        assert_eq!(m.relation, None);
    }
    k.release(shape);
    Ok(())
}

#[test]
fn many_holes() -> Result<()> {
    use std::time::{Duration, Instant};
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let shape = perforated(&mut k, 300)?;
    let faces = [
        horizontal(&mut k, shape, 0.)?,
        horizontal(&mut k, shape, 10.)?,
    ];
    let start = Instant::now();
    let m = k.measure_between(faces, &OperationContext::default())?;
    println!("300 holes took {:?}", start.elapsed());
    close(m.distance, 10.);
    let context = OperationContext::default();
    let token = context.cancel().clone();
    let worker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1));
        token.cancel();
    });
    let start = Instant::now();
    // Tilt one face so the search cannot finish on the parallel-plane shortcut.
    let tilted = placed(faces[1], Transform::from_rotation(Vec3::X, 0.01)?);
    let result = k.measure_between([faces[0], tilted], &context);
    println!("cancelled {:?} in {:?}", result, start.elapsed());
    worker.join().expect("joined");
    assert!(matches!(result, Err(CadError::Cancelled)));
    k.release(shape);
    Ok(())
}

#[test]
fn hole_centres_and_clearances_to_a_parallel_wall_or_edge() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let shape = perforated(&mut k, 1)?;
    let t = k.shape_topology(shape)?;
    let hole = part(
        t.entities(Kind::Face)
            .find(|&f| k.cylinder_axis(f).is_ok())
            .expect("cylindrical wall"),
    );
    let wall = part(
        t.entities(Kind::Face)
            .find(|&f| {
                k.face_plane(f)
                    .is_ok_and(|(p, n, _)| n[0].abs() > 0.99 && p[0].abs() < 1e-9)
            })
            .expect("flat side"),
    );
    let rim = part(
        t.entities(Kind::Edge)
            .find(|&e| k.analytic_edge(e).is_ok_and(|a| a.circle.is_some()))
            .expect("circular rim"),
    );
    let edge = part(
        t.entities(Kind::Edge)
            .find(|&e| {
                k.analytic_edge(e).is_ok_and(|a| {
                    a.ends
                        .into_iter()
                        .all(|v| k.vertex_point(v).is_ok_and(|p| p.x == 0. && p.y == 0.))
                })
            })
            .expect("vertical corner"),
    );
    let world = Transform::from_rotation(Vec3::X, -170_f64.to_radians())?
        .then(&Transform::from_rotation(Vec3::Z, 0.76)?)?
        .then(&shift(900., 0., 0.)?)?;
    for round in [hole, rim] {
        for tilt in [0., 1e-11, 1e-5] {
            let a = placed(
                round,
                Transform::from_rotation(Vec3::Y, tilt)?.then(&world)?,
            );
            for (target, expected, plane) in [(wall, 5., true), (edge, 5_f64.hypot(5.), false)] {
                let b = placed(target, world);
                for pair in [[a, b], [b, a]] {
                    let m = k.measure_between(pair, &ctx)?;
                    if tilt > 1e-6 {
                        assert!(m.relation.is_none(), "{m:?}");
                        continue;
                    }
                    let distance = match (plane, m.relation) {
                        (true, Some(Relation::AxisPlane(x)))
                        | (false, Some(Relation::AxisLine(x))) => x,
                        _ => panic!("{m:?}"),
                    };
                    close(distance, expected);
                    close(m.distance, expected - 1.);
                }
            }
        }
    }
    k.release(shape);
    Ok(())
}

#[test]
fn a_rounding_residue_keeps_walls_and_axes_parallel() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let shape = perforated(&mut k, 2)?;
    let top = horizontal(&mut k, shape, 10.)?;
    let bottom = horizontal(&mut k, shape, 0.)?;
    let topology = k.shape_topology(shape)?;
    let hole = part(
        topology
            .entities(Kind::Face)
            .find(|&f| k.cylinder_axis(f).is_ok())
            .expect("hole"),
    );
    for tilt in [0., 1e-16, -3e-14, 1e-11, 2e-10] {
        // The axes lean towards each other in the plane through both.
        let lean = Transform::from_rotation(Vec3::Y, tilt)?;
        let m = k.measure_between([top, placed(bottom, lean)], &ctx)?;
        let Some(Relation::ParallelPlanes(d)) = m.relation else {
            panic!("{tilt:e} {m:?}")
        };
        close(d, 10.);
        close(m.distance, 10.);
        for turn in [0., std::f64::consts::PI] {
            let world = Transform::from_rotation(Vec3::X, turn)?
                .then(&lean)?
                .then(&shift(62., 0., 0.)?)?;
            let y = if turn == 0. { 0. } else { 10. };
            let m = k.measure_between([hole, placed(hole, world)], &ctx)?;
            let Some(Relation::Axes(d)) = m.relation else {
                panic!("{tilt:e} {m:?}")
            };
            close(d, 62_f64.hypot(y));
        }
    }
    let lean = Transform::from_rotation(Vec3::Y, 1e-6)?;
    angle(
        k.measure_between([top, placed(bottom, lean)], &ctx)?,
        1e-6_f64.to_degrees(),
    );
    k.release(shape);
    Ok(())
}

#[test]
fn flat_sides_and_straight_edges_of_a_loft_are_supports() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    // Equal sections keep Bezier edges, unequal ones splines.
    for (top, walls, corners) in [(14., 2, 6), (10., 1, 2)] {
        let section = |depth: f64, z: f64| -> Result<(ferritecad_types::ObjectId, Profile)> {
            let r = rectangle(20., depth, 1.)?;
            let plane = SketchPlane::world_xy().offset_by(z)?;
            let profile = Profile::new(plane, r.request.profile().outer().clone(), Vec::new())?;
            Ok((ferritecad_types::ObjectId::new(), profile))
        };
        let request = ferritecad_kernel::LoftRequest {
            profiles: vec![section(14., 0.)?, section(top, 30.)?],
            ruled: false,
        };
        let loft = k.loft(&request, &ctx)?.shape;
        let topology = k.shape_topology(loft)?;
        let mut parallel = 0;
        let mut angles = 0;
        let sides: Vec<_> = topology
            .entities(Kind::Face)
            .filter(|&f| k.face_plane(f).is_ok_and(|(_, n, _)| n[2].abs() < 0.5))
            .collect();
        assert_eq!(sides.len(), 4);
        for (i, &a) in sides.iter().enumerate() {
            for &b in &sides[..i] {
                match k.measure_between([part(a), part(b)], &ctx)?.relation {
                    Some(Relation::ParallelPlanes(d)) => {
                        assert!((d - 20.).abs() < 1e-7 || (d - 14.).abs() < 1e-7, "{d}");
                        parallel += 1;
                    }
                    Some(Relation::Angle { .. }) => angles += 1,
                    other => panic!("{other:?}"),
                }
            }
        }
        assert_eq!((parallel, angles), (walls, 6 - walls));
        let upright: Vec<_> = topology
            .entities(Kind::Edge)
            .filter(|&e| {
                let [a, b] = k
                    .analytic_edge(e)
                    .expect("straight edge")
                    .ends
                    .map(|p| k.vertex_point(p).expect("point"));
                a.z != b.z
            })
            .collect();
        assert_eq!(upright.len(), 4);
        let mut lines = 0;
        for (i, &a) in upright.iter().enumerate() {
            for &b in &upright[..i] {
                match k.measure_between([part(a), part(b)], &ctx)?.relation {
                    Some(Relation::ParallelLines(_)) => lines += 1,
                    Some(Relation::Angle { .. }) => {}
                    other => panic!("{other:?}"),
                }
            }
        }
        assert_eq!(lines, corners);
        k.release(loft);
    }
    Ok(())
}
