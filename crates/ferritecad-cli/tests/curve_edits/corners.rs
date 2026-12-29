// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_kernel::{GeometryKernel, SubShapeKind as Kind};
use ferritecad_types::ObjectId;

fn fillets(sketch: ObjectId, r: f64) -> Vec<EditChange> {
    (0..4)
        .map(|i| EditChange::FilletCorner {
            sketch,
            a: at(i, End),
            b: at((i + 1) % 4, Start),
            radius: r,
            parameter: Some("Fillet1".into()),
        })
        .collect()
}

#[test]
fn native_plate_dimensions_and_side_names_survive_four_fillets_and_large_edits() -> TestResult {
    if !native() {
        return Ok(());
    }
    let mut rules = vec![fixed(at(0, Start), 0., 0.)];
    for i in 0..4 {
        let a = at(i, Start);
        let b = at(i, End);
        rules.push(join(i, End, (i + 1) % 4, Start));
        rules.push(if i % 2 == 0 {
            Rule::Horizontal { a, b }
        } else {
            Rule::Vertical { a, b }
        });
    }
    for (i, n) in [60., 40.].into_iter().enumerate() {
        rules.push(Rule::Distance {
            a: at(i, Start),
            b: at(i, End),
            distance: mm(n),
        });
    }
    let mut f = drawing(
        vec![
            line([0., 0.], [60., 0.]),
            line([60., 0.], [60., 40.]),
            line([60., 40.], [0., 40.]),
            line([0., 40.], [0., 0.]),
        ],
        rules,
        true,
    );
    put(
        &mut f.doc,
        f.plane,
        "Inclined",
        ObjectPayload::DatumPlane(DatumPlane::Fixed {
            placement: ferritecad_types::Transform::from_rotation(ferritecad_types::Vec3::X, 0.37)?,
        }),
    );
    let rounded = f.root.path().join("rounded.fcad");
    let mut req = ferritecad_fixtures::edit_request_json(&fillets(f.sketch, 5.));
    req["changes"][0]["radius"] = serde_json::json!({"value":5./25.4,"unit":"in"});
    let response = response(edit(&f.path, &rounded, &req), 0);
    for row in response["result"]["curve_edits"]
        .as_array()
        .expect("reports")
    {
        assert_eq!(
            row["removed_constraints"]
                .as_array()
                .expect("removed joint")
                .len(),
            1
        );
    }
    let obj = Document::open_read_only(&rounded)?
        .objects()?
        .into_iter()
        .find(|o| matches!(&o.payload,ObjectPayload::Parameter(p) if p.name=="Fillet1"))
        .expect("shared parameter");
    let wider = f.root.path().join("wider.fcad");
    accepted(
        &rounded,
        &wider,
        &[set(
            &f,
            ExpressionSlot::Distance { constraint: id(19) },
            72.5,
        )],
    );
    let larger = f.root.path().join("larger.fcad");
    accepted(
        &wider,
        &larger,
        &[EditChange::SetParameter {
            object: obj.id,
            expression: "7.25 mm".into(),
        }],
    );
    let mut k = OcctKernel::new()?;
    let mut original = Vec::new();
    let mut cases = vec![
        (f.path.clone(), 60., 40., 0.),
        (rounded.clone(), 60., 40., 5.),
        (wider, 72.5, 40., 5.),
        (larger, 72.5, 40., 7.25),
    ];
    for (width, height, radius) in [
        (600., 40., 5.),
        (387.55, 234.7, 54.229),
        (0.6, 0.4, 0.05),
        (6000., 4000., 500.),
    ] {
        // Each jump starts from the saved 60 by 40 plate, independently.
        let path = f.root.path().join(format!("jump-{}.fcad", cases.len()));
        accepted(
            &rounded,
            &path,
            &[
                set(&f, ExpressionSlot::Distance { constraint: id(19) }, width),
                set(&f, ExpressionSlot::Distance { constraint: id(20) }, height),
                EditChange::SetParameter {
                    object: obj.id,
                    expression: format!("{radius} mm"),
                },
            ],
        );
        cases.push((path, width, height, radius));
    }
    for (path, width, height, r) in cases {
        let doc = Document::open_read_only(&path)?;
        let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        assert!(b.all_built(), "{:?}", b.report());
        let report = b.solve_report(f.sketch).expect("solved");
        assert!(report.redundant().is_empty(), "{report:?}");
        assert_eq!(report.degrees_of_freedom(), 0);
        let topo = &b.topology().features[&f.feature];
        let faces: Vec<_> = topo
            .topology
            .entities(Kind::Face)
            .map(|h| topo.entities[&h].digest)
            .collect();
        if r == 0. {
            original = faces.clone();
            assert_eq!(faces.len(), 6);
        } else {
            assert_eq!(faces.len(), 10);
        }
        assert!(
            original.iter().all(|n| faces.contains(n)),
            "{faces:?} vs {original:?}"
        );
        let volume = k.shape_stats(b.shape(f.feature).expect("plate"))?.1;
        let expected = 3. * (width * height - (4. - PI) * r * r);
        assert!(
            (volume / expected - 1.).abs() < 1e-7,
            "{volume} vs {expected}"
        );
        b.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn native_chamfer_distances_accept_inches_with_or_without_a_solver() -> TestResult {
    if !super::super::native() {
        return Ok(());
    }
    let f = drawing(rectangle(), vec![], true);
    for second in [None, Some(1.25)] {
        let out = f.root.path().join(format!("chamfer-{second:?}.fcad"));
        let mut req = ferritecad_fixtures::edit_request_json(&[EditChange::ChamferCorner {
            sketch: f.sketch,
            a: at(0, End),
            b: at(1, Start),
            distance: 2.54,
            second,
        }]);
        req["changes"][0]["distance"] = serde_json::json!({"value":0.1,"unit":"in"});
        response(edit(&f.path, &out, &req), 0);
        let s = trimming::saved(&f, &out);
        assert_eq!(s.constraints.is_empty(), !solver_available());
        let SketchGeometry::Line { start, end } = s.curves[4].geometry else {
            panic!()
        };
        assert!((start.x - 7.46).abs() < 1e-7 && end.x == 10.);
        assert!((end.y - second.unwrap_or(2.54)).abs() < 1e-7);
    }
    Ok(())
}

#[test]
fn native_floor_fillet_stays_on_the_shortened_pocket_edge() -> TestResult {
    if !super::super::native() {
        return Ok(());
    }
    let mut f = drawing(rectangle(), vec![], true);
    let profile = ObjectId::new();
    let pocket = ObjectId::new();
    let fillet = ObjectId::new();
    let mut curves = vec![
        line([2., 2.], [8., 2.]),
        line([8., 2.], [8., 6.]),
        line([8., 6.], [2., 6.]),
        line([2., 6.], [2., 2.]),
    ];
    for (i, c) in curves.iter_mut().enumerate() {
        c.id = id(40 + i);
    }
    f.doc.write_changes(&[
        EditChange::AddSketch {
            object: profile,
            name: Some("Recess".into()),
            sketch: Sketch {
                plane: f.plane,
                curves,
                constraints: vec![],
            },
        },
        EditChange::AddFeature {
            object: pocket,
            body: f.body,
            name: Some("Pocket".into()),
            feature: FeatureAddition::Extrude {
                profile,
                regions: vec![],
                reversed: false,
                operation: SolidOperation::Cut,
                end_condition: EndCondition::Blind { distance: mm(1.5) },
            },
        },
    ])?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let b = rebuild_cold(&f.doc, &mut k, &ctx)?;
    let topo = &b.topology().features[&pocket];
    let mut selected = None;
    for edge in topo.topology.entities(Kind::Edge) {
        let [a, b] = k.analytic_edge(edge)?.ends;
        let p = k.vertex_point(a)?;
        let q = k.vertex_point(b)?;
        if [p, q]
            .iter()
            .all(|v| (v.z - 1.5).abs() < 1e-7 && (v.y - 2.).abs() < 1e-7)
        {
            selected = Some(topo.entities[&edge].digest);
        }
    }
    let digest = selected.expect("front edge on pocket floor");
    let edge = EntityReference::new(ReferenceMeaning {
        producer: b.topology().producer(&digest).expect("named edge"),
        kind: EntityKind::Edge,
        digest,
        selection: Selection::One,
    });
    b.release_all(&mut k);
    f.doc.write_changes(&[EditChange::AddFeature {
        object: fillet,
        body: f.body,
        name: Some("Round floor".into()),
        feature: FeatureAddition::Fillet {
            edges: vec![edge],
            radius_mm: mm(0.2),
            variable: None,
        },
    }])?;
    let out = f.root.path().join("dressed.fcad");
    let edits: Vec<_> = (0..4)
        .map(|i| EditChange::FilletCorner {
            sketch: profile,
            a: at(40 + i, End),
            b: at(40 + (i + 1) % 4, Start),
            radius: 0.75,
            parameter: None,
        })
        .collect();
    accepted(&f.path, &out, &edits);
    for path in [&f.path, &out] {
        let doc = Document::open_read_only(path)?;
        let b = rebuild_cold(&doc, &mut k, &ctx)?;
        assert!(b.all_built(), "{:?}", b.report());
        let before = k.shape_stats(b.shape(pocket).expect("pocket"))?.1;
        let after = k.shape_stats(b.shape(fillet).expect("fillet"))?.1;
        assert!(after > before);
        b.release_all(&mut k);
    }
    Ok(())
}
