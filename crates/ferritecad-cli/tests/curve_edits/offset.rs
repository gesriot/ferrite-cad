// SPDX-License-Identifier: MIT
use super::*;
use OffsetSide::*;

pub(super) fn rectangle40() -> Vec<SketchCurve> {
    vec![
        line([0., 0.], [40., 0.]),
        line([40., 0.], [40., 30.]),
        line([40., 30.], [0., 30.]),
        line([0., 30.], [0., 0.]),
    ]
}

pub(super) fn offset(f: &Drawing, n: usize, distance: f64, side: OffsetSide) -> EditChange {
    EditChange::OffsetCurves {
        sketch: f.sketch,
        curves: (0..n).map(id).collect(),
        distance,
        side,
    }
}

#[test]
fn native_walls_and_slot_use_the_original_and_new_boundaries() -> TestResult {
    if !native() {
        return Ok(());
    }
    let slot = vec![
        line([0., -10.], [40., -10.]),
        arc(40., 0., 10., FRAC_PI_2, -FRAC_PI_2),
        line([40., 10.], [0., 10.]),
        arc(0., 0., 10., FRAC_PI_2, 3. * FRAC_PI_2),
    ];
    let inner = 40. * 14. + 49. * PI;
    for (curves, side, d, volume) in [
        (rectangle40(), Inward, 5., 3000.),
        (rectangle40(), Outward, 5., 4000.),
        (slot, Inward, 3., 5. * (40. * 20. + 100. * PI - inner)),
    ] {
        let f = drawing(curves, vec![], false);
        let solid = f.root.path().join("wall.fcad");
        let edits = [
            offset(&f, 4, d, side),
            EditChange::AddBody {
                object: f.body,
                name: None,
                feature_object: f.feature,
                feature_name: None,
                feature: FeatureAddition::Extrude {
                    profile: f.sketch,
                    regions: vec![],
                    reversed: false,
                    operation: SolidOperation::NewBody,
                    end_condition: EndCondition::Blind { distance: mm(5.) },
                },
            },
        ];
        let reply = response(
            edit(
                &f.path,
                &solid,
                &ferritecad_fixtures::edit_request_json(&edits),
            ),
            0,
        );
        let report = &reply["result"]["curve_edits"][0];
        assert_eq!(report["curve_label"], "Line 1");
        assert_eq!(report["removed_constraints"], serde_json::json!([]));
        let doc = Document::open_read_only(&solid)?;
        let ObjectPayload::Sketch(saved) = doc.object(f.sketch)?.expect("drawing").payload else {
            panic!("sketch")
        };
        assert_eq!(&saved.curves[..4], &f.saved().curves);
        assert_eq!(saved.constraints.len(), 8);
        let labels = SketchLabels::new(&saved, SketchUnits::default());
        let written = report["written_curves"].as_array().expect("copy");
        assert_eq!(written.len(), 4);
        for (c, row) in saved.curves[4..].iter().zip(written) {
            assert_eq!(row["curve_id"], c.id.to_string());
            assert_eq!(row["label"], labels.curve(c.id));
        }
        let mut kernel = OcctKernel::new()?;
        let b = rebuild_cold(&doc, &mut kernel, &OperationContext::default())?;
        assert!(b.all_built(), "{:?}", b.report());
        let (_, actual) = kernel.shape_stats(b.shape(f.feature).expect("wall"))?;
        assert!((actual / volume - 1.).abs() < 1e-7, "{actual} vs {volume}");
        b.release_all(&mut kernel);
    }
    Ok(())
}

#[test]
fn native_solved_open_chain_keeps_original_seeds_and_rules() -> TestResult {
    if !native() {
        return Ok(());
    }
    let f = drawing(
        vec![line([0., 1.], [10., 1.]), line([10., 0.], [10., 8.])],
        vec![
            fixed(at(0, Start), 0., 0.),
            fixed(at(0, End), 10., 0.),
            fixed(at(1, Start), 10., 0.),
            fixed(at(1, End), 10., 8.),
        ],
        false,
    );
    let out = f.root.path().join("open.fcad");
    let mut request = ferritecad_fixtures::edit_request_json(&[offset(&f, 2, 2., Left)]);
    request["changes"][0]["distance"] = serde_json::json!({"value":0.2,"unit":"cm"});
    response(edit(&f.path, &out, &request), 0);
    let doc = Document::open_read_only(&out)?;
    let ObjectPayload::Sketch(s) = doc.object(f.sketch)?.expect("drawing").payload else {
        panic!("sketch")
    };
    let original = f.saved();
    assert_eq!(&s.curves[..2], &original.curves);
    assert_eq!(&s.constraints[..4], &original.constraints);
    assert_eq!(s.constraints.len(), 7);
    assert!(matches!(s.constraints[4].rule, Rule::Parallel { .. }));
    assert!(matches!(s.constraints[5].rule, Rule::Parallel { .. }));
    assert!(matches!(s.constraints[6].rule, Rule::Coincident { .. }));
    let (solved, _) = solve_sketch(&s, f.sketch)?.expect("solved");
    let SketchGeometry::Line { start, end } = solved.curves[2].geometry else {
        panic!("line")
    };
    assert!(start.x.hypot(start.y - 2.) < 1e-7 && (end.x - 8.).hypot(end.y - 2.) < 1e-7);
    Ok(())
}

#[test]
fn native_circles_share_a_center_and_never_publish_a_partial_change() -> TestResult {
    if !super::super::native() {
        return Ok(());
    }
    let center = point(1., 2.);
    let f = drawing(
        vec![curve(SketchGeometry::Circle {
            center,
            radius: 10.,
        })],
        vec![],
        false,
    );
    if solver_available() {
        for (side, radius) in [(Inward, 6.), (Outward, 14.)] {
            let out = f.root.path().join(format!("ring-{radius}.fcad"));
            accepted(&f.path, &out, &[offset(&f, 1, 4., side)]);
            let doc = Document::open_read_only(&out)?;
            let ObjectPayload::Sketch(s) = doc.object(f.sketch)?.expect("drawing").payload else {
                panic!("sketch")
            };
            assert_eq!(
                s.curves[1].geometry,
                SketchGeometry::Circle { center, radius }
            );
            assert_eq!(
                s.constraints[0].rule,
                Rule::Coincident {
                    a: at(0, Center),
                    b: SketchPointRef::new(s.curves[1].id, Center)
                }
            );
        }
    }
    for (f, n, d) in [(f, 1, 10.), (drawing(rectangle40(), vec![], false), 4, 15.)] {
        let out = f.root.path().join("invalid.fcad");
        let changes = [
            EditChange::SetConstruction {
                sketch: f.sketch,
                curve: id(0),
                construction: true,
            },
            offset(&f, n, d, Inward),
        ];
        let failed = edit(
            &f.path,
            &out,
            &ferritecad_fixtures::edit_request_json(&changes),
        );
        assert!(!failed.status.success());
        assert!(
            String::from_utf8_lossy(&failed.stdout).contains("collapse"),
            "{failed:?}"
        );
    }
    Ok(())
}
