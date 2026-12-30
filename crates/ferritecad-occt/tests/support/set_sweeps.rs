// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_kernel::SubShapeKind;
use ferritecad_types::{CanonicalHasher, Vec3};

fn id(value: u64) -> ObjectId {
    format!("00000000-0000-7000-8000-{value:012x}")
        .parse()
        .expect("fixed fixture identity")
}
fn save(d: &mut Document, value: u64, payload: ObjectPayload) -> ObjectId {
    let object = id(value);
    d.write(|w| {
        w.put_object(object, None, 0, None, &payload)?;
        for dep in payload.dependencies(object) {
            w.add_dependency(dep)?;
        }
        Ok(())
    })
    .expect("fixture object");
    object
}
fn profile(d: &mut Document, value: u64, plane: ObjectId, a: [f64; 2], b: [f64; 2]) -> ObjectId {
    let mut sketch = ferritecad_fixtures::result_sets::rectangle(plane, a, b).expect("rectangle");
    for (i, curve) in sketch.curves.iter_mut().enumerate() {
        curve.id = StableEntityId::from_bytes(id(100 + value * 4 + i as u64).to_bytes())
            .expect("fixed curve identity");
    }
    save(d, value, ObjectPayload::Sketch(sketch))
}
fn sweep(
    d: &mut Document,
    value: u64,
    profile: ObjectId,
    previous: Option<ObjectId>,
    operation: SolidOperation,
    end_condition: EndCondition,
    reversed: bool,
) -> ObjectId {
    save(
        d,
        value,
        ObjectPayload::Extrude(Extrude {
            profile,
            previous,
            operation,
            regions: vec![],
            reversed,
            end_condition,
        }),
    )
}

pub(super) fn append_measurements(facts: &mut String) {
    for behind in [false, true] {
        for reversed in [false, true] {
            for operation in [SolidOperation::Cut, SolidOperation::Intersect] {
                let root = tempfile::tempdir().expect("root");
                let mut d = Document::create(root.path().join("set.fcad")).expect("document");
                let plane = save(
                    &mut d,
                    1,
                    ObjectPayload::DatumPlane(DatumPlane::Fixed {
                        placement: Transform::IDENTITY,
                    }),
                );
                let first = profile(&mut d, 2, plane, [0., 0.], [60., 40.]);
                let first = sweep(
                    &mut d,
                    3,
                    first,
                    None,
                    SolidOperation::NewBody,
                    blind(10.),
                    reversed,
                );
                let second = profile(&mut d, 4, plane, [70., 0.], [80., 10.]);
                let mut previous = sweep(
                    &mut d,
                    5,
                    second,
                    Some(first),
                    SolidOperation::Add,
                    blind(25.),
                    reversed,
                );
                let sign = if reversed { -1. } else { 1. };
                if behind {
                    let plane = save(
                        &mut d,
                        6,
                        ObjectPayload::DatumPlane(DatumPlane::Fixed {
                            placement: Transform::from_translation(
                                Vec3::new(0., 0., -30. * sign).expect("behind"),
                            )
                            .expect("placement"),
                        }),
                    );
                    let back = profile(&mut d, 7, plane, [-20., 0.], [-10., 10.]);
                    previous = sweep(
                        &mut d,
                        8,
                        back,
                        Some(previous),
                        SolidOperation::Add,
                        blind(10.),
                        reversed,
                    );
                }
                let tool_plane = save(
                    &mut d,
                    9,
                    ObjectPayload::DatumPlane(DatumPlane::Fixed {
                        placement: Transform::from_translation(
                            Vec3::new(0., 0., -sign).expect("start"),
                        )
                        .expect("placement"),
                    }),
                );
                let mut circles =
                    ferritecad_fixtures::datum_planes::circle(tool_plane, [20., 20.], 2.)
                        .expect("first tool region");
                circles.curves.extend(
                    ferritecad_fixtures::datum_planes::circle(tool_plane, [75., 5.], 2.)
                        .expect("second tool region")
                        .curves,
                );
                for (i, curve) in circles.curves.iter_mut().enumerate() {
                    curve.id = StableEntityId::from_bytes(id(200 + i as u64).to_bytes())
                        .expect("fixed tool root");
                }
                let tool = save(&mut d, 10, ObjectPayload::Sketch(circles));
                let tip = sweep(
                    &mut d,
                    11,
                    tool,
                    Some(previous),
                    operation,
                    EndCondition::ThroughAll,
                    reversed,
                );
                // Another Body is deliberately taller and never participates in the bounds.
                let unrelated = profile(&mut d, 12, plane, [200., 0.], [210., 10.]);
                sweep(
                    &mut d,
                    13,
                    unrelated,
                    None,
                    SolidOperation::NewBody,
                    blind(100.),
                    reversed,
                );
                let removed = 140. * std::f64::consts::PI;
                let cut = operation == SolidOperation::Cut;
                let expected = if cut {
                    26500. + if behind { 1000. } else { 0. } - removed
                } else {
                    removed
                };
                check(&d, tip, expected);
                let mut k = OcctKernel::new().expect("kernel");
                let built =
                    rebuild_cold(&d, &mut k, &OperationContext::default()).expect("rebuild");
                let shape = built.shape(tip).expect("result");
                k.validate_solids(shape)
                    .expect("each member valid and positive");
                let count = k.solid_count(shape).expect("solid count");
                assert_eq!(count, if cut && behind { 3 } else { 2 });
                let bounds = k
                    .projected_bounds(
                        built.shape(previous).expect("whole target"),
                        Vec3::new(0., 0., sign).expect("direction"),
                    )
                    .expect("bounds");
                assert_eq!(bounds, [if behind { -30. } else { 0. }, 25.]);
                let ObjectPayload::Extrude(e) =
                    d.object(tip).expect("object").expect("tip").payload
                else {
                    unreachable!("extrusion");
                };
                let request = ferritecad_eval::extrude_request(
                    &e,
                    built.profile(tool).expect("profile").clone(),
                    Some(bounds),
                )
                .expect("extent");
                assert_eq!(request.extent().total_length(), 27.);
                let names = &built.topology().features[&tip];
                let mut digest = CanonicalHasher::new("through-all-measured-names");
                for (name, entities) in &names.bindings {
                    digest.hash(&name.digest).u64(entities.len() as u64);
                }
                facts.push_str(&format!(
                    "{}\t{}\t{}\t{:.12}\t{:.12}\t{:.12}\t{:.12}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                    if behind { "set-behind" } else { "set" },
                    reversed,
                    if cut { "Cut" } else { "Intersect" },
                    bounds[0],
                    bounds[1],
                    request.extent().total_length(),
                    k.shape_stats(shape).expect("volume").1,
                    names.topology.entities(SubShapeKind::Face).count(),
                    names.topology.entities(SubShapeKind::Edge).count(),
                    names.topology.entities(SubShapeKind::Vertex).count(),
                    names.ambiguous().count(),
                    count,
                    digest.finish(),
                ));
                built.release_all(&mut k);
                save(
                    &mut d,
                    9,
                    ObjectPayload::DatumPlane(DatumPlane::Fixed {
                        placement: Transform::from_translation(
                            Vec3::new(0., 0., 40. * sign).expect("past entire target"),
                        )
                        .expect("placement"),
                    }),
                );
                let failed =
                    rebuild_cold(&d, &mut k, &OperationContext::default()).expect("report");
                assert_eq!(failed.report().failed.len(), 1);
                assert!(failed.report().failed[0].message.contains("nothing ahead"));
                failed.release_all(&mut k);
            }
        }
    }
}

#[test]
fn ellipse_keeps_named_faces_through_equal_radii() -> ferritecad_types::Result<()> {
    use ferritecad_kernel::{Measurement, RevolveAxis as Axis, RevolveRequest, RevolveTurn};
    use std::f64::consts::PI;
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut expected = None;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    for a in [7., 5., 3.] {
        let tmp = tempfile::tempdir()?;
        let mut d = Document::create(tmp.path().join("ellipse.fcad"))?;
        let placement = Transform::from_rotation(Vec3::X, 0.73)?;
        let plane = save(
            &mut d,
            1,
            ObjectPayload::DatumPlane(DatumPlane::Fixed { placement }),
        );
        let curve = SketchCurve {
            id: StableEntityId::from_bytes(id(33).to_bytes())?,
            projection: None,
            construction: false,
            geometry: SketchGeometry::Ellipse {
                center: Point2::new(20., 0.)?,
                semi_a: a,
                semi_b: 5.,
                angle: 0.43,
                trim: None,
            },
        };
        let sketch = save(
            &mut d,
            2,
            ObjectPayload::Sketch(Sketch {
                plane,
                curves: vec![curve],
                constraints: vec![],
            }),
        );
        let f = sweep(
            &mut d,
            3,
            sketch,
            None,
            SolidOperation::NewBody,
            blind(4.),
            false,
        );
        let b = rebuild_cold(&d, &mut k, &ctx)?;
        assert!(b.all_built(), "{:?}", b.report());
        let shape = b.shape(f).expect("solid");
        let Measurement::Body { volume, area, .. } = k.measure(shape, None)? else {
            unreachable!()
        };
        let base = PI * a * 5.;
        let perimeter = (0..4096)
            .map(|i| {
                let (s, c) = (2. * PI * f64::from(i) / 4096.).sin_cos();
                (a * s).hypot(5. * c)
            })
            .sum::<f64>()
            * 2.
            * PI
            / 4096.;
        assert!((volume / (4. * base) - 1.).abs() < 1e-7, "{volume}");
        assert!(
            (area / (2. * base + 4. * perimeter) - 1.).abs() < 1e-7,
            "{area}"
        );
        let names = &b.topology().features[&f];
        let faces = names
            .bindings
            .keys()
            .filter(|n| n.kind == SubShapeKind::Face)
            .copied()
            .collect::<Vec<_>>();
        assert_eq!(faces.len(), 3);
        assert_eq!(expected.get_or_insert(faces.clone()), &faces);
        let mut found = 0;
        for edge in names.topology.entities(SubShapeKind::Edge) {
            if let Some(span) = k.analytic_edge(edge)?.ellipse {
                found += 1;
                let Measurement::Edge { length, .. } = k.measure(shape, Some(edge))? else {
                    unreachable!()
                };
                assert!((length - perimeter).abs() < 1e-7, "{length} vs {perimeter}");
                let el = span.project(
                    *b.profile(sketch).expect("profile").plane(),
                    ferritecad_kernel::PlanarPoint::ORIGIN,
                    true,
                    false,
                )?;
                assert!((el.a - a.max(5.)).abs() < 1e-8 && (el.b - a.min(5.)).abs() < 1e-8);
                assert!(
                    (el.point(el.parameter(ferritecad_kernel::PlanarPoint::new(
                        20. + a * 0.43f64.cos(),
                        a * 0.43f64.sin()
                    )?))
                    .x - 20.
                        - a * 0.43f64.cos())
                    .abs()
                        < 1e-7
                );
            }
        }
        assert_eq!(found, 2);
        let turn = k
            .revolve(
                &RevolveRequest::new(
                    b.profile(sketch).expect("profile").clone(),
                    Axis::PlaneY,
                    RevolveTurn::Full,
                ),
                &ctx,
            )?
            .shape;
        assert!((k.shape_stats(turn)?.1 / (base * 40. * PI) - 1.).abs() < 1e-7);
    }
    Ok(())
}

#[test]
fn ellipse_from_oblique_cylinder_section_projects_without_fitting() -> ferritecad_types::Result<()>
{
    use ferritecad_kernel::{
        BooleanKind, BooleanRequest, ExtrudeExtent, ExtrudeRequest, PlanarPoint, Profile,
        ProfileLoop, ProfileSegment, SegmentGeometry, SketchPlane,
    };
    use ferritecad_types::Point3;
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let circle = ProfileSegment::new(
        StableEntityId::new(),
        SegmentGeometry::circle(PlanarPoint::ORIGIN, 4.)?,
    );
    let cylinder = Profile::new(
        SketchPlane::world_xy(),
        ProfileLoop::closed_curve(circle)?,
        vec![],
    )?;
    let stock = k
        .extrude(
            &ExtrudeRequest::new(cylinder, ExtrudeExtent::blind(15.)?, false),
            &ctx,
        )?
        .shape;
    let xz = SketchPlane::new(Point3::new(0., 10., 0.)?, Vec3::X, Vec3::new(0., -1., 0.)?)?;
    let pts = [(-10., 0.), (10., 10.), (10., 20.), (-10., 10.), (-10., 0.)];
    let mut edges = Vec::new();
    for pair in pts.windows(2) {
        let at = |(x, y)| PlanarPoint::new(x, y);
        edges.push(ProfileSegment::new(
            StableEntityId::new(),
            SegmentGeometry::line(at(pair[0])?, at(pair[1])?)?,
        ));
    }
    let slab = Profile::new(xz, ProfileLoop::new(edges)?, vec![])?;
    let clip = k
        .extrude(
            &ExtrudeRequest::new(slab, ExtrudeExtent::blind(20.)?, false),
            &ctx,
        )?
        .shape;
    let shape = k
        .boolean(
            &BooleanRequest::new(BooleanKind::Common, stock, clip)?,
            &ctx,
        )?
        .shape;
    let section = SketchPlane::new(Point3::new(0., 0., 5.)?, Vec3::Y, Vec3::new(-0.5, 0., 1.)?)?;
    let mut found = 0;
    for edge in k.shape_topology(shape)?.entities(SubShapeKind::Edge) {
        if let Some(span) = k.analytic_edge(edge)?.ellipse {
            let el = span.project(section, PlanarPoint::ORIGIN, true, false)?;
            assert!((el.a - 20f64.sqrt()).abs() < 1e-8 && (el.b - 4.).abs() < 1e-8);
            assert!(el.angle.cos().abs() < 1e-8);
            found += 1;
        }
    }
    assert_eq!(found, 2);
    Ok(())
}

#[test]
fn ellipse_half_arcs_keep_trim_and_direction_in_a_profile() -> ferritecad_types::Result<()> {
    use ferritecad_kernel::{
        Ellipse, ExtrudeExtent, ExtrudeRequest, PlanarPoint, Profile, ProfileLoop, ProfileSegment,
        SegmentGeometry, SketchPlane,
    };
    use std::f64::consts::PI;
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    for end in [PI, -PI] {
        let arc = Ellipse {
            center: PlanarPoint::ORIGIN,
            a: 3.,
            b: 8.,
            angle: 0.31,
            trim: Some([0., end]),
        };
        let profile = Profile::new(
            SketchPlane::world_xy(),
            ProfileLoop::new(vec![
                ProfileSegment::new(StableEntityId::new(), SegmentGeometry::Ellipse(arc)),
                ProfileSegment::new(
                    StableEntityId::new(),
                    SegmentGeometry::line(arc.point(end), arc.point(0.))?,
                ),
            ])?,
            vec![],
        )?;
        let shape = k
            .extrude(
                &ExtrudeRequest::new(profile, ExtrudeExtent::blind(2.)?, false),
                &OperationContext::default(),
            )?
            .shape;
        assert!((k.shape_stats(shape)?.1 - 24. * PI).abs() < 1e-7);
        let mut spans = 0;
        for edge in k.shape_topology(shape)?.entities(SubShapeKind::Edge) {
            let data = k.analytic_edge(edge)?;
            if let Some(span) = data.ellipse {
                let [a, b] = data.ends;
                let start = k.vertex_point(a)?;
                let el = span.project(
                    SketchPlane::world_xy(),
                    PlanarPoint::new(start.x, start.y)?,
                    a == b,
                    false,
                )?;
                let [u, v] = el.trim.expect("trim survives a solid round trip");
                let mid = el.point(u.midpoint(v));
                let expected = arc.point(end / 2.);
                assert!(
                    (mid.x - expected.x).hypot(mid.y - expected.y) < 1e-7,
                    "{el:?}"
                );
                spans += 1;
            }
        }
        assert_eq!(spans, 2);
    }
    Ok(())
}
