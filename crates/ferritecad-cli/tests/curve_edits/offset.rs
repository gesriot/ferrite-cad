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
        keep_distance: None,
    }
}

fn slot40() -> Vec<SketchCurve> {
    vec![
        line([0., -10.], [40., -10.]),
        arc(40., 0., 10., FRAC_PI_2, -FRAC_PI_2),
        line([40., 10.], [0., 10.]),
        arc(0., 0., 10., FRAC_PI_2, 3. * FRAC_PI_2),
    ]
}

#[test]
fn native_one_parameter_resizes_free_and_mixed_walls() -> TestResult {
    if !native() {
        return Ok(());
    }
    let slot_volume = |r: f64| 5. * (800. + 100. * PI - 80. * r - r * r * PI);
    let mut reversed = slot40();
    reversed[2] = line([0., 10.], [40., 10.]);
    use sources::tangent;
    let joints = vec![
        tangent(at(0, End), at(1, End)),
        tangent(at(1, Start), at(2, End)),
        tangent(at(2, Start), at(3, Start)),
        tangent(at(3, End), at(0, Start)),
    ];
    for (curves, rules, count, thick, thin) in [
        (rectangle40(), vec![], 4, 3000., 1920.),
        (reversed, joints, 2, slot_volume(5.), slot_volume(7.)),
    ] {
        let f = drawing(curves, rules, false);
        let source = solve_sketch(&f.saved(), f.sketch)?
            .map(|(s, _)| s)
            .unwrap_or_else(|| f.saved());
        let wall = f.root.path().join("wall.fcad");
        let copy = EditChange::OffsetCurves {
            sketch: f.sketch,
            curves: (0..4).map(id).collect(),
            distance: 5.,
            side: Inward,
            keep_distance: Some("Thickness".into()),
        };
        accepted(
            &f.path,
            &wall,
            &[
                copy,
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
            ],
        );
        let changed = f.root.path().join("thin.fcad");
        let parameter = Document::open_read_only(&wall)?
            .objects()?
            .into_iter()
            .find(|o| matches!(&o.payload, ObjectPayload::Parameter(p) if p.name == "Thickness"))
            .expect("shared length");
        accepted(
            &wall,
            &changed,
            &[
                EditChange::RenameParameter {
                    object: parameter.id,
                    name: "Gauge".into(),
                },
                EditChange::SetParameter {
                    object: parameter.id,
                    expression: "0.3 cm".into(),
                },
            ],
        );
        // The same target on each copied member must give the same seed,
        // even when the distance no longer refers to the parameter by name.
        let equivalent = f.root.path().join("equivalent.fcad");
        let edits: Vec<_> = trimming::saved(&f, &wall)
            .constraints
            .iter()
            .filter_map(|c| match &c.rule {
                Rule::PointLineDistance { distance, .. }
                | Rule::RadiusDifference { distance, .. } => {
                    assert_eq!(distance.source, "Thickness");
                    Some(EditChange::SetExpressionText {
                        object: f.sketch,
                        slot: ExpressionSlot::Distance { constraint: c.id },
                        source: "Thickness - 2 mm".into(),
                    })
                }
                _ => None,
            })
            .collect();
        assert_eq!(edits.len(), count);
        accepted(&wall, &equivalent, &edits);
        assert_eq!(
            trimming::saved(&f, &equivalent).curves,
            trimming::saved(&f, &changed).curves
        );
        for (path, expected, gap) in [(&wall, thick, 5.), (&changed, thin, 3.)] {
            let doc = Document::open_read_only(path)?;
            let ObjectPayload::Sketch(s) = doc.object(f.sketch)?.expect("drawing").payload else {
                panic!("sketch")
            };
            let (solved, _) = solve_sketch(&s, f.sketch)?.expect("solved");
            assert_eq!(&s.curves[..4], &f.saved().curves);
            assert_eq!(&solved.curves[..4], &source.curves);
            for c in &solved.curves[4..] {
                if let SketchGeometry::Arc { radius, .. } = c.geometry {
                    assert!((radius - (10. - gap)).abs() < 1e-7);
                }
            }
            let mut kernel = OcctKernel::new()?;
            let b = rebuild_cold(&doc, &mut kernel, &OperationContext::default())?;
            assert!(b.all_built(), "{:?}", b.report());
            let (_, actual) = kernel.shape_stats(b.shape(f.feature).expect("wall"))?;
            b.release_all(&mut kernel);
            assert!(
                (actual / expected - 1.).abs() < 1e-7,
                "{actual} vs {expected}"
            );
        }
    }
    Ok(())
}

#[test]
fn native_round_offset_keeps_one_positive_thickness_on_either_side() -> TestResult {
    if !native() {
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
    for (side, radius) in [(Inward, 7.), (Outward, 13.)] {
        let wall = f.root.path().join(format!("ring-{radius}.fcad"));
        accepted(
            &f.path,
            &wall,
            &[EditChange::OffsetCurves {
                sketch: f.sketch,
                curves: vec![id(0)],
                distance: 5.,
                side,
                keep_distance: Some("Wall".into()),
            }],
        );
        let parameter = Document::open_read_only(&wall)?
            .objects()?
            .into_iter()
            .find(|o| matches!(o.payload, ObjectPayload::Parameter(_)))
            .expect("thickness");
        let resize = |expression: &str| EditChange::SetParameter {
            object: parameter.id,
            expression: expression.into(),
        };
        for value in ["0 mm", "-1 mm"] {
            let out = f.root.path().join("invalid.fcad");
            let failure = edit(
                &wall,
                &out,
                &ferritecad_fixtures::edit_request_json(&[resize(value)]),
            );
            assert!(!failure.status.success() && !out.exists());
            let message = String::from_utf8_lossy(&failure.stdout);
            assert!(message.contains("positive"), "{message}");
        }
        let changed = f.root.path().join(format!("resized-{radius}.fcad"));
        accepted(&wall, &changed, &[resize("0.1 in + 0.46 mm")]);
        let ObjectPayload::Sketch(s) = Document::open_read_only(&changed)?
            .object(f.sketch)?
            .expect("drawing")
            .payload
        else {
            panic!("sketch")
        };
        assert_eq!(s.constraints.len(), 2);
        let (solved, _) = solve_sketch(&s, f.sketch)?.expect("solved");
        assert_eq!(solved.curves[0], f.saved().curves[0]);
        let SketchGeometry::Circle {
            center: actual,
            radius: r,
        } = solved.curves[1].geometry
        else {
            panic!("circle")
        };
        assert_eq!(actual, center);
        assert!((r - radius).abs() < 1e-7);
    }
    Ok(())
}

#[path = "offset_sources.rs"]
mod sources;

#[test]
fn native_walls_and_slot_use_the_original_and_new_boundaries() -> TestResult {
    if !native() {
        return Ok(());
    }
    let slot = slot40();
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
