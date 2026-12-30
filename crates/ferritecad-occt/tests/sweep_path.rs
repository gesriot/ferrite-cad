// SPDX-License-Identifier: MIT
#[path = "sweep_path/corners.rs"]
mod corners;
#[path = "support/measurement.rs"]
mod measurement;
#[path = "../../ferritecad-fixtures/tests/support/path_model.rs"]
mod path_model;

use ferritecad_document::*;
use ferritecad_eval::{RebuildResult, rebuild_cold};
use ferritecad_kernel::{
    GeometryKernel, Measurement, OperationContext, ShapeHandle, SubShapeKind as Kind,
};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Result, Transform, Vec3};
use path_model::*;
use std::{
    f64::consts::{FRAC_PI_2 as Q, PI},
    path::Path,
};

fn available() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn total_area(k: &mut OcctKernel, shape: ShapeHandle) -> Result<f64> {
    let Measurement::Body { area, .. } = k.measure(shape, None)? else {
        unreachable!()
    };
    Ok(area)
}

fn verify(b: &RebuildResult, k: &mut OcctKernel, volume: f64, faces: usize) -> Result<()> {
    assert!(b.all_built(), "{:?}", b.report());
    let h = b.shape(id(7)).expect("Sweep");
    assert!(k.is_valid(h)?);
    assert_eq!(k.solid_count(h)?, 1);
    let actual = k.shape_stats(h)?.1;

    assert!(
        (actual - volume).abs() < volume * 1e-7,
        "{actual} vs {volume}"
    );
    let n = &b.topology().features[&id(7)];
    assert_eq!(n.topology.entities(Kind::Face).count(), faces);
    for face in n.topology.entities(Kind::Face) {
        assert_eq!(n.bindings[&n.entities[&face]].len(), 1)
    }
    Ok(())
}

fn append_row(
    table: &mut String,
    case: &str,
    b: &RebuildResult,
    k: &mut OcctKernel,
    area: f64,
) -> Result<()> {
    let row = measurement::row(case, b, k, id(7))?;
    let mut fields = row.split('\t').collect::<Vec<_>>();
    let value = format!("{area:.12}");
    fields.insert(2, &value);
    table.push_str(&fields.join("\t"));
    table.push('\n');
    Ok(())
}

#[test]
fn transport_without_twist() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let mut table = measurement::header().replace("volume", "volume\tarea");
    let mut k = OcctKernel::new()?;
    let mut shuffled = bend(10.);
    shuffled.curves.swap(0, 2);
    let SketchGeometry::Line { start, end } = &mut shuffled.curves[0].geometry else {
        unreachable!()
    };
    std::mem::swap(start, end);
    for (case, path, x, distance, faces) in [
        (
            "line",
            chain(vec![line(10, [0., 0.], [0., 10.])]),
            0.,
            10.,
            6,
        ),
        ("quarter", quarter(10.), 0., 10. * Q, 6),
        ("inside", quarter(10.), -2., 8. * Q, 6),
        ("outside", quarter(10.), 2., 12. * Q, 6),
        ("tight-outside", quarter(2.5), 2., 4.5 * Q, 6),
        ("bend", bend(10.), -2., 20. + 8. * Q, 14),
        ("shuffled", shuffled, -2., 20. + 8. * Q, 14),
        (
            "s",
            chain(vec![
                arc(10, -10., 0., 10., 0., Q),
                arc(11, -10., 20., 10., -Q, -PI),
            ]),
            -2.,
            10. * PI,
            10,
        ),
        ("ring", ring(), 0., 40. + 20. * PI, 32),
        ("reverse", ring(), 0., 40. + 20. * PI, 32),
        ("placed", bend(10.), 2., 20. + 12. * Q, 14),
    ] {
        let tmp = tempfile::tempdir()?;
        let transform = if case == "placed" {
            Transform::from_rotation(Vec3::X, 0.7)?
                .then(&Transform::from_translation(Vec3::new(10., 12., 14.)?)?)?
        } else {
            Transform::IDENTITY
        };
        let mut doc = base(&tmp.path().join("body.fcad"), square(x)?, path, transform)?;
        doc.write_changes(&[sweep(SolidOperation::NewBody, case == "reverse")])?;
        let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        verify(&b, &mut k, 4. * distance, faces)?;
        let area = total_area(&mut k, b.shape(id(7)).expect("body"))?;
        let expected = 8. * distance
            + if matches!(case, "ring" | "reverse") {
                0.
            } else {
                8.
            };
        assert!(
            (area - expected).abs() < 1e-7 * expected,
            "{area} vs {expected}"
        );
        append_row(&mut table, case, &b, &mut k, area)?;
        b.release_all(&mut k);
    }
    corners::append_measurements(&mut k, &mut table)?;
    if let Some(dir) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write;
        std::fs::File::create_new(Path::new(&dir).join("sweep-path.tsv"))?
            .write_all(table.as_bytes())?
    }
    Ok(())
}

#[test]
fn clamped_spline_path() -> Result<()> {
    if !available()
        || !ferritecad_fixtures::native_dependencies(&[(
            ferritecad_eval::solver_available(),
            "PlaneGCS",
        )])
    {
        return Ok(());
    }
    // Forty points need more segments along one face than four.
    let short = vec![(0., 10.), (-1., 17.), (-5., 25.), (-6., 32.)];
    let long = (0..40)
        .map(f64::from)
        .map(|i| (5. * (0.5 * i).sin(), 10. + 4. * i))
        .collect();
    for path in [short, long] {
        let mut rail = bend(10.);
        rail.curves.truncate(1);
        let points = path
            .into_iter()
            .enumerate()
            .map(|(i, (x, y))| SplinePoint {
                id: curve(200 + i),
                at: Point2 { x, y },
            })
            .collect();
        rail.curves.push(SketchCurve {
            projection: None,
            id: curve(11),
            construction: false,
            geometry: SketchGeometry::Spline {
                points,
                closed: false,
            },
        });
        rail.constraints.push(SketchConstraint {
            id: curve(50),
            rule: SketchConstraintRule::Tangent(SketchTangency::SplineEnd {
                spline: SketchPointRef::new(
                    curve(11),
                    SketchPointSelector::SplinePoint(curve(200)),
                ),
                neighbour: SketchPointRef::new(curve(10), SketchPointSelector::End),
            }),
        });
        let fit = rail.curves[1].fit_spline(&rail.curves, &rail.constraints, 1e-7)?;
        let ferritecad_kernel::SegmentGeometry::Spline(s) =
            ferritecad_eval::fitted_spline_geometry(&fit, false)?
        else {
            unreachable!()
        };
        // Integrate |C'| with a composite midpoint rule on each cubic.
        let mut distance = 10.;
        for [a, b, c, d] in s.spans {
            let n = 16384;
            for i in 0..n {
                let t = (i as f64 + 0.5) / n as f64;
                let speed = |a, b, c, d| {
                    3. * ((b - a) * (1. - t) * (1. - t)
                        + 2. * t * (1. - t) * (c - b)
                        + t * t * (d - c))
                };
                let dx: f64 = speed(a.x, b.x, c.x, d.x);
                distance += dx.hypot(speed(a.y, b.y, c.y, d.y)) / n as f64;
            }
        }
        let tmp = tempfile::tempdir()?;
        let mut doc = base(
            &tmp.path().join("spline.fcad"),
            square(0.)?,
            rail,
            Transform::IDENTITY,
        )?;
        doc.write_changes(&[sweep(SolidOperation::NewBody, false)])?;
        let mut k = OcctKernel::new()?;
        let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        verify(&b, &mut k, 4. * distance, 10)?;
        let area = total_area(&mut k, b.shape(id(7)).expect("body"))?;
        assert!((area - (8. * distance + 8.)).abs() < area * 1e-7);
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn paired_faces_survive_edits_reordering_insertion_and_cache() -> Result<()> {
    use ferritecad_eval::{CacheOutcome, rebuild_cached};
    use ferritecad_kernel::{FaceSurface, NamingInput};
    use std::collections::BTreeMap;
    if !available() {
        return Ok(());
    }
    let ctx = OperationContext::default();
    let tmp = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let mut original = BTreeMap::new();
    for (case, r, x) in [
        ("original", 10., 0.),
        ("profile", 10., 1.),
        ("path", 14., 0.),
        ("order", 10., 0.),
        ("insert", 10., 0.),
    ] {
        let path = tmp.path().join(format!("{case}.fcad"));
        let mut rail = bend(r);
        let mut profile = square(x)?;
        if case == "order" {
            rail.curves.rotate_left(1);
            profile.curves.reverse();
        }
        if case == "insert" {
            rail.curves.push(arc(13, -20., 10., 10., Q, PI));
        }
        let mut doc = base(&path, profile, rail, Transform::IDENTITY)?;
        doc.write_changes(&[sweep(SolidOperation::NewBody, false)])?;
        let b = rebuild_cold(&doc, &mut k, &ctx)?;
        let count = if case == "insert" { 4 } else { 3 };
        verify(
            &b,
            &mut k,
            4. * (20. + (r + x) * Q + if count == 4 { 10. * Q } else { 0. }),
            4 * count + 2,
        )?;
        let h = b.shape(id(7)).expect("Sweep");
        let n = &b.topology().features[&id(7)];
        let history = k.naming_history(h)?;
        let mut current = BTreeMap::new();
        for face in n.topology.entities(Kind::Face) {
            assert!(matches!(
                k.face_surface(face)?,
                FaceSurface::Plane | FaceSurface::Cylinder { .. }
            ));
            let roots: BTreeMap<_, _> = history
                .relations
                .iter()
                .filter_map(|(input, _, out)| {
                    if *out != Some(face) {
                        return None;
                    }
                    if let NamingInput::Section {
                        plane,
                        curve,
                        end: None,
                    } = input
                    {
                        Some((*plane, *curve))
                    } else {
                        None
                    }
                })
                .collect();
            if roots.is_empty() {
                continue;
            }
            let key = (roots[&id(11)], roots[&id(21)]);
            assert!(current.insert(key, n.entities[&face]).is_none());
        }
        assert_eq!(current.len(), 4 * count);
        if original.is_empty() {
            original = current.clone()
        }
        for (pair, name) in &original {
            assert_eq!(current.get(pair), Some(name), "{case}");
        }
        let row = measurement::row(case, &b, &mut k, id(7))?;
        b.release_all(&mut k);
        doc.close()?;
        let doc = Document::open(&path)?;
        let mut cache = CacheStore::open(
            tmp.path().join(format!("{case}.sqlite")),
            doc.meta().document_id,
            k.identity().id(),
            k.identity().version(),
        )?;
        for outcome in [CacheOutcome::Miss, CacheOutcome::Hit] {
            let (b, events) = rebuild_cached(&doc, &mut k, &mut cache, &ctx)?;
            assert!(
                events
                    .iter()
                    .any(|e| e.feature == id(7) && e.outcome == outcome),
                "{events:?}"
            );
            assert_eq!(measurement::row(case, &b, &mut k, id(7))?, row);
            b.release_all(&mut k);
        }
    }
    Ok(())
}

#[test]
fn straight_rail_on_a_named_face_matches_extrusion() -> Result<()> {
    use SolidOperation::NewBody;
    use ferritecad_fixtures::{
        datum_planes::sweep_face,
        result_sets::{extrusion, rectangle},
    };
    use ferritecad_kernel::NamingInput;
    if !available() {
        return Ok(());
    }
    let ctx = OperationContext::default();
    let tmp = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let mut doc = base(
        &tmp.path().join("support.fcad"),
        square(0.)?,
        rectangle(id(21), [-20., -5.], [5., 20.])?,
        Transform::IDENTITY,
    )?;
    doc.write_changes(&[EditChange::AddBody {
        object: id(4),
        name: None,
        feature_object: id(3),
        feature_name: None,
        feature: extrusion(id(20), NewBody, 5.)?,
    }])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    let face = sweep_face(&b, &mut k, id(3), NamingInput::Cap { end: false })?;
    b.release_all(&mut k);
    // The outward normal of the starting cap is +Y. Its local Y is -Z.
    let mut spine = chain(vec![line(12, [0., -10.], [0., 0.])]);
    spine.plane = id(31);
    let mut guide = line(13, [0., 0.], [3., 4.]);
    guide.construction = true;
    spine.curves.push(guide);
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(31),
            name: None,
            plane: DatumPlane::Face {
                result: id(3),
                face,
                offset_mm: Expression::constant(0.)?,
            },
        },
        sketch(30, spine),
        EditChange::AddBody {
            object: id(2),
            name: None,
            feature_object: id(7),
            feature_name: None,
            feature: FeatureAddition::Sweep {
                profile: id(10),
                path: id(30),
                reversed: false,
                operation: NewBody,
            },
        },
        EditChange::AddBody {
            object: id(5),
            name: None,
            feature_object: id(8),
            feature_name: None,
            feature: extrusion(id(10), NewBody, 10.)?,
        },
    ])?;
    let b = rebuild_cold(&doc, &mut k, &ctx)?;
    verify(&b, &mut k, 4. * 10., 6)?;
    let a = b.shape(id(7)).expect("Sweep");
    let e = b.shape(id(8)).expect("Extrude");
    let (nf, v) = k.shape_stats(e)?;
    assert_eq!(k.shape_stats(a)?.0, nf);
    assert!((k.shape_stats(a)?.1 - v).abs() <= 1e-7 * v);
    for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
        for (x, y) in k
            .projected_bounds(a, axis)?
            .into_iter()
            .zip(k.projected_bounds(e, axis)?)
        {
            assert!((x - y).abs() <= 1e-7)
        }
    }
    b.release_all(&mut k);
    Ok(())
}

#[path = "support/periodic.rs"]
mod periodic;
#[test]
fn periodic_path_and_round_rail() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let quarter_length = periodic::quarter_length();
    for reverse in [false, true] {
        let tmp = tempfile::tempdir()?;
        let mut doc = base(
            &tmp.path().join("seal.fcad"),
            square(0.)?,
            chain(vec![periodic::periodic()]),
            Transform::IDENTITY,
        )?;
        doc.write_changes(&[sweep(SolidOperation::NewBody, reverse)])?;
        let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        verify(&b, &mut k, 4. * 4. * quarter_length, 4)?;
        b.release_all(&mut k);
    }
    let tmp = tempfile::tempdir()?;
    let circle = ferritecad_fixtures::datum_planes::circle(id(11), [0., 0.], 1.)?;
    let mut doc = base(
        &tmp.path().join("rail.fcad"),
        circle,
        bend(10.),
        Transform::IDENTITY,
    )?;
    doc.write_changes(&[sweep(SolidOperation::NewBody, false)])?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    verify(&b, &mut k, PI * (20. + 10. * Q), 5)?;
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn ellipse_spine_and_section_on_a_rotated_datum() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    let mut section = square(0.)?;
    section.curves.truncate(1);
    section.curves[0].geometry = SketchGeometry::Ellipse {
        center: Point2::new(0., 0.)?,
        semi_a: 1.,
        semi_b: 0.6,
        angle: 0.3,
        trim: None,
    };
    for closed in [false, true] {
        let mut path = quarter(12.);
        path.curves[0].geometry = SketchGeometry::Ellipse {
            center: Point2::new(-12., 0.)?,
            semi_a: 12.,
            semi_b: 9.,
            angle: 0.,
            trim: (!closed).then_some([0., Q]),
        };
        let tmp = tempfile::tempdir()?;
        let mut doc = base_with_unit(
            &tmp.path().join("ellipse.fcad"),
            section.clone(),
            path,
            Transform::from_rotation(Vec3::X, 0.7)?,
            ferritecad_types::Unit::Inch,
        )?;
        doc.write_changes(&[sweep(SolidOperation::NewBody, false)])?;
        let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        let n = 4096;
        let dt = Q / f64::from(n);
        let length = (0..n)
            .map(|i| {
                let (s, c) = ((f64::from(i) + 0.5) * dt).sin_cos();
                (12. * s).hypot(9. * c) * dt
            })
            .sum::<f64>();
        verify(
            &b,
            &mut k,
            0.6 * PI * length * if closed { 4. } else { 1. },
            if closed { 1 } else { 3 },
        )?;
    }
    Ok(())
}
