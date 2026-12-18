// SPDX-License-Identifier: MIT
use super::*;
use serde_json::json;

fn circle(x: f64, y: f64, radius: f64) -> SketchCurve {
    curve(SketchGeometry::Circle {
        center: point(x, y),
        radius,
    })
}

fn dot(x: f64, y: f64) -> SketchCurve {
    curve(SketchGeometry::Point { at: point(x, y) })
}

fn size(i: usize, r: f64) -> Rule {
    Rule::Radius {
        curve: id(i),
        radius: mm(r),
    }
}

fn near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() <= 1e-9, "{actual} vs {expected}");
}

#[test]
fn point_on_curve_uses_the_infinite_construction_line() {
    if !ferritecad_fixtures::native_dependencies(&[(solver_available(), "PLANEGCS")]) {
        return;
    }
    let mut guide = line([1., 2.], [4., 6.]);
    guide.construction = true;
    let f = drawing(
        vec![guide, dot(7., 9.)],
        vec![fixed(at(0, Start), 1., 2.), fixed(at(0, End), 4., 6.)],
        false,
    );
    let point = at(1, At);
    let mut s = f.saved();
    let solve = |s: &Sketch| solve_sketch(s, f.sketch).expect("solve").expect("rules");
    assert_eq!(solve(&s).1.degrees_of_freedom(), 2);
    let rule = Rule::PointOnCurve {
        point,
        curve: id(0),
    };
    s.constraints.push(SketchConstraint {
        id: id(40),
        rule: rule.clone(),
    });
    let (solved, report) = solve(&s);
    assert_eq!(report.degrees_of_freedom(), 1);
    s.constraints.push(SketchConstraint { id: id(41), rule });
    assert_eq!(solve(&s).1.redundant(), &[id(41)]);
    s.constraints.pop();
    s.constraints.push(SketchConstraint {
        id: id(42),
        rule: fixed(point, 7., 9.),
    });
    let error = solve_sketch(&s, f.sketch).expect_err("off line");
    let conflict = ferritecad_eval::SketchConflict::of(&error).expect("typed conflict");
    assert!(conflict.constraints().iter().any(|c| c.id() == id(40)));
    let SketchGeometry::Point { at: p } = solved.curves[1].geometry else {
        panic!("point")
    };
    assert!(p.x > 4.);
    near((p.x - 1.) * 4., (p.y - 2.) * 3.);
}

#[test]
fn point_on_curve_follows_the_solved_radius_outside_either_arc_sweep() {
    if !ferritecad_fixtures::native_dependencies(&[(solver_available(), "PLANEGCS")]) {
        return;
    }
    for target in [
        circle(1., 2., 5.),
        arc(1., 2., 5., 0., FRAC_PI_2),
        arc(1., 2., 5., 0., -FRAC_PI_2),
    ] {
        // Circle zero also checks the offset of the arc in the native table.
        let f = drawing(
            vec![circle(10., 10., 3.), target, line([-10., 2.], [-3., 2.])],
            vec![
                fixed(at(1, Center), 1., 2.),
                size(1, 5.),
                Rule::Horizontal {
                    a: at(1, Center),
                    b: at(2, End),
                },
                Rule::PointOnCurve {
                    point: at(2, End),
                    curve: id(1),
                },
            ],
            false,
        );
        let mut s = f.saved();
        for radius in [5., 7.] {
            s.constraints[1].rule = size(1, radius);
            let (solved, report) = solve_sketch(&s, f.sketch)
                .expect("solve")
                .expect("constraints");
            assert!(report.redundant().is_empty());
            let SketchGeometry::Line { end, .. } = solved.curves[2].geometry else {
                panic!("line end")
            };
            near(end.x, 1. - radius);
            near(end.y, 2.);
            if let SketchGeometry::Arc {
                start_angle,
                end_angle,
                ..
            } = solved.curves[1].geometry
            {
                assert!(start_angle.abs() < FRAC_PI_2 && end_angle.abs() < PI);
            }
        }
    }
}

#[test]
fn point_on_curve_rejects_a_standalone_target_and_dangling_references() {
    let mut f = drawing(vec![line([0., 0.], [1., 1.]), dot(1., 1.)], vec![], false);
    for (point, curve) in [
        (at(0, End), id(1)),
        (at(1, At), id(2)),
        (at(2, At), id(0)),
        (at(1, Start), id(0)),
    ] {
        let mut s = f.saved();
        s.constraints.push(SketchConstraint {
            id: id(40),
            rule: Rule::PointOnCurve { point, curve },
        });
        let error = f
            .doc
            .write(|w| w.put_object(f.sketch, None, 0, None, &ObjectPayload::Sketch(s)))
            .expect_err("invalid reference");
        assert!(error.to_string().contains(&uuid(40)), "{error}");
    }
}

#[test]
fn point_on_curve_round_trips_the_point_and_target_through_edit_and_inspect() -> TestResult {
    if !native() {
        return Ok(());
    }
    let f = drawing(
        vec![line([0., 0.], [5., 0.]), arc(5., 2., 2., 0., FRAC_PI_2)],
        vec![],
        false,
    );
    let out = f.root.path().join("attached.fcad");
    let input = json!({"request_version":1,"changes":[{
        "kind":"add_constraint","sketch":f.sketch,"constraint":{"id":id(40),
        "rule":{"kind":"point_on_curve","point":at(0,End),"curve":id(1)}}
    }]});
    assert_eq!(response(edit(&f.path, &out, &input), 0)["ok"], true);
    let info = response(
        crate::cli()
            .arg("inspect")
            .arg(&out)
            .arg("--json")
            .output()?,
        0,
    );
    assert_eq!(
        info["result"]["sketches"][0]["constraints"],
        json!([{
            "constraint_id":id(40),"rule":{"kind":"point_on_curve",
                "point":{"curve_id":id(0),"at":"end"},"curve_id":id(1)}
        }])
    );
    let mut expected = f.saved();
    expected.constraints.push(SketchConstraint {
        id: id(40),
        rule: Rule::PointOnCurve {
            point: at(0, End),
            curve: id(1),
        },
    });
    assert_eq!(
        Document::open_read_only(out)?
            .object(f.sketch)?
            .expect("sketch")
            .payload,
        ObjectPayload::Sketch(expected)
    );
    Ok(())
}
