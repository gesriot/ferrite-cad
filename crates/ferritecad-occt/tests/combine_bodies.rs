// SPDX-License-Identifier: MIT
#[path = "../../ferritecad-fixtures/tests/support/combine_model.rs"]
mod combine_model;
#[path = "support/measurement.rs"]
mod measurement;
use SolidOperation::*;
use combine_model::*;
use ferritecad_document::*;
use ferritecad_eval::{RebuildResult, rebuild_cold};
use ferritecad_kernel::{
    GeometryKernel, Measurement, OperationContext, ShapeHandle, SubShapeKind as Kind,
};
use ferritecad_occt::OcctKernel;
use ferritecad_types::Result;
fn available() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn total_area(k: &mut OcctKernel, shape: ShapeHandle) -> Result<f64> {
    let Measurement::Body { area, .. } = k.measure(shape, None)? else {
        unreachable!()
    };
    Ok(area)
}

fn verify(k: &mut OcctKernel, b: &RebuildResult, v: f64, area: f64, solids: usize) -> Result<()> {
    assert!(b.all_built(), "{:?}", b.report());
    let h = b.shape(id(10)).expect("target");
    assert!(k.is_valid(h)?);
    assert_eq!(k.solid_count(h)?, solids);
    let actual = k.shape_stats(h)?.1;
    assert!((actual - v).abs() < 1e-7 * v, "volume {actual} vs {v}");
    let a = total_area(k, h)?;
    assert!((a - area).abs() < 1e-7 * area, "area {a} vs {area}");
    Ok(())
}

fn row(k: &mut OcctKernel, b: &RebuildResult, case: &str) -> Result<String> {
    let mut line = measurement::row(case, b, k, id(13))?;
    let a = total_area(k, b.shape(id(13)).expect("combine"))?;
    let index = line.match_indices('\t').nth(1).expect("volume").0;
    line.insert_str(index, &format!("\t{a:.12}"));
    Ok(line)
}

#[test]
fn block_booleans() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let mut table = measurement::header().replace("volume", "volume\tarea");
    let mut ends = std::collections::BTreeSet::new();
    let mut original = String::new();
    for (case, op, tools, starts, w) in [
        ("add", Add, vec![20], vec![5.], 15.),
        ("flush", Add, vec![20], vec![10.], 20.),
        ("cut", Cut, vec![20], vec![5.], 5.),
        ("common", Intersect, vec![20], vec![5.], 5.),
        ("two", Add, vec![20, 30], vec![5., 12.], 22.),
        ("three", Add, vec![20, 30, 40], vec![5., 12., 20.], 30.),
        ("reordered", Add, vec![40, 20, 30], vec![5., 12., 20.], 30.),
    ] {
        let mut doc = base(&tmp.path().join(format!("{case}.fcad")))?;
        doc.write_changes(&block(10, 0., 10., 10.)?)?;
        for (i, x) in starts.into_iter().enumerate() {
            doc.write_changes(&block(20 + 10 * i, x, 10., 10.)?)?;
        }
        doc.write_changes(&[combine(10, &tools, op)])?;
        let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        verify(&mut k, &b, 100. * w, 2. * 100. + 40. * w, 1)?;
        assert!(tools.iter().all(|&n| b.shape(id(n)).is_none()));
        let names = &b.topology().features[&id(13)];
        assert_eq!(names.topology.entities(Kind::Face).count(), 6);
        assert!(
            names
                .bindings
                .keys()
                .any(|n| n.kind == Kind::Face && b.topology().producer(&n.digest) == Some(id(12)))
        );
        assert!(names.bindings.keys().any(|n| n.kind == Kind::Face
            && b.topology().producer(&n.digest) == Some(id(10 * tools.len() + 12))));
        if case == "flush" {
            // The four merged planes each descend from faces of both blocks.
            for producer in [12, 22] {
                let old = &b.topology().features[&id(producer)];
                let merged = old
                    .bindings
                    .keys()
                    .filter(|n| n.kind == Kind::Face)
                    .filter(|n| {
                        names.ancestry.get(n).is_some_and(|set| {
                            set.iter().any(|f| {
                                b.topology().producer(&names.entities[f].digest) == Some(id(13))
                            })
                        })
                    })
                    .count();
                assert_eq!(merged, 4);
            }
        }
        if case == "three" {
            ends.extend(
                names
                    .bindings
                    .keys()
                    .filter(|n| n.kind == Kind::Face)
                    .copied(),
            );
            original = row(&mut k, &b, "same")?;
        }
        if case == "reordered" {
            assert_eq!(row(&mut k, &b, "same")?, original);
        }
        table.push_str(&row(&mut k, &b, case)?);
        table.push('\n');
        b.release_all(&mut k);
    }
    let mut chain = base(&tmp.path().join("chain.fcad"))?;
    chain.write_changes(&block(10, 0., 10., 10.)?)?;
    for (i, x) in [5., 12., 20.].into_iter().enumerate() {
        let tool = 20 + 10 * i;
        chain.write_changes(&block(tool, x, 10., 10.)?)?;
        let mut change = combine(10, &[tool], Add);
        if let EditChange::AddFeature { object, .. } = &mut change {
            *object = id(13 + i);
        }
        chain.write_changes(&[change])?;
    }
    let b = rebuild_cold(&chain, &mut k, &OperationContext::default())?;
    verify(&mut k, &b, 30. * 100., 2. * 100. + 40. * 30., 1)?;
    // Both end faces survive. The four merged sides have different producers.
    assert_eq!(
        b.topology().features[&id(15)]
            .bindings
            .keys()
            .filter(|&n| ends.contains(n))
            .count(),
        2
    );
    b.release_all(&mut k);

    for (case, op, count) in [("two_cuts", Cut, 3), ("two_common", Intersect, 2)] {
        let mut doc = base(&tmp.path().join(format!("{case}.fcad")))?;
        doc.write_changes(&block(10, 0., 10., 10.)?)?;
        doc.write_changes(&block(20, 1., 2., 10.)?)?;
        doc.write_changes(&block(30, 6., 2., 10.)?)?;
        doc.write_changes(&[combine(10, &[20, 30], op)])?;
        let width = if op == Cut { 10. - 2. * 2. } else { 2. * 2. };
        let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        verify(
            &mut k,
            &b,
            width * 100.,
            2. * 100. * count as f64 + 40. * width,
            count,
        )?;
        table.push_str(&row(&mut k, &b, case)?);
        table.push('\n');
        b.release_all(&mut k);
    }
    curved_cases(&mut k, tmp.path(), &mut table)?;
    if let Some(root) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write;
        std::fs::File::create_new(std::path::Path::new(&root).join("combine.tsv"))?
            .write_all(table.as_bytes())?;
    }
    Ok(())
}

use ferritecad_fixtures::{
    datum_planes::circle,
    result_sets::{extrusion, rectangle},
};
use ferritecad_types::{Transform, Vec3};
use std::f64::consts::{FRAC_PI_2 as Q, PI};

fn curved_cases(k: &mut OcctKernel, root: &std::path::Path, table: &mut String) -> Result<()> {
    let r: f64 = 2.;
    for case in ["bore", "cross", "sphere"] {
        let mut doc = base(&root.join(format!("{case}.fcad")))?;
        let origin = |z| Transform::from_translation(Vec3::new(0., 0., z)?);
        let plane = |n, placement| EditChange::AddDatumPlane {
            object: id(n),
            name: None,
            plane: DatumPlane::Fixed { placement },
        };
        doc.write_changes(&[plane(2, origin(-5.)?)])?;
        let stock = if case == "cross" {
            circle(id(2), [0., 0.], r)?
        } else {
            rectangle(id(2), [-5., -5.], [5., 5.])?
        };
        doc.write_changes(&body(10, stock, extrusion(id(11), NewBody, 10.)?))?;
        let (op, v, a) = match case {
            "bore" => {
                doc.write_changes(&body(
                    20,
                    circle(id(2), [0., 0.], r)?,
                    extrusion(id(21), NewBody, 10.)?,
                ))?;
                (
                    Cut,
                    1000. - 10. * PI * r * r,
                    600. - 2. * PI * r * r + 20. * PI * r,
                )
            }
            "cross" => {
                doc.write_changes(&[plane(
                    3,
                    Transform::from_rows([[1., 0., 0., 0.], [0., 0., -1., 5.], [0., 1., 0., 0.]])?,
                )])?;
                doc.write_changes(&body(
                    20,
                    circle(id(3), [0., 0.], r)?,
                    extrusion(id(21), NewBody, 10.)?,
                ))?;
                (Intersect, 16. * r.powi(3) / 3., 16. * r * r)
            }
            _ => {
                let mut s = circle(id(1), [0., 0.], r)?;
                s.curves[0].geometry = SketchGeometry::Arc {
                    center: Point2::new(0., 0.)?,
                    radius: r,
                    start_angle: -Q,
                    end_angle: Q,
                };
                let mut line = s.curves[0].clone();
                line.geometry = SketchGeometry::Line {
                    start: Point2::new(0., r)?,
                    end: Point2::new(0., -r)?,
                };
                s.curves.push(line);
                doc.write_changes(&body(
                    20,
                    s,
                    FeatureAddition::Revolve {
                        profile: id(21),
                        regions: vec![],
                        axis: RevolveAxis::SketchY,
                        extent: RevolveExtent::FullTurn,
                        operation: NewBody,
                    },
                ))?;
                (
                    Cut,
                    1000. - 4. * PI * r.powi(3) / 3.,
                    600. + 4. * PI * r * r,
                )
            }
        };
        doc.write_changes(&[combine(10, &[20], op)])?;
        let b = rebuild_cold(&doc, k, &OperationContext::default())?;
        verify(k, &b, v, a, 1)?;
        table.push_str(&row(k, &b, case)?);
        table.push('\n');
        b.release_all(k);
    }
    Ok(())
}

#[test]
fn multiple_pieces_and_keep_solids() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let mut d = base(&tmp.path().join("split.fcad"))?;
    d.write_changes(&block(10, 0., 10., 10.)?)?;
    d.write_changes(&block(20, 3., 2., 10.)?)?;
    d.write_changes(&[combine(10, &[20], Cut)])?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    verify(&mut k, &b, 8. * 100., 4. * 100. + 40. * 8., 2)?;
    let n = &b.topology().features[&id(13)];
    let face = n
        .topology
        .entities(Kind::Face)
        .find(|&f| {
            k.face_plane(f)
                .is_ok_and(|(point, normal, _)| normal[0] < -0.99 && point[0].abs() < 1e-7)
        })
        .expect("left");
    let name = n.entities[&face];
    let witness = EntityReference::new(ReferenceMeaning {
        producer: b.topology().producer(&name.digest).expect("owner"),
        kind: EntityKind::Face,
        digest: name.digest,
        selection: Selection::One,
    });
    b.release_all(&mut k);
    d.write_changes(&[EditChange::AddFeature {
        object: id(14),
        body: id(10),
        name: None,
        feature: FeatureAddition::KeepSolids {
            selection: KeepSelection::ContainingFaces(vec![witness]),
        },
    }])?;
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    verify(&mut k, &b, 3. * 100., 2. * 100. + 40. * 3., 1)?;
    b.release_all(&mut k);
    let mut d = base(&tmp.path().join("tools.fcad"))?;
    d.write_changes(&block(10, 0., 10., 10.)?)?;
    let mut s = rectangle(id(1), [1., 0.], [3., 10.])?;
    s.curves
        .extend(rectangle(id(1), [6., 0.], [9., 10.])?.curves);
    d.write_changes(&body(20, s, extrusion(id(21), NewBody, 10.)?))?;
    d.write_changes(&[combine(10, &[20], Cut)])?;
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    verify(&mut k, &b, 5. * 100., 6. * 100. + 40. * 5., 3)?;
    b.release_all(&mut k);
    Ok(())
}

fn depth(feature: usize, h: usize) -> EditChange {
    EditChange::SetExpressionText {
        object: id(feature),
        slot: ExpressionSlot::ExtrudeDistance,
        source: format!("{h} mm"),
    }
}

#[test]
fn edge_from_both_bodies_survives_edits_and_archive_restore() -> Result<()> {
    use ferritecad_eval::{CacheOutcome, rebuild_cached};
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("fillet.fcad");
    let mut d = base(&path)?;
    d.write_changes(&block(10, 0., 10., 10.)?)?;
    // Start below the plate so the rim is born in Combine.
    d.write_changes(&[EditChange::AddDatumPlane {
        object: id(2),
        name: None,
        plane: DatumPlane::Fixed {
            placement: Transform::from_translation(Vec3::new(0., 0., -1.)?)?,
        },
    }])?;
    d.write_changes(&body(
        20,
        circle(id(2), [5., 5.], 2.)?,
        extrusion(id(21), NewBody, 4.)?,
    ))?;
    d.write_changes(&[combine(10, &[20], Cut)])?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    let names = &b.topology().features[&id(13)];
    let edge = names
        .topology
        .entities(Kind::Edge)
        .find(|edge| {
            let faces = &names.topology.adjacent_faces[edge];
            [12, 22].into_iter().all(|owner| {
                faces.iter().any(|face| {
                    b.topology().producer(&names.entities[face].digest) == Some(id(owner))
                })
            })
        })
        .expect("entry rim");
    let name = names.entities[&edge];
    assert_eq!(b.topology().producer(&name.digest), Some(id(13)));
    let rim = EntityReference::new(ReferenceMeaning {
        kind: EntityKind::Edge,
        producer: id(13),
        selection: Selection::One,
        digest: name.digest,
    });
    let before = names.bindings.keys().copied().collect::<Vec<_>>();
    b.release_all(&mut k);
    d.write_changes(&[EditChange::AddFeature {
        body: id(10),
        object: id(14),
        name: None,
        feature: FeatureAddition::Fillet {
            edges: vec![rim],
            radius_mm: Expression::constant(0.5)?,
            variable: None,
        },
    }])?;
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    let start = k.shape_stats(b.shape(id(14)).expect("fillet"))?.1;
    b.release_all(&mut k);
    d.write_changes(&[depth(12, 11), depth(22, 6)])?;
    d.close()?;
    let d = Document::open(&path)?;
    let mut cache = CacheStore::open(
        tmp.path().join("cache.sqlite"),
        d.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    for outcome in [CacheOutcome::Miss, CacheOutcome::Hit] {
        let (b, events) = rebuild_cached(&d, &mut k, &mut cache, &ctx)?;
        assert!(b.all_built(), "{:?}", b.report());
        for n in [13, 14] {
            assert!(
                events
                    .iter()
                    .any(|e| e.feature == id(n) && e.outcome == outcome),
                "{events:?}"
            );
        }
        assert_eq!(
            b.topology().features[&id(13)]
                .bindings
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            before
        );
        let v = k.shape_stats(b.shape(id(14)).expect("fillet"))?.1;
        // The round on the entrance is unchanged. The stock gains one
        // millimetre of height and the cylindrical pocket gains two.
        assert!((v - (start + 100. - 2. * PI * 2_f64.powi(2))).abs() < 1e-7 * v);
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn nested_and_shared_tools_follow_the_shown_feature() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut d = base(&tmp.path().join("nested.fcad"))?;
    for (n, x) in [(10, 0.), (20, 5.), (30, 12.), (40, 3.)] {
        d.write_changes(&block(n, x, 10., 10.)?)?;
    }
    d.write_changes(&[combine(10, &[20], Add), combine(40, &[20], Add)])?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let keep = |feature| EditChange::SetKeepTools {
        object: id(feature),
        keep_tools: true,
    };
    d.write_changes(&[keep(13)])?;
    for (changes, right) in [
        (vec![], 15.),
        (vec![combine(20, &[30], Add)], 22.),
        (
            vec![EditChange::SetRollback {
                object: id(20),
                feature: Some(id(22)),
            }],
            15.,
        ),
        (
            vec![EditChange::SetRollback {
                object: id(20),
                feature: None,
            }],
            22.,
        ),
    ] {
        if !changes.is_empty() {
            d.write_changes(&changes)?;
        }
        let b = rebuild_cold(&d, &mut k, &ctx)?;
        verify(&mut k, &b, 100. * right, 200. + 40. * right, 1)?;
        assert!(
            (k.shape_stats(b.shape(id(40)).expect("other target"))?.1 - 100. * (right - 3.)).abs()
                < 1e-7
        );
        assert!(
            b.shape(id(20)).is_none(),
            "another use still consumes Part 20"
        );
        assert_eq!(b.shape(id(30)).is_none(), right > 15.);
        b.release_all(&mut k);
    }
    d.write_changes(&[keep(43)])?;
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    assert!(b.shape(id(20)).is_some());
    assert!(b.shape(id(30)).is_none());
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn support_cycle_and_failed_tool() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let tmp = tempfile::tempdir()?;
    let mut d = base(&tmp.path().join("support.fcad"))?;
    d.write_changes(&block(10, 0., 10., 10.)?)?;
    d.write_changes(&block(20, 5., 10., 10.)?)?;
    d.write_changes(&[combine(10, &[20], Add)])?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    let cap = ferritecad_fixtures::datum_planes::sweep_face(
        &b,
        &mut k,
        id(12),
        ferritecad_kernel::NamingInput::Cap { end: true },
    )?;
    b.release_all(&mut k);
    let support = EditChange::AddDatumPlane {
        object: id(24),
        name: None,
        plane: DatumPlane::Face {
            result: id(13),
            face: cap,
            offset_mm: Expression::constant(0.)?,
        },
    };
    let sketch = EditChange::AddSketch {
        object: id(25),
        name: None,
        sketch: rectangle(id(24), [1., 1.], [2., 2.])?,
    };
    let boss = EditChange::AddFeature {
        body: id(20),
        object: id(26),
        name: None,
        feature: extrusion(id(25), Add, 1.)?,
    };
    let err = d
        .write_changes(&[support, sketch, boss])
        .expect_err("cycle")
        .to_string();
    assert!(
        err.contains("cycle") && err.contains("Part 10") && err.contains("Part 20"),
        "{err}"
    );
    d.write_changes(&block(30, 50., 10., 10.)?)?;
    d.write_changes(&[combine(20, &[30], Cut)])?;
    let b = rebuild_cold(&d, &mut k, &ctx)?;
    assert_eq!(b.shape(id(10)), b.shape(id(12)));
    assert!(
        b.report()
            .degraded_bodies
            .iter()
            .any(|x| x.id == id(10) && x.cause == id(23))
    );
    assert!(format!("{:?}", b.report()).contains("Part 30"));
    b.release_all(&mut k);
    Ok(())
}
