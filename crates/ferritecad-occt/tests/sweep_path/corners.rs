// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_kernel::NamingInput;

struct Section {
    sketch: Sketch,
    area: f64,
    // x in the sketch is opposite the path's left normal.
    centroid: f64,
    // Arc length of each boundary and its line centroid in the same frame.
    walls: Vec<(f64, f64)>,
}

fn polygon(mut sketch: Sketch, area: f64, centroid: f64) -> Section {
    sketch.plane = id(11);
    let walls = sketch
        .curves
        .iter()
        .map(|c| {
            let SketchGeometry::Line { start, end } = c.geometry else {
                unreachable!()
            };
            (
                (end.x - start.x).hypot(end.y - start.y),
                -start.x.midpoint(end.x),
            )
        })
        .collect();
    Section {
        sketch,
        area,
        centroid,
        walls,
    }
}

fn section(kind: &str, n: f64) -> Result<Section> {
    let x = -n;
    let (geometry, area, perimeter) = match kind {
        "square" => return Ok(polygon(square(x)?, 4., n)),
        "angle" => {
            let mut l = polyline(&[
                [x - 1., -1.],
                [x + 1., -1.],
                [x + 1., 0.],
                [x, 0.],
                [x, 1.],
                [x - 1., 1.],
                [x - 1., -1.],
            ]);
            for (i, c) in l.curves.iter_mut().enumerate() {
                c.id = curve(i);
            }
            return Ok(polygon(l, 3., n + 1. / 6.));
        }
        "round" => (
            SketchGeometry::Circle {
                center: Point2 { x, y: 0. },
                radius: 1.,
            },
            PI,
            2. * PI,
        ),
        "spline" => {
            // The four equal chords give cubic quarters with controls
            // (1,0), (1,1/2), (1/2,1), (0,1). Integrate x dy exactly
            // for area, and speed independently for the wall perimeter.
            let points = [(1., 0.), (0., 1.), (-1., 0.), (0., -1.)]
                .into_iter()
                .enumerate()
                .map(|(i, (u, y))| SplinePoint {
                    id: curve(70 + i),
                    at: Point2 { x: x + u, y },
                })
                .collect();
            let length = (0..4096)
                .map(|i| {
                    let t = (i as f64 + 0.5) / 4096.;
                    (1.5 * t * (2. - t)).hypot(1.5 * (1. - t * t))
                })
                .sum::<f64>()
                / 4096.;
            (
                SketchGeometry::Spline {
                    points,
                    closed: true,
                },
                61. / 20.,
                4. * length,
            )
        }
        _ => unreachable!(),
    };
    let sketch = Sketch {
        plane: id(11),
        curves: vec![SketchCurve {
            projection: None,
            id: curve(0),
            construction: false,
            geometry,
        }],
        constraints: vec![],
    };
    Ok(Section {
        sketch,
        area,
        centroid: n,
        walls: vec![(perimeter, n)],
    })
}

fn rounded_frame() -> Sketch {
    chain(vec![
        line(10, [0., 0.], [0., 30.]),
        arc(11, -10., 30., 10., 0., Q),
        line(12, [-10., 40.], [-50., 40.]),
        arc(13, -50., 30., 10., Q, PI),
        line(14, [-60., 30.], [-60., 0.]),
        line(15, [-60., 0.], [0., 0.]),
    ])
}

// Each run is (length, sum of signed half-angle tangents at both ends
// plus any continuous turn). Use specified dimensions, not kernel results.
type Route = (String, Sketch, Vec<(f64, f64)>, bool);
fn routes() -> Vec<Route> {
    let mut routes = Vec::new();
    for a in [5_f64, 90., 135., 175.] {
        let t = a.to_radians();
        let line = polyline(&[
            [0., 0.],
            [0., 120.],
            [-120. * t.sin(), 120. + 120. * t.cos()],
        ]);
        routes.push((
            format!("turn-{a}"),
            line,
            vec![(120., (t / 2.).tan()); 2],
            false,
        ));
    }
    routes.extend([
        (
            "zigzag".into(),
            polyline(&[[0., 0.], [0., 30.], [-20., 30.], [-20., 60.]]),
            vec![(30., 1.), (20., 0.), (30., -1.)],
            false,
        ),
        (
            "stairs".into(),
            polyline(&[
                [0., 0.],
                [0., 40.],
                [20., 40.],
                [20., 50.],
                [50., 50.],
                [50., 80.],
            ]),
            vec![(40., -1.), (20., 0.), (10., 0.), (30., 0.), (30., 1.)],
            false,
        ),
        (
            "frame".into(),
            frame(60., 40.),
            vec![(40., 2.), (60., 2.), (40., 2.), (60., 2.)],
            true,
        ),
        (
            "rounded".into(),
            rounded_frame(),
            vec![
                (30., 1.),
                (10. * Q, Q),
                (40., 0.),
                (10. * Q, Q),
                (30., 1.),
                (60., 2.),
            ],
            true,
        ),
    ]);
    routes
}

// Transport rotates about Y. A mitre cannot change the projection
// along this axis, including when its maximum lies inside a spline.
fn straight_spline_bounds(k: &mut OcctKernel) -> Result<[f64; 2]> {
    let tmp = tempfile::tempdir()?;
    let mut doc = base(
        &tmp.path().join("straight.fcad"),
        section("spline", 0.)?.sketch,
        chain(vec![line(10, [0., 0.], [0., 30.])]),
        Transform::IDENTITY,
    )?;
    doc.write_changes(&[sweep(SolidOperation::NewBody, false)])?;
    let b = rebuild_cold(&doc, k, &OperationContext::default())?;
    let bounds = k.projected_bounds(b.shape(id(7)).expect("straight sweep"), Vec3::Y)?;
    b.release_all(k);
    Ok(bounds)
}

pub(super) fn append_measurements(k: &mut OcctKernel, table: &mut String) -> Result<()> {
    let straight = straight_spline_bounds(k)?;
    for (name, spine, runs, closed) in routes() {
        for kind in ["square", "round", "spline", "angle"] {
            for n in [0., 2., -2.] {
                let case = format!("{name}-{kind}-{n}");
                let Section {
                    sketch,
                    area,
                    centroid,
                    walls,
                } = section(kind, n)?;
                let distance = |n: f64| runs.iter().map(|(l, c)| l - n * c).sum::<f64>();
                let tmp = tempfile::tempdir()?;
                let mut doc = base(
                    &tmp.path().join("s.fcad"),
                    sketch,
                    spine.clone(),
                    Transform::IDENTITY,
                )?;
                doc.write_changes(&[sweep(SolidOperation::NewBody, false)])?;
                let b = rebuild_cold(&doc, k, &OperationContext::default())?;
                assert!(b.all_built(), "{case}: {:?}", b.report());
                verify(
                    &b,
                    k,
                    area * distance(centroid),
                    walls.len() * runs.len() + if closed { 0 } else { 2 },
                )?;
                let h = b.shape(id(7)).expect("sweep");
                if kind == "spline" {
                    for (actual, expected) in
                        k.projected_bounds(h, Vec3::Y)?.into_iter().zip(straight)
                    {
                        assert!(
                            (actual - expected).abs() <= 1e-7,
                            "{case}: {actual} vs {expected}"
                        );
                    }
                }
                assert_eq!(
                    b.topology().features[&id(7)].ambiguous().count(),
                    0,
                    "{case}"
                );
                let history = k.naming_history(h)?;
                let mut pairs = std::collections::BTreeSet::new();
                for face in b.topology().features[&id(7)].topology.entities(Kind::Face) {
                    let mut pair = [None; 2];
                    for (source, _, target) in &history.relations {
                        if *target == Some(face)
                            && let NamingInput::Section {
                                plane,
                                curve,
                                end: None,
                            } = source
                        {
                            pair[usize::from(*plane == id(21))] = Some(*curve);
                        }
                    }
                    let expected = match pair {
                        [Some(p), Some(s)] => {
                            let (w, n) = walls[(0..walls.len())
                                .find(|&i| curve(i) == p)
                                .expect("section curve")];
                            let (l, c) = runs[(0..runs.len())
                                .find(|&i| curve(10 + i) == s)
                                .expect("path curve")];
                            assert!(pairs.insert((p, s)), "{case}: repeated wall");
                            w * (l - n * c)
                        }
                        [None, None] if !closed => area,
                        _ => unreachable!("missing wall history"),
                    };
                    let Measurement::Face { area: actual, .. } = k.measure(h, Some(face))? else {
                        unreachable!()
                    };
                    assert!(
                        (actual - expected).abs() <= 1e-7 * expected,
                        "{case}: {actual} vs {expected}"
                    );
                }
                assert_eq!(pairs.len(), runs.len() * walls.len());
                let area = total_area(k, h)?;
                append_row(table, &case, &b, k, area)?;
                b.release_all(k);
            }
        }
    }
    Ok(())
}

#[test]
fn shallow_and_nearly_reversing_mitres_keep_the_same_names_and_exact_cut() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    for kind in ["square", "round", "spline"] {
        let mut names = None;
        for t in [
            Q,
            0.2_f64.to_radians(),
            179_f64.to_radians(),
            PI - 0.025,
            // A solver residue, then a round rim 3e-7 mm off its plane.
            1e-11,
            3e-7,
        ] {
            let l = if t > 3. { 500. } else { 50. };
            let spine = polyline(&[[0., 0.], [0., l], [-l * t.sin(), l + l * t.cos()]]);
            let sect = section(kind, 0.5)?;
            let tmp = tempfile::tempdir()?;
            let mut doc = base(
                &tmp.path().join("turn.fcad"),
                sect.sketch,
                spine,
                Transform::IDENTITY,
            )?;
            doc.write_changes(&[sweep(SolidOperation::NewBody, false)])?;
            let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
            verify(
                &b,
                &mut k,
                sect.area * (2. * l - (t / 2.).tan()),
                2 * sect.walls.len() + 2,
            )?;
            let current = b.topology().features[&id(7)]
                .bindings
                .keys()
                .cloned()
                .collect::<Vec<_>>();
            if let Some(ref reference) = names {
                assert_eq!(&current, reference, "{kind} {t}");
            } else {
                names = Some(current);
            }
            b.release_all(&mut k);
        }
    }
    Ok(())
}

#[test]
fn a_tangent_joint_may_keep_the_rounding_of_the_sketch_solver() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    for (t, built) in [(1.4e-11_f64, true), (-9e-8, true), (2e-7, false)] {
        let tmp = tempfile::tempdir()?;
        let mut doc = base(
            &tmp.path().join("joint.fcad"),
            section("round", 0.)?.sketch,
            chain(vec![
                line(10, [0., 0.], [0., 20.]),
                arc(11, -10. * t.cos(), 20. - 10. * t.sin(), 10., t, Q),
            ]),
            Transform::IDENTITY,
        )?;
        doc.write_changes(&[sweep(SolidOperation::NewBody, false)])?;
        let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        assert_eq!(b.all_built(), built, "{t}: {:?}", b.report());
        if built {
            verify(&b, &mut k, PI * (20. + 10. * Q), 4)?;
        }
        b.release_all(&mut k);
    }
    Ok(())
}
