// SPDX-License-Identifier: MIT
#[allow(dead_code)]
#[path = "../../ferritecad-fixtures/tests/support/pattern_model.rs"]
mod model;
use ferritecad_document::*;
use ferritecad_eval::rebuild_cold;
use ferritecad_kernel::OperationContext;
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Point3, Result, StableEntityId, Vec3};
use model::*;
use std::f64::consts::{PI, TAU};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn n(v: f64) -> Expression {
    Expression::constant(v).expect("finite")
}
fn guide() -> StableEntityId {
    StableEntityId::from_bytes(id(700).to_bytes()).expect("guide")
}
fn path(geometry: SketchGeometry) -> Result<EditChange> {
    sketch(
        7,
        Sketch {
            plane: id(1),
            constraints: vec![],
            curves: vec![SketchCurve {
                id: guide(),
                geometry,
                projection: None,
                construction: true,
            }],
        },
    )
}
fn curve() -> CurvePattern {
    CurvePattern {
        path: DatumReference::Curve {
            sketch: id(7),
            curve: guide(),
        },
        count: Some(n(5.)),
        spacing_mm: None,
        reversed: false,
        offset_mm: n(0.),
        tangent: true,
        skipped: vec![],
    }
}
fn repeat(c: CurvePattern) -> EditChange {
    pattern(
        PatternTransform::AlongCurve(Box::new(c)),
        PatternSource::Features {
            features: vec![id(6)],
        },
    )
}
fn random(seed: &mut u64) -> f64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
    (*seed >> 11) as f64 / (1u64 << 53) as f64
}

#[test]
fn two_hundred_ellipses_match_independent_quadrature_and_removed_volume() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = plate(&dir.path().join("plate.fcad"), 90.)?;
    let mut seed = 7812;
    let mut k = OcctKernel::new()?;
    for case in 0..200 {
        let a = 14. + random(&mut seed) * 18.;
        let b = 10. + random(&mut seed) * 6.;
        let shape = SketchGeometry::Ellipse {
            center: Point2::new(10. + a, 20.)?,
            semi_a: a,
            semi_b: b,
            angle: PI,
            trim: None,
        };
        if case == 0 {
            doc.write_changes(&[path(shape)?, repeat(curve())])?;
        } else {
            doc.write_changes(&[EditChange::SetCurveGeometry {
                sketch: id(7),
                curve: guide(),
                geometry: shape,
            }])?;
        }
        let built = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        assert!(built.all_built(), "{case} {:?}", built.report());
        let stations = built.curve_stations(id(8)).expect("curve stations");
        assert_eq!(stations.len(), 5);
        // Composite Simpson in the original ellipse parameter, independent
        // of the inverse length solver and its integration rule.
        let length = |angle: f64| {
            let h = angle / 2048.;
            (0..=2048)
                .map(|i| {
                    let t = h * i as f64;
                    let w = if i == 0 || i == 2048 {
                        1.
                    } else if i % 2 == 0 {
                        2.
                    } else {
                        4.
                    };
                    w * (a * t.sin()).hypot(b * t.cos())
                })
                .sum::<f64>()
                * h
                / 3.
        };
        let total = length(TAU);
        for s in stations.iter().skip(1) {
            let theta = (-(s.point.y - 20.) / b)
                .atan2((10. + a - s.point.x) / a)
                .rem_euclid(TAU);
            let expected = total * f64::from(s.index) / 5.;
            assert!((length(theta) - expected).abs() < 1e-6);
            let tangent = Vec3::new(a * theta.sin(), -b * theta.cos(), 0.)?.normalized()?;
            assert!(
                s.placement
                    .apply_to_vector(stations[0].tangent)?
                    .dot(tangent)
                    > 1. - 1e-12
            );
        }
        let volume = k.shape_stats(built.shape(id(8)).expect("plate"))?.1;
        assert!(
            (volume - (36000. - 450. * PI)).abs() < 1e-6,
            "{case} {volume}"
        );
        built.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn closed_pitch_omits_the_seam_and_skips_keep_names() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = plate(&dir.path().join("closed.fcad"), 60.)?;
    let mut c = curve();
    c.count = Some(n(7.));
    c.spacing_mm = Some(n(15. * TAU / 6.));
    doc.write_changes(&[
        path(SketchGeometry::Circle {
            center: Point2::new(25., 20.)?,
            radius: 15.,
        })?,
        repeat(c.clone()),
    ])?;
    let mut k = OcctKernel::new()?;
    let first = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(first.all_built(), "{:?}", first.report());
    assert_eq!(first.curve_stations(id(8)).expect("stations").len(), 6);
    let names = first.topology().features[&id(8)].bindings.clone();
    first.release_all(&mut k);
    c.count = None;
    c.skipped = vec![2];
    doc.write_changes(&[EditChange::SetPatternGeometry {
        object: id(8),
        geometry: PatternGeometry::AlongCurve(Box::new(c)),
    }])?;
    let second = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(second.all_built(), "{:?}", second.report());
    let after = &second.topology().features[&id(8)].bindings;
    assert!(after.len() < names.len());
    assert!(after.keys().all(|name| names.contains_key(name)));
    second.release_all(&mut k);
    Ok(())
}

fn point(i: usize) -> DatumReference {
    DatumReference::DatumPoint { object: id(i) }
}
fn coordinates(x: f64, y: f64, z: f64) -> DatumPoint {
    DatumPoint::Coordinates {
        xyz: [x, y, z].map(n),
    }
}
#[test]
fn point_order_preserves_the_axis_and_support_edit_moves_the_rotation() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = plate(&dir.path().join("axis.fcad"), 60.)?;
    let axis = DatumReference::Axis { object: id(12) };
    doc.write_changes(&[
        EditChange::AddDatumPoint {
            object: id(10),
            name: Some("Post".into()),
            point: coordinates(10., 0., 0.),
        },
        EditChange::AddDatumPoint {
            object: id(11),
            name: None,
            point: coordinates(10., 0., 10.),
        },
        EditChange::AddDatumAxis {
            object: id(12),
            name: Some("Hinge".into()),
            axis: DatumAxis::Points {
                first: point(10),
                second: point(11),
            },
        },
        EditChange::AddDatumPoint {
            object: id(13),
            name: None,
            point: DatumPoint::Intersection {
                axis,
                plane: DatumReference::Plane { object: id(1) },
            },
        },
        add(
            14,
            FeatureAddition::MoveBody {
                motion: Motion::Rotate {
                    axis,
                    angle: n(PI / 2.),
                },
            },
        ),
    ])?;
    let mut k = OcctKernel::new()?;
    let message = doc
        .write_changes(&[EditChange::RemoveObject { object: id(10) }])
        .expect_err("live support")
        .to_string();
    assert!(
        message.contains("Post") && message.contains("Hinge"),
        "{message}"
    );
    for (i, x) in [10., 10., 20.].into_iter().enumerate() {
        if i == 1 {
            doc.write_changes(&[EditChange::SetDatumAxis {
                object: id(12),
                axis: DatumAxis::Points {
                    first: point(11),
                    second: point(10),
                },
            }])?;
        }
        if i == 2 {
            doc.write_changes(&[
                EditChange::constant(id(10), ExpressionSlot::DatumX, x)?,
                EditChange::constant(id(11), ExpressionSlot::DatumX, x)?,
            ])?;
        }
        let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        assert!(b.all_built(), "{:?}", b.report());
        assert_eq!(b.datum_axis(id(12)).expect("axis").1, Vec3::Z);
        assert_eq!(b.datum_point(id(13)), Some(Point3::new(x, 0., 0.)?));
        let moved = b
            .motion(id(14))
            .expect("turn")
            .apply_to_point(Point3::ORIGIN)?;
        assert!((moved.x - x).abs() < 1e-8 && (moved.y + x).abs() < 1e-8);
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn open_guides_include_the_end_and_support_an_offset_and_reverse() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut doc = plate(&root.path().join("open.fcad"), 90.)?;
    let mut k = OcctKernel::new()?;
    let p = |x, y| Point2::new(x, y).expect("fixture");
    let mut c = curve();
    c.reversed = true;
    c.tangent = false;
    c.offset_mm = n(2.);
    doc.write_changes(&[
        path(SketchGeometry::Line {
            start: p(50., 20.),
            end: p(10., 20.),
        })?,
        repeat(c.clone()),
    ])?;
    let model = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(model.all_built(), "{:?}", model.report());
    let stations = model.curve_stations(id(8)).expect("line");
    assert_eq!(stations.len(), 5);
    assert!((stations[1].distance - 11.5).abs() < 1e-8);
    assert!((stations[4].point.x - 50.).abs() < 1e-8);
    assert_eq!(stations[1].placement.apply_to_vector(Vec3::X)?, Vec3::X);
    model.release_all(&mut k);
    Ok(())
}

#[test]
fn spline_arc_and_bezier_can_repeat_a_body() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let p = |x, y| Point2::new(x, y).expect("fixture");
    let poles = [p(0., 0.), p(80., 45.), p(160., 50.), p(260., 40.)];
    let points = poles
        .iter()
        .enumerate()
        .map(|(i, &at)| SplinePoint {
            id: StableEntityId::from_bytes(id(801 + i).to_bytes()).expect("point"),
            at,
        })
        .collect();
    for (i, guide) in [
        SketchGeometry::Spline {
            points,
            closed: false,
        },
        SketchGeometry::Bezier { poles },
        SketchGeometry::Arc {
            center: p(0., 0.),
            radius: 180.,
            start_angle: 0.,
            end_angle: PI / 2.,
        },
    ]
    .into_iter()
    .enumerate()
    {
        let mut doc = plate(&root.path().join(format!("body-{i}.fcad")), 20.)?;
        let mut c = curve();
        c.tangent = false;
        c.count = Some(n(3.));
        doc.write_changes(&[
            path(guide)?,
            pattern(
                PatternTransform::AlongCurve(Box::new(c)),
                PatternSource::Body,
            ),
        ])?;
        let model = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        assert!(model.all_built(), "{:?}", model.report());
        let (_, volume) = k.shape_stats(model.shape(id(8)).expect("copies"))?;
        assert!((volume - 3. * (8000. - 90. * PI)).abs() < 1e-6);
        model.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn percentages_and_compensated_loss_have_distinct_meanings() -> Result<()> {
    assert_eq!(scale_factor("125 %", false)?.value(), 1.25);
    assert!((scale_factor("1.5 %", true)?.value() * 0.985 - 1.).abs() < 1e-14);
    for bad in ["100 %", "-8 %", "NaN", "inf"] {
        assert!(scale_factor(bad, true).is_err());
    }
    Ok(())
}

#[allow(dead_code)]
#[path = "../../ferritecad-fixtures/tests/support/hole_model.rs"]
mod holes;

#[test]
fn drilled_holes_follow_the_guide_after_an_omission() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut doc = holes::plate(
        &root.path().join("drill.fcad"),
        ferritecad_types::Unit::Millimeter,
        10.,
        vec![holes::centre(1, 10., 20.)?],
    )?;
    let guide = sketch(
        9,
        ferritecad_fixtures::datum_planes::circle(id(5), [25., 20.], 15.)?,
    )?;
    let mut c = curve();
    c.path = DatumReference::Curve {
        sketch: id(9),
        curve: StableEntityId::from_bytes(id(900).to_bytes())?,
    };
    c.skipped = vec![2];
    doc.write_changes(&[
        holes::add(holes::hole("through")),
        guide,
        pattern(
            PatternTransform::AlongCurve(Box::new(c)),
            PatternSource::Features {
                features: vec![id(7)],
            },
        ),
    ])?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    let (_, volume) = k.shape_stats(b.shape(id(8)).expect("drilled"))?;
    assert!((volume - (24000. - 360. * PI)).abs() < 1e-6);
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn scale_about_material_centre_keeps_it_fixed() -> Result<()> {
    use ferritecad_kernel::{GeometryKernel, Measurement};
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let doc = plate(&dir.path().join("scale.fcad"), 60.)?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let Measurement::Body {
        centre: [x, y, z], ..
    } = k.measure(b.shape(id(6)).expect("part"), None)?
    else {
        unreachable!()
    };
    let center = Point3::new(x, y, z)?;
    assert!((x - 30.).abs() > 0.1);
    let mut seed = 105;
    for i in 0..200 {
        let a = 0.2 + random(&mut seed) * 3.;
        let kx = if i % 2 == 0 {
            [a; 3]
        } else {
            [a, 0.2 + random(&mut seed), 1. + random(&mut seed)]
        };
        let motion = |k: [f64; 3]| Motion::Scale {
            center: ScaleCenter::Body,
            factors: k.map(n),
        };
        let t = b.evaluate_motion(id(12), id(6), &motion(kx), &mut k, &ctx)?;
        let inverse =
            b.evaluate_motion(id(13), id(6), &motion(kx.map(f64::recip)), &mut k, &ctx)?;
        let fixed = t.apply_to_point(center)?;
        let back = inverse.apply_to_point(t.apply_to_point(Point3::ORIGIN)?)?;
        assert!((fixed.x - x).abs() + (fixed.y - y).abs() + (fixed.z - z).abs() < 1e-9);
        assert!(back.x.abs() + back.y.abs() + back.z.abs() < 1e-9);
    }
    b.release_all(&mut k);
    Ok(())
}

#[allow(dead_code)]
#[path = "../../ferritecad-fixtures/tests/support/path_model.rs"]
mod paths;

#[test]
fn model_arc_expands_into_the_same_tangent_chain_in_both_directions() -> Result<()> {
    use ferritecad_kernel::{GeometryKernel, SubShapeKind};
    use ferritecad_types::Transform;
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut doc = paths::base(
        &dir.path().join("path.fcad"),
        paths::square(0.)?,
        paths::bend(10.),
        Transform::IDENTITY,
    )?;
    doc.write_changes(&[paths::sweep(SolidOperation::NewBody, false)])?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let producer = paths::id(7);
    let names = &b.topology().features[&producer];
    let arc = names
        .topology
        .entities(SubShapeKind::Edge)
        .find(|h| k.analytic_edge(*h).is_ok_and(|a| a.circle.is_some()))
        .expect("arc");
    let mut c = curve();
    c.path = DatumReference::Model {
        result: producer,
        entity: EntityReference::new(ReferenceMeaning {
            kind: EntityKind::Edge,
            selection: Selection::One,
            producer,
            digest: names.entities[&arc].digest,
        }),
    };
    let forward = b.preview_curve(paths::id(43), &c, &mut k, &ctx)?;
    c.reversed = true;
    let back = b.preview_curve(paths::id(43), &c, &mut k, &ctx)?;
    assert!(forward[4].distance > 30.);
    for (a, z) in forward.iter().zip(back.iter().rev()) {
        let (p, q) = (a.point, z.point);
        assert!((p.x - q.x).hypot(p.y - q.y).hypot(p.z - q.z) < 1e-7);
        assert!(a.tangent.dot(z.tangent) < -0.9999999);
    }
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn hole_face_and_rim_resolve_to_concentric_references() -> Result<()> {
    use ferritecad_kernel::{GeometryKernel, Measurement, SubShapeKind};
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut doc = plate(&root.path().join("round.fcad"), 60.)?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let model = rebuild_cold(&doc, &mut k, &ctx)?;
    let names = &model.topology().features[&id(6)];
    let face = names
        .topology
        .entities(SubShapeKind::Face)
        .find(|h| {
            matches!(
                k.measure(h.shape(), Some(*h)),
                Ok(Measurement::Face {
                    radius: Some(_),
                    ..
                })
            )
        })
        .expect("bore");
    let edge = names
        .topology
        .entities(SubShapeKind::Edge)
        .find(|h| k.analytic_edge(*h).is_ok_and(|a| a.circle.is_some()))
        .expect("rim");
    let reference = |h, kind| DatumReference::Model {
        result: id(6),
        entity: EntityReference::new(ReferenceMeaning {
            producer: id(6),
            kind,
            selection: Selection::One,
            digest: names.entities[&h].digest,
        }),
    };
    doc.write_changes(&[
        EditChange::AddDatumAxis {
            object: id(11),
            name: None,
            axis: DatumAxis::Cylinder {
                face: reference(face, EntityKind::Face),
            },
        },
        EditChange::AddDatumPoint {
            object: id(12),
            name: None,
            point: DatumPoint::Center {
                circle: reference(edge, EntityKind::Edge),
            },
        },
    ])?;
    model.release_all(&mut k);
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    let (p, d) = b.datum_axis(id(11)).expect("shaft");
    let q = b.datum_point(id(12)).expect("center");
    assert!((p.x - 10.).hypot(p.y - 20.) < 1e-7 && d.z.abs() > 0.9999999);
    assert!((p.x - q.x).hypot(p.y - q.y) < 1e-7);
    b.release_all(&mut k);
    Ok(())
}
