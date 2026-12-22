// SPDX-License-Identifier: MIT
use super::*;
use LineSide::{Left, Right};
use relations::{check, distance, dot};
use serde_json::json;
use trimming::{extend, saved, trim};

fn gap(point: SketchPointRef, side: LineSide, value: f64) -> Rule {
    Rule::PointLineDistance {
        point,
        line: id(0),
        side,
        distance: mm(value),
    }
}

fn add(f: &Drawing, i: usize, rule: Rule) -> EditChange {
    EditChange::AddConstraint {
        sketch: f.sketch,
        constraint: SketchConstraint { id: id(i), rule },
    }
}

#[test]
fn signed_normal_beyond_the_segment_survives_reversal_and_a_cold_edit() -> TestResult {
    if !native() {
        return Ok(());
    }
    let (sin, cos) = (PI / 6.).sin_cos();
    let end = [10. * cos, 10. * sin];
    for reversed in [false, true] {
        for sign in [-1., 1.] {
            let (a, b) = if reversed {
                (end, [0., 0.])
            } else {
                ([0., 0.], end)
            };
            let side = if (sign > 0.) != reversed { Left } else { Right };
            let f = drawing(
                vec![
                    line(a, b),
                    dot(20. * cos - sign * sin, 20. * sin + sign * cos),
                ],
                vec![
                    fixed(at(0, Start), a[0], a[1]),
                    fixed(at(0, End), b[0], b[1]),
                ],
                false,
            );
            let first = f.root.path().join("inch.fcad");
            let mut request =
                ferritecad_fixtures::edit_request_json(&[add(&f, 40, gap(at(1, At), side, 6.35))]);
            request["changes"][0]["constraint"]["rule"]["distance"] =
                json!({"value":0.25,"unit":"in"});
            response(edit(&f.path, &first, &request), 0);
            let info = response(
                crate::cli()
                    .arg("inspect")
                    .arg(&first)
                    .arg("--json")
                    .output()?,
                0,
            );
            let row = &info["result"]["sketches"][0]["constraints"][2];
            assert_eq!(row["rule"]["kind"], "point_line_distance");
            assert_eq!(row["rule"]["line_id"], json!(id(0)));
            assert_eq!(row["rule"]["side"], json!(side));
            assert_eq!(row["label"], "Distance 6.35 mm from Point 1 to Line 1");
            let changed = f.root.path().join("changed.fcad");
            let slot = ExpressionSlot::Distance { constraint: id(40) };
            accepted(&first, &changed, &[set(&f, slot, 2.)]);
            for (path, d) in [(&first, 6.35), (&changed, 2.)] {
                let (s, report) = solve_sketch(&saved(&f, path), f.sketch)?.expect("solution");
                assert_eq!(report.degrees_of_freedom(), 1);
                assert!(report.redundant().is_empty());
                let SketchGeometry::Point { at: p } = s.curves[1].geometry else {
                    panic!("point")
                };
                assert!((cos * p.y - sin * p.x - sign * d).abs() < 1e-7, "{p:?}");
                // Motion along the line is free. The foot is beyond both ends.
                assert!(cos * p.x + sin * p.y > 10., "{p:?}");
            }
        }
    }
    Ok(())
}

#[test]
fn one_equation_for_parallel_lines_and_both_names_in_a_conflict() {
    if !native() {
        return;
    }
    let segment = |i| SketchSegmentRef::new(at(i, Start), at(i, End));
    let f = drawing(
        vec![line([0., 0.], [10., 0.]), line([0., 4.], [10., 4.])],
        vec![
            fixed(at(0, Start), 0., 0.),
            fixed(at(0, End), 10., 0.),
            Rule::Parallel {
                a: segment(0),
                b: segment(1),
            },
            Rule::Vertical {
                a: at(0, Start),
                b: at(1, Start),
            },
        ],
        false,
    );
    let s = check(
        &f,
        gap(at(1, Start), Left, 5.),
        [2, 1],
        distance(at(0, Start), at(1, Start), 3.),
    );
    let SketchGeometry::Line { start, end } = s.curves[1].geometry else {
        panic!("line")
    };
    assert!((start.y - 5.).abs() < 1e-7 && (end.y - 5.).abs() < 1e-7);
}

#[test]
fn refuse_zero_and_a_collapsed_support_without_publishing_a_file() {
    if !super::super::native() {
        return;
    }
    for (end, d, why) in [
        (10., 0., "Point on curve or Collinear"),
        (10., -2., "positive"),
        (0., 3., "nonzero length"),
    ] {
        let f = drawing(vec![line([0., 0.], [end, 0.]), dot(2., 3.)], vec![], false);
        let request =
            ferritecad_fixtures::edit_request_json(&[add(&f, 40, gap(at(1, At), Left, d))]);
        let out = edit(&f.path, &f.root.path().join("invalid.fcad"), &request);
        assert!(!out.status.success());
        let message = String::from_utf8_lossy(&out.stdout);
        assert!(message.contains(why), "{message}");
    }
}

#[test]
fn support_follows_the_foot_and_a_removed_endpoint_loses_the_dimension() {
    if !native() {
        return;
    }
    let f = drawing(
        vec![
            line([0., 0.], [12., 0.]),
            line([10., 3.], [10., 9.]),
            line([4., -1.], [4., 1.]),
            line([6., -1.], [6., 1.]),
            line([10., 5.], [11., 5.]),
        ],
        vec![gap(at(1, Start), Left, 3.)],
        false,
    );
    let split = f.root.path().join("split.fcad");
    accepted(&f.path, &split, &[trim(&f, 0, 5., 0.)]);
    let s = saved(&f, &split);
    let Rule::PointLineDistance {
        line: support,
        side: Left,
        ..
    } = s.constraints[0].rule
    else {
        panic!("dimension")
    };
    let target = s.curves.iter().find(|c| c.id == support).expect("support");
    assert!(matches!(target.geometry,SketchGeometry::Line{start,end} if start.x==6. && end.x==12.));
    let cut = f.root.path().join("cut.fcad");
    accepted(&split, &cut, &[trim(&f, 1, 10., 4.)]);
    assert!(saved(&f, &cut).constraints.iter().all(|c| c.id != id(10)));
    let f = drawing(
        vec![
            line([0., 0.], [12., 0.]),
            dot(10., 3.),
            line([15., -1.], [15., 1.]),
        ],
        vec![gap(at(1, At), Left, 3.)],
        false,
    );
    let longer = f.root.path().join("longer.fcad");
    accepted(&f.path, &longer, &[extend(&f, 0, End)]);
    assert_eq!(saved(&f, &longer).constraints[0], f.saved().constraints[0]);
}

#[test]
fn four_explicit_dimensions_share_a_parameter_and_keep_the_outer_wall_fixed() -> TestResult {
    if !native() {
        return Ok(());
    }
    let rect = offset::rectangle40();
    let mut pins = vec![];
    for (i, c) in rect.iter().enumerate() {
        let SketchGeometry::Line { start, end } = c.geometry else {
            panic!("line")
        };
        pins.extend([
            fixed(at(i, Start), start.x, start.y),
            fixed(at(i, End), end.x, end.y),
        ]);
    }
    let f = drawing(rect.clone(), pins, false);
    let copy = f.root.path().join("copy.fcad");
    accepted(
        &f.path,
        &copy,
        &[offset::offset(&f, 4, 5., OffsetSide::Inward)],
    );
    let s = saved(&f, &copy);
    let parameter = uuid(110).parse()?;
    let mut changes = vec![EditChange::AddParameter {
        object: parameter,
        name: "wall".into(),
        dimension: ferritecad_types::Dimension::Length,
        expression: "5 mm".into(),
    }];
    for (i, c) in s.curves[4..].iter().enumerate() {
        changes.push(add(
            &f,
            40 + i,
            Rule::PointLineDistance {
                point: SketchPointRef::new(c.id, Start),
                line: id(i),
                side: Left,
                distance: mm(5.),
            },
        ));
        changes.push(EditChange::SetExpressionText {
            object: f.sketch,
            slot: ExpressionSlot::Distance {
                constraint: id(40 + i),
            },
            source: "wall".into(),
        });
    }
    changes.push(EditChange::AddBody {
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
    });
    let thick = f.root.path().join("thick.fcad");
    let thin = f.root.path().join("thin.fcad");
    accepted(&copy, &thick, &changes);
    accepted(
        &thick,
        &thin,
        &[EditChange::SetParameter {
            object: parameter,
            expression: "3 mm".into(),
        }],
    );
    for (path, volume) in [(&thick, 3000.), (&thin, 1920.)] {
        measure(&f, path, "fixed-wall", volume, |curves| {
            for (actual, expected) in curves.iter().zip(&rect) {
                assert_eq!(actual.geometry(), &expected.geometry);
            }
        })?;
    }
    Ok(())
}
