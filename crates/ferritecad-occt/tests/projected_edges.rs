// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/projection_model.rs"]
mod projection_model;
use SketchConstraintRule as Rule;
use SketchGeometry as G;
use SketchPointSelector as At;
use ferritecad_document::*;
use ferritecad_eval::{rebuild_cold, solve_sketch};
use ferritecad_kernel::{OperationContext, SubShapeKind as Kind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Result, StableEntityId as Id};
use projection_model::*;
use std::f64::consts::PI;

fn ready(solver: bool) -> bool {
    ferritecad_fixtures::native_dependencies(&[
        (ferritecad_occt::is_available(), "OCCT"),
        (!solver || ferritecad_eval::solver_available(), "PlaneGCS"),
    ])
}
fn point(x: f64, y: f64) -> Point2 {
    Point2::new(x, y).expect("finite")
}
fn rule(rule: Rule) -> SketchConstraint {
    SketchConstraint {
        id: Id::new(),
        rule,
    }
}

#[test]
fn projections_are_rigid_in_the_solver() -> Result<()> {
    if !ready(true) {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut doc = base(&tmp.path().join("pins.fcad"))?;
    doc.write_changes(&block(10, 0., 10., 10.)?)?;
    doc.write_changes(&block(20, 5., 10., 10.)?)?;
    doc.write_changes(&[combine(10, &[20], SolidOperation::Add)])?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let entity = |kind| {
        let name = b.topology().features[&id(13)]
            .bindings
            .keys()
            .find(|n| n.kind == kind)
            .expect("built fixture");
        EntityReference::new(ReferenceMeaning {
            producer: b.topology().producer(&name.digest).expect("built fixture"),
            digest: name.digest,
            kind: if kind == Kind::Edge {
                EntityKind::Edge
            } else {
                EntityKind::Vertex
            },
            selection: Selection::One,
        })
    };
    let center = point(1.25, 3.75);
    for (geometry, selector, expected) in [
        (G::Point { at: center }, At::At, center),
        (
            G::Line {
                start: center,
                end: point(5., 4.),
            },
            At::Start,
            center,
        ),
        (
            G::Circle {
                center,
                radius: 7.25,
            },
            At::Center,
            center,
        ),
        (
            G::Arc {
                center,
                radius: 7.25,
                start_angle: 0.,
                end_angle: 1.8,
            },
            At::Start,
            point(8.5, 3.75),
        ),
    ] {
        let fixed = Id::new();
        let moving = Id::new();
        let s = Sketch {
            plane: id(1),
            curves: vec![
                SketchCurve {
                    id: fixed,
                    construction: true,
                    projection: Some(Box::new(Projection {
                        result: id(13),
                        entity: entity(if selector == At::At {
                            Kind::Vertex
                        } else {
                            Kind::Edge
                        }),
                    })),
                    geometry,
                },
                SketchCurve {
                    id: moving,
                    construction: true,
                    projection: None,
                    geometry: G::Point { at: point(10., 9.) },
                },
            ],
            constraints: vec![rule(Rule::Coincident {
                a: SketchPointRef::new(fixed, selector),
                b: SketchPointRef::new(moving, At::At),
            })],
        };
        let (solved, report) = solve_sketch(&s, id(30))?.expect("built fixture");
        assert_eq!(report.degrees_of_freedom(), 0, "{:?}", s.curves[0]);
        assert!(report.redundant().is_empty());
        assert_eq!(solved.curves[0], s.curves[0]);
        let G::Point { at } = solved.curves[1].geometry else {
            unreachable!()
        };
        assert!((at.x - expected.x).hypot(at.y - expected.y) < 1e-7);
    }

    let fixed = cid(110);
    let mobile = cid(111);
    let segment = |id| {
        SketchSegmentRef::new(
            SketchPointRef::new(id, At::Start),
            SketchPointRef::new(id, At::End),
        )
    };
    let support = G::Line {
        start: point(0., 0.),
        end: point(4., 0.),
    };
    let ring = G::Circle {
        center: point(2., 1.),
        radius: 3.25,
    };
    for (reference, free, relation, dof) in [
        (
            support.clone(),
            G::Point { at: point(1., 0.1) },
            Rule::PointOnCurve {
                point: SketchPointRef::new(mobile, At::At),
                curve: fixed,
            },
            1,
        ),
        (
            support.clone(),
            G::Line {
                start: point(1., 1.),
                end: point(5., 1.1),
            },
            Rule::Parallel {
                a: segment(fixed),
                b: segment(mobile),
            },
            3,
        ),
        (
            support,
            ring.clone(),
            Rule::Tangent(SketchTangency::Curves {
                curve_a: fixed,
                curve_b: mobile,
            }),
            2,
        ),
        (
            ring,
            G::Circle {
                center: point(2., 3.),
                radius: 4.,
            },
            Rule::Coincident {
                a: SketchPointRef::new(fixed, At::Center),
                b: SketchPointRef::new(mobile, At::Center),
            },
            1,
        ),
    ] {
        let s = Sketch {
            plane: id(1),
            curves: vec![
                SketchCurve {
                    id: fixed,
                    construction: true,
                    projection: Some(Box::new(Projection {
                        result: id(13),
                        entity: entity(Kind::Edge),
                    })),
                    geometry: reference,
                },
                SketchCurve {
                    id: mobile,
                    construction: true,
                    projection: None,
                    geometry: free,
                },
            ],
            constraints: vec![rule(relation)],
        };
        let (solved, report) = solve_sketch(&s, id(30))?.expect("solved drawing");
        assert_eq!(report.degrees_of_freedom(), dof);
        assert_eq!(solved.curves[0], s.curves[0]);
        assert_ne!(solved.curves[1], s.curves[1]);
    }

    // Real coordinates carry rounding. The pins of an arc must not state
    // its radius twice, or a line tangent at its end contradicts them.
    for (n, turn) in [1.8, -4.6, PI, -PI]
        .into_iter()
        .cycle()
        .take(40)
        .enumerate()
    {
        let k = n as f64;
        let center = point(383.7217111 + 17.31 * k, -90.4371 - 7.77 * k);
        let radius = 3.217 + 1.13 * k;
        let from = 0.37 + 0.61 * k;
        let arc = G::Arc {
            center,
            radius,
            start_angle: from,
            end_angle: from + turn,
        };
        let end = point(
            center.x + radius * (from + turn).cos(),
            center.y + radius * (from + turn).sin(),
        );
        let s = Sketch {
            plane: id(1),
            curves: vec![
                SketchCurve {
                    id: fixed,
                    construction: true,
                    projection: Some(Box::new(Projection {
                        result: id(13),
                        entity: entity(Kind::Edge),
                    })),
                    geometry: arc,
                },
                SketchCurve {
                    id: mobile,
                    construction: true,
                    projection: None,
                    geometry: G::Line {
                        start: point(end.x + 0.1, end.y - 0.2),
                        end: point(
                            2. * end.x - center.x + end.y - center.y,
                            2. * end.y - center.y - end.x + center.x,
                        ),
                    },
                },
            ],
            constraints: vec![rule(Rule::Tangent(SketchTangency::Ends {
                a: SketchPointRef::new(fixed, At::End),
                b: SketchPointRef::new(mobile, At::Start),
            }))],
        };
        let (solved, report) = solve_sketch(&s, id(30))?.expect("solved drawing");
        assert_eq!(report.degrees_of_freedom(), 1, "{n}");
        assert!(report.redundant().is_empty(), "{n}");
        assert_eq!(solved.curves[0], s.curves[0]);
        let G::Line { start, end: tip } = solved.curves[1].geometry else {
            unreachable!()
        };
        assert!((start.x - end.x).hypot(start.y - end.y) < 1e-7, "{n}");
        let along = (tip.x - start.x) * (end.x - center.x) + (tip.y - start.y) * (end.y - center.y);
        assert!(along.abs() < 1e-6 * radius, "{n}: {along}");
    }
    b.release_all(&mut k);
    Ok(())
}

#[path = "support/measurement.rs"]
mod measurement;
use SolidOperation::*;
use ferritecad_fixtures::{
    datum_planes::{circle, sweep_face},
    result_sets::{extrusion, rectangle},
};
use ferritecad_kernel::{GeometryKernel, NamingInput};
use ferritecad_types::{Transform, Vec3};

fn last_line() -> G {
    G::Line {
        start: point(-100., -100.),
        end: point(-120., -110.),
    }
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() <= 1e-9, "{a} != {b}");
}

#[test]
fn projected_profiles_ignore_stored_coordinates_and_keep_names() -> Result<()> {
    if !ready(false) {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let ctx = OperationContext::default();
    let mut k = OcctKernel::new()?;
    let mut table = measurement::header();
    for (case, offset, angle, turn) in [
        ("face", 0., 0., 0.),
        ("below", -5., 0., 0.),
        ("inclined", 0., 0.43, 0.),
        ("turned", -1.25, 0., 0.72),
    ] {
        let path = tmp.path().join(format!("{case}.fcad"));
        let mut d = base(&path)?;
        let w = 23.375;
        let h = 13.625;
        let z = 11.75;
        let rotated = Transform::from_rotation(Vec3::Y, turn)?;
        d.write_changes(&[EditChange::AddDatumPlane {
            object: id(2),
            name: None,
            plane: DatumPlane::Fixed { placement: rotated },
        }])?;
        d.write_changes(&body(
            10,
            rectangle(id(2), [0., 0.], [w, h])?,
            extrusion(id(11), NewBody, z)?,
        ))?;
        let b = rebuild_cold(&d, &mut k, &ctx)?;
        let cap = sweep_face(&b, &mut k, id(12), NamingInput::Cap { end: true })?;
        let top = b
            .topology()
            .resolve(EntityKind::Face, id(3), id(12), &[cap])?[0];
        let names = &b.topology().features[&id(12)];
        let mut edges = names
            .topology
            .entities(Kind::Edge)
            .filter(|e| names.topology.adjacent_faces[e].contains(&top))
            .collect::<Vec<_>>();
        assert_eq!(edges.len(), 4);
        edges.sort_by_key(|e| names.entities[e]);
        let plane = if angle == 0. {
            DatumPlane::Face {
                result: id(12),
                face: cap,
                offset_mm: Expression::constant(offset)?,
            }
        } else {
            DatumPlane::Fixed {
                placement: Transform::from_rotation(Vec3::X, angle)?,
            }
        };
        let mut edits = vec![
            EditChange::AddDatumPlane {
                object: id(3),
                name: Some("Surface".into()),
                plane,
            },
            sketch(31, 3),
        ];
        for (i, edge) in edges.iter().enumerate() {
            edits.push(add(31, 300 + i, link(&b, 12, *edge), last_line(), false));
        }
        let length = 2.375;
        edits.push(EditChange::AddBody {
            object: id(30),
            name: Some("Trace".into()),
            feature_object: id(32),
            feature_name: None,
            feature: extrusion(id(31), NewBody, length)?,
        });
        // Use the same projected loop as a blind pocket in a larger blank.
        edits.extend(body(
            40,
            rectangle(id(3), [-45., -45.], [45., 45.])?,
            extrusion(id(41), NewBody, 6.)?,
        ));
        edits.push(EditChange::AddFeature {
            object: id(43),
            body: id(40),
            name: None,
            feature: extrusion(id(31), Cut, length)?,
        });
        b.release_all(&mut k);
        d.write_changes(&edits)?;
        let mut cache = CacheStore::open(
            tmp.path().join(format!("{case}.db")),
            d.meta().document_id,
            k.identity().id(),
            k.identity().version(),
        )?;
        let mut previous = None;
        for (n, height) in [z, z + 1.5, z + 1.5].into_iter().enumerate() {
            if n == 1 {
                d.write_changes(&[depth(12, height)?])?;
            }
            d.close()?;
            d = Document::open(&path)?;
            let (b, events) = ferritecad_eval::rebuild_cached(&d, &mut k, &mut cache, &ctx)?;
            assert!(b.all_built(), "{case} {:?}", b.report());
            if n == 2 {
                assert!(
                    events
                        .iter()
                        .all(|e| e.outcome == ferritecad_eval::CacheOutcome::Hit),
                    "{events:?}"
                );
            }
            let shown = b.sketch_presentation(id(31)).expect("built fixture");
            let mut sides = Vec::new();
            for c in shown.curves() {
                let G::Line { start, end } = c.geometry() else {
                    unreachable!()
                };
                sides.push((start.x - end.x).hypot(start.y - end.y));
                if angle == 0. {
                    let p = shown
                        .plane()
                        .to_model(ferritecad_kernel::PlanarPoint::new(start.x, start.y)?)?;
                    close(p.x * turn.sin() + p.z * turn.cos(), height + offset);
                }
            }
            sides.sort_by(f64::total_cmp);
            for (actual, expected) in
                sides
                    .into_iter()
                    .zip([h * angle.cos(), h * angle.cos(), w, w])
            {
                close(actual, expected);
            }
            let vol = k.shape_stats(b.shape(id(32)).expect("built fixture"))?.1;
            assert!((vol - w * h * angle.cos() * length).abs() < 1e-7 * vol);
            let pocket = k.shape_stats(b.shape(id(43)).expect("pocket"))?.1;
            let remaining = 90. * 90. * 6. - w * h * angle.cos() * length;
            assert!((pocket - remaining).abs() < 1e-7 * remaining);
            table.push_str(&measurement::row(
                &format!("pocket_{case}_{n}"),
                &b,
                &mut k,
                id(43),
            )?);
            table.push('\n');
            let current = b.topology().features[&id(32)]
                .bindings
                .keys()
                .copied()
                .collect::<Vec<_>>();
            if let Some(saved) = previous {
                assert_eq!(saved, current);
            }
            previous = Some(current);
            table.push_str(&measurement::row(
                &format!("{case}_{n}"),
                &b,
                &mut k,
                id(32),
            )?);
            table.push('\n');
            b.release_all(&mut k);
        }
    }
    if let Some(root) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        std::fs::write(
            std::path::Path::new(&root).join("projected-edges.tsv"),
            table,
        )?;
    }
    Ok(())
}

fn fixed(n: usize, placement: Transform) -> EditChange {
    EditChange::AddDatumPlane {
        object: id(n),
        name: None,
        plane: DatumPlane::Fixed { placement },
    }
}
fn side() -> Result<EditChange> {
    Ok(fixed(
        2,
        Transform::from_rows([[1., 0., 0., 0.], [0., 0., -1., 10.], [0., 1., 0., 0.]])?,
    ))
}
fn front(
    b: &ferritecad_eval::RebuildResult,
    k: &mut OcctKernel,
    n: usize,
    height: f64,
) -> Result<Projection> {
    for edge in b.topology().features[&id(n)].topology.entities(Kind::Edge) {
        let [a, c] = k.analytic_edge(edge)?.ends;
        if [k.vertex_point(a)?, k.vertex_point(c)?]
            .iter()
            .all(|p| (p.y - 10.).abs() < 1e-9 && (p.z - height).abs() < 1e-9)
        {
            return Ok(link(b, n, edge));
        }
    }
    Err(ferritecad_types::CadError::input("missing front edge"))
}

#[test]
fn chamfer_drives_hole_across_fractional_depths() -> Result<()> {
    if !ready(true) {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut d = base(&tmp.path().join("plate.fcad"))?;
    let ctx = OperationContext::default();
    let mut k = OcctKernel::new()?;
    let (w, z, c, r, x, margin) = (23.625, 14.125, 0.875, 1.375, 6.25, 3.75);
    d.write_changes(&block(10, 0., w, z)?)?;
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    let edge = front(&b, &mut k, 12, z)?;
    b.release_all(&mut k);
    d.write_changes(&[
        side()?,
        sketch(31, 2),
        EditChange::AddFeature {
            object: id(13),
            body: id(10),
            name: Some("Bevel".into()),
            feature: FeatureAddition::Chamfer {
                edges: vec![edge.entity],
                distance_mm: Expression::constant(c)?,
            },
        },
    ])?;
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    let top = front(&b, &mut k, 13, z - c)?;
    let mut edits = vec![];
    let center = point(x, z - c - margin);
    let hole = cid(400);
    let labels = ObjectLabels::new(&d.objects()?);
    for e in b.topology().features[&id(13)].topology.entities(Kind::Edge) {
        let source = link(&b, 13, e);
        let [a, bv] = k.analytic_edge(e)?.ends;
        let left = [k.vertex_point(a)?, k.vertex_point(bv)?]
            .iter()
            .all(|p| (p.y - 10.).abs() < 1e-9 && p.x.abs() < 1e-9);
        if !left && source.entity.meaning != top.entity.meaning {
            continue;
        }
        let G::Line { start, end } = b.project_curve(
            &mut k,
            id(31),
            b.plane(id(2)).expect("built fixture"),
            source,
            &labels,
            ctx.tolerance(),
        )?
        else {
            unreachable!()
        };
        let cross =
            (end.x - start.x) * (center.y - start.y) - (end.y - start.y) * (center.x - start.x);
        let line = if left { 301 } else { 300 };
        edits.push(add(31, line, source, last_line(), true));
        edits.push(EditChange::AddConstraint {
            sketch: id(31),
            constraint: rule(Rule::PointLineDistance {
                point: SketchPointRef::new(hole, At::Center),
                line: cid(line),
                side: if cross > 0. {
                    LineSide::Left
                } else {
                    LineSide::Right
                },
                distance: Expression::constant(if left { x } else { margin })?,
            }),
        });
    }
    assert_eq!(edits.len(), 4);
    b.release_all(&mut k);
    edits.insert(
        0,
        EditChange::AddCurve {
            sketch: id(31),
            curve: SketchCurve {
                id: hole,
                projection: None,
                geometry: G::Circle { center, radius: r },
                construction: false,
            },
        },
    );
    edits.push(EditChange::AddConstraint {
        sketch: id(31),
        constraint: rule(Rule::Radius {
            curve: hole,
            radius: Expression::constant(r)?,
        }),
    });
    edits.push(EditChange::AddFeature {
        object: id(14),
        body: id(10),
        name: None,
        feature: extrusion(id(31), Cut, 10.)?,
    });
    d.write_changes(&edits)?;
    let mut names = None;
    for i in 0..36 {
        let height = z + 3.3 * (i as f64 * 0.887).sin();
        d.write_changes(&[depth(12, height)?])?;
        let b = rebuild_cold(&d, &mut k, &ctx)?;
        assert!(b.all_built(), "{:?}", b.report());
        let G::Circle { center, .. } = b
            .sketch_presentation(id(31))
            .expect("built fixture")
            .curves()[0]
            .geometry()
        else {
            unreachable!()
        };
        close(center.x, x);
        close(center.y, height - c - margin);
        let vol = k.shape_stats(b.shape(id(14)).expect("built fixture"))?.1;
        let expected = w * (10. * height - c * c / 2.) - std::f64::consts::PI * r * r * 10.;
        assert!((vol - expected).abs() < 1e-7 * expected);
        let now = b.topology().features[&id(14)]
            .bindings
            .keys()
            .copied()
            .collect::<Vec<_>>();
        if let Some(old) = names {
            assert_eq!(old, now);
        }
        names = Some(now);
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn circles_vertices_and_major_arcs_follow_their_planes() -> Result<()> {
    if !ready(false) {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let ctx = OperationContext::default();
    let mut k = OcctKernel::new()?;
    for arc in [false, true] {
        let mut d = base(&tmp.path().join(format!("round-{arc}.fcad")))?;
        let (x, y, r, theta) = (4.25, 6.5, 3.625, 4.25_f64);
        let mut drawing = circle(id(1), [x, y], r)?;
        if arc {
            drawing.curves[0].geometry = G::Arc {
                center: point(x, y),
                radius: r,
                start_angle: 0.,
                end_angle: theta,
            };
            drawing.curves.push(SketchCurve {
                id: Id::new(),
                construction: false,
                projection: None,
                geometry: G::Line {
                    start: point(x + r * theta.cos(), y + r * theta.sin()),
                    end: point(x + r, y),
                },
            });
        }
        d.write_changes(&body(10, drawing, extrusion(id(11), NewBody, 8.)?))?;
        d.write_changes(&[
            fixed(2, Transform::from_rotation(Vec3::X, std::f64::consts::PI)?),
            side_plane(3)?,
            sketch(31, 2),
        ])?;
        let b = rebuild_cold(&d, &mut k, &ctx)?;
        let e = b.topology().features[&id(12)]
            .topology
            .entities(Kind::Edge)
            .find(|e| k.analytic_edge(*e).expect("built fixture").circle.is_some())
            .expect("built fixture");
        let v = k.analytic_edge(e)?.ends[0];
        let src = link(&b, 12, e);
        let labels = ObjectLabels::new(&d.objects()?);
        let project = |k: &mut OcctKernel, n| {
            b.project_curve(
                k,
                id(31),
                b.plane(id(n)).expect("built fixture"),
                src,
                &labels,
                ctx.tolerance(),
            )
        };
        assert!(
            project(&mut k, 3)
                .expect_err("tilted circle")
                .to_string()
                .contains("ellipse")
        );
        let xy = project(&mut k, 1)?;
        let rev = project(&mut k, 2)?;
        if let (
            G::Arc {
                start_angle: a,
                end_angle: b,
                ..
            },
            G::Arc {
                start_angle: u,
                end_angle: v,
                ..
            },
        ) = (&xy, &rev)
        {
            close((b - a).abs(), theta);
            close(b - a, u - v);
            close(a.cos(), u.cos());
            close(a.sin(), -u.sin());
        } else {
            assert!(!arc);
        }
        let vertex = link(&b, 12, v);
        let p = k.vertex_point(v)?;
        b.release_all(&mut k);
        d.write_changes(&[
            add(31, 300, src, xy, true),
            add(31, 301, vertex, G::Point { at: point(0., 0.) }, true),
        ])?;
        for i in 0..if arc { 1 } else { 32 } {
            let dr = (i as f64 * 0.3781).sin();
            if !arc {
                d.write_changes(&[EditChange::SetCurveGeometry {
                    sketch: id(11),
                    curve: cid(1000),
                    geometry: G::Circle {
                        center: point(x + dr, y),
                        radius: r + dr,
                    },
                }])?;
            }
            let b = rebuild_cold(&d, &mut k, &ctx)?;
            assert!(b.all_built(), "{:?}", b.report());
            let curves = b
                .sketch_presentation(id(31))
                .expect("built fixture")
                .curves();
            let (G::Circle { center, radius } | G::Arc { center, radius, .. }) =
                curves[0].geometry()
            else {
                unreachable!()
            };
            close(center.x, x + dr);
            close(center.y, -y);
            close(*radius, r + dr);
            let G::Point { at } = curves[1].geometry() else {
                unreachable!()
            };
            close(at.x, p.x + dr + (p.x - x) * dr / r);
            close(at.y, -p.y - (p.y - y) * dr / r);
            b.release_all(&mut k);
        }
    }
    Ok(())
}
fn side_plane(n: usize) -> Result<EditChange> {
    Ok(fixed(n, Transform::from_rotation(Vec3::X, 0.32)?))
}

#[test]
fn ancestry_distinguishes_carried_and_split_edges() -> Result<()> {
    if !ready(false) {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let ctx = OperationContext::default();
    let mut k = OcctKernel::new()?;
    for (op, lo, hi) in [(Cut, [7., -1.], [13., 11.]), (Add, [7., 3.], [13., 7.])] {
        let mut d = base(&tmp.path().join(format!("{op:?}.fcad")))?;
        d.write_changes(&block(10, 0., 20., 10.)?)?;
        let b = rebuild_cold(&d, &mut k, &ctx)?;
        let original = front(&b, &mut k, 12, 10.)?;
        b.release_all(&mut k);
        let mut cutter = rectangle(id(2), lo, hi)?;
        for (i, c) in cutter.curves.iter_mut().enumerate() {
            c.id = cid(500 + i);
        }
        d.write_changes(&[
            fixed(
                2,
                Transform::from_rows([[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 7.]])?,
            ),
            EditChange::AddSketch {
                object: id(21),
                name: None,
                sketch: cutter,
            },
            EditChange::AddFeature {
                object: id(13),
                body: id(10),
                name: Some("Cross".into()),
                feature: extrusion(id(21), op, 7.)?,
            },
            sketch(31, 1),
            add(
                31,
                300,
                Projection {
                    result: id(13),
                    ..original
                },
                last_line(),
                true,
            ),
        ])?;
        let b = rebuild_cold(&d, &mut k, &ctx)?;
        if op == Add {
            assert!(b.all_built(), "{:?}", b.report());
            let G::Line { start, end } =
                b.sketch_presentation(id(31)).expect("drawing").curves()[0].geometry()
            else {
                unreachable!()
            };
            close((start.x - end.x).abs(), 20.);
        } else {
            let failed = b.report().failed;
            for word in ["split", "Guide 31", "Cross"] {
                assert!(
                    failed.iter().any(|f| f.message.contains(word)),
                    "{failed:?}"
                );
            }
        }
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn a_spline_edge_is_never_substituted_with_its_chord() -> Result<()> {
    if !ready(false) {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let ctx = OperationContext::default();
    let mut k = OcctKernel::new()?;
    let mut d = base(&tmp.path().join("spline.fcad"))?;
    let mut s = rectangle(id(1), [0., 0.], [20., 10.])?;
    let G::Line { start, end } = s.curves[0].geometry else {
        unreachable!()
    };
    s.curves[0].geometry = G::Spline {
        points: [start, point(10., -2.), end]
            .into_iter()
            .enumerate()
            .map(|(i, at)| SplinePoint {
                id: cid(500 + i),
                at,
            })
            .collect(),
        closed: false,
    };
    d.write_changes(&body(10, s, extrusion(id(11), NewBody, 8.)?))?;
    d.write_changes(&[sketch(31, 1)])?;
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    let e = b.topology().features[&id(12)]
        .topology
        .entities(Kind::Edge)
        .find(|e| k.analytic_edge(*e).is_err())
        .expect("spline");
    let source = link(&b, 12, e);
    let err = b
        .project_curve(
            &mut k,
            id(31),
            b.plane(id(1)).expect("XY"),
            source,
            &ObjectLabels::new(&d.objects()?),
            ctx.tolerance(),
        )
        .expect_err("spline")
        .to_string();
    for word in ["Guide 31", "Extrude", "spline"] {
        assert!(err.contains(word), "{err}");
    }
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn straight_sides_of_a_loft_project_as_lines() -> Result<()> {
    if !ready(false) {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let ctx = OperationContext::default();
    let mut k = OcctKernel::new()?;
    let mut d = base(&tmp.path().join("loft.fcad"))?;
    let section = |n: usize, plane, min, max| -> Result<EditChange> {
        let mut sketch = rectangle(id(plane), min, max)?;
        for (i, c) in sketch.curves.iter_mut().enumerate() {
            c.id = cid(100 * n + i);
        }
        Ok(EditChange::AddSketch {
            object: id(n),
            name: None,
            sketch,
        })
    };
    d.write_changes(&[
        fixed(2, Transform::from_translation(Vec3::new(0., 0., 20.25)?)?),
        section(11, 1, [0., 0.], [20.5, 10.])?,
        section(12, 2, [3.125, 2.], [15., 9.])?,
        EditChange::AddBody {
            object: id(10),
            name: None,
            feature_object: id(13),
            feature_name: None,
            feature: FeatureAddition::Loft {
                profiles: vec![id(11), id(12)],
                ruled: false,
                operation: NewBody,
            },
        },
        sketch(31, 1),
    ])?;
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    let labels = ObjectLabels::new(&d.objects()?);
    let edges = b.topology().features[&id(13)]
        .topology
        .entities(Kind::Edge)
        .collect::<Vec<_>>();
    let mut lengths = Vec::new();
    for edge in edges {
        let G::Line { start, end } = b.project_curve(
            &mut k,
            id(31),
            b.plane(id(1)).expect("XY"),
            link(&b, 13, edge),
            &labels,
            ctx.tolerance(),
        )?
        else {
            unreachable!()
        };
        lengths.push((end.x - start.x).hypot(end.y - start.y));
    }
    let mut expected = vec![
        20.5,
        20.5,
        10.,
        10.,
        11.875,
        11.875,
        7.,
        7.,
        3.125_f64.hypot(2.),
        5.5_f64.hypot(2.),
        3.125_f64.hypot(1.),
        5.5_f64.hypot(1.),
    ];
    lengths.sort_by(f64::total_cmp);
    expected.sort_by(f64::total_cmp);
    assert_eq!(lengths.len(), expected.len());
    for (actual, expected) in lengths.into_iter().zip(expected) {
        close(actual, expected);
    }
    b.release_all(&mut k);
    Ok(())
}
