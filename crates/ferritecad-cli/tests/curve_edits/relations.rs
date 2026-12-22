// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_eval::SketchConflict;
use serde_json::json;

fn circle(x: f64, y: f64, radius: f64) -> SketchCurve {
    curve(SketchGeometry::Circle {
        center: point(x, y),
        radius,
    })
}

pub(super) fn dot(x: f64, y: f64) -> SketchCurve {
    curve(SketchGeometry::Point { at: point(x, y) })
}

fn size(i: usize, r: f64) -> Rule {
    Rule::Radius {
        curve: id(i),
        radius: mm(r),
    }
}

fn curves(a: usize, b: usize) -> Rule {
    Rule::Tangent(SketchTangency::Curves {
        curve_a: id(a),
        curve_b: id(b),
    })
}

fn joint(a: SketchPointRef, b: SketchPointRef) -> Rule {
    Rule::Tangent(SketchTangency::Ends { a, b })
}

pub(super) fn distance(a: SketchPointRef, b: SketchPointRef, d: f64) -> Rule {
    Rule::Distance {
        a,
        b,
        distance: mm(d),
    }
}

fn near(actual: f64, expected: f64) {
    assert!((actual - expected).abs() <= 1e-9, "{actual} vs {expected}");
}

pub(super) fn check(f: &Drawing, rule: Rule, dof: [usize; 2], impossible: Rule) -> Sketch {
    let mut s = f.saved();
    let solve = |s: &Sketch| {
        solve_sketch(s, f.sketch)
            .expect("solve")
            .expect("constrained")
    };
    assert_eq!(solve(&s).1.degrees_of_freedom(), dof[0]);
    s.constraints.push(SketchConstraint {
        id: id(40),
        rule: rule.clone(),
    });
    let (solved, report) = solve(&s);
    assert_eq!(report.degrees_of_freedom(), dof[1]);
    assert_eq!(report.redundant(), &[]);
    s.constraints.push(SketchConstraint {
        id: id(41),
        rule: rule.clone(),
    });
    let (_, report) = solve(&s);
    assert_eq!(report.degrees_of_freedom(), dof[1]);
    assert_eq!(report.redundant(), &[id(41)]);
    s.constraints.pop();
    s.constraints.push(SketchConstraint {
        id: id(42),
        rule: impossible.clone(),
    });
    let error = solve_sketch(&s, f.sketch).expect_err("contradictory dimension");
    let facts = SketchConflict::of(&error).expect("typed conflict");
    assert_eq!(facts.sketch(), f.sketch);
    let labels = SketchLabels::new(&s, Default::default());
    let description = error.to_string();
    for c in facts.constraints() {
        assert_eq!(c.label(), labels.constraint(c.id()));
        assert!(description.contains(c.label()), "{description}");
        assert!(!description.contains(&c.id().to_string()));
    }
    let named: Vec<_> = facts
        .constraints()
        .iter()
        .map(|c| (c.id(), c.rule()))
        .collect();
    assert!(
        named.ends_with(&[(id(40), &rule), (id(42), &impossible)]),
        "{named:?}"
    );
    solved
}

#[test]
fn reflection_requires_the_join_to_be_perpendicular_to_the_axis() {
    if !native() {
        return;
    }
    let f = drawing(
        vec![dot(1., 2.), dot(6., 4.), line([3., 3.], [3., 8.])],
        vec![
            fixed(at(0, At), 1., 2.),
            fixed(at(2, Start), 3., 3.),
            fixed(at(2, End), 3., 8.),
        ],
        false,
    );
    let a = at(0, At);
    let b = at(1, At);
    let axis = SketchSegmentRef::new(at(2, Start), at(2, End));
    let s = check(
        &f,
        Rule::Symmetric { a, b, axis },
        [2, 0],
        distance(a, b, 6.),
    );
    let SketchGeometry::Point { at: p } = s.curves[1].geometry else {
        panic!("reflection")
    };
    near(p.x, 5.);
    near(p.y, 2.);
}

#[test]
fn midpoint_bisects_both_coordinates_even_from_a_seed_beyond_the_segment() {
    if !native() {
        return;
    }
    let a = at(0, Start);
    let b = at(0, End);
    let p = at(1, At);
    let f = drawing(
        vec![line([1., 2.], [3., 3.]), dot(6., 4.)],
        vec![fixed(a, 1., 2.), fixed(b, 3., 3.)],
        false,
    );
    let rule = Rule::Midpoint {
        point: p,
        segment: SketchSegmentRef::new(a, b),
    };
    let s = check(&f, rule, [2, 0], distance(a, p, 2.));
    let SketchGeometry::Point { at: p } = s.curves[1].geometry else {
        panic!("midpoint")
    };
    near(p.x, 2.);
    near(p.y, 2.5);
}

#[test]
fn line_arc_joint_holds_the_stored_end_and_its_radius_normal() {
    if !native() {
        return;
    }
    for sign in [1., -1.] {
        let free = drawing(
            vec![
                line([-10., 0.], [0., 0.]),
                arc(0., 5., 5., -FRAC_PI_2 + 0.05, -FRAC_PI_2 + sign * FRAC_PI_2),
            ],
            vec![joint(at(0, End), at(1, Start))],
            false,
        );
        let (_, report) = solve_sketch(&free.saved(), free.sketch)
            .expect("free joint")
            .expect("rule");
        assert_eq!(report.degrees_of_freedom(), 6);
        assert!(report.redundant().is_empty());
        let a = at(0, End);
        let b = at(1, Start);
        let f = drawing(
            vec![
                line([-10., 0.], [0., 0.]),
                arc(0., 5., 5., -FRAC_PI_2 + 0.05, -FRAC_PI_2 + sign * FRAC_PI_2),
                dot(2., 5.),
            ],
            vec![
                fixed(at(0, Start), -10., 0.),
                fixed(a, 0., 0.),
                Rule::Horizontal {
                    a: at(1, Center),
                    b: at(2, At),
                },
                fixed(at(2, At), 2., 5.),
            ],
            false,
        );
        let s = check(&f, joint(a, b), [4, 1], size(1, 4.));
        let SketchGeometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } = s.curves[1].geometry
        else {
            panic!("arc")
        };
        near(center.x, 0.);
        near(center.y, 5.);
        near(radius, 5.);
        near(start_angle, -FRAC_PI_2);
        assert_eq!((end_angle - start_angle).signum(), sign);
    }
}

#[test]
fn initial_separation_selects_internal_or_external_for_every_circular_pair() {
    if !native() {
        return;
    }
    let a = at(0, Center);
    let b = at(1, Center);
    for (d, target) in [(2.8, 3.), (4.99, 3.), (5., 7.), (5.01, 7.), (7.2, 7.)] {
        for arcs in 0..=2 {
            let left = if arcs == 2 {
                arc(0., 0., 5., 0.2, 1.)
            } else {
                circle(0., 0., 5.)
            };
            let right = if arcs >= 1 {
                arc(d, 0., 2., 0.3, 1.)
            } else {
                circle(d, 0., 2.)
            };
            let f = drawing(
                vec![left, right],
                vec![
                    fixed(a, 0., 0.),
                    size(0, 5.),
                    size(1, 2.),
                    Rule::Horizontal { a, b },
                ],
                false,
            );
            let rule = curves(0, 1);
            let s = if d == 7.2 && arcs == 0 {
                check(&f, rule, [1, 0], distance(a, b, 6.))
            } else {
                let mut s = f.saved();
                s.constraints.push(SketchConstraint { id: id(40), rule });
                let (s, report) = solve_sketch(&s, f.sketch)
                    .expect("tangency")
                    .expect("result");
                assert_eq!(report.degrees_of_freedom(), 2 * arcs);
                assert!(report.redundant().is_empty());
                s
            };
            let (SketchGeometry::Circle { center, radius }
            | SketchGeometry::Arc { center, radius, .. }) = s.curves[1].geometry
            else {
                panic!("circular curve")
            };
            near(center.x, target);
            near(center.y, 0.);
            near(radius, 2.);
        }
    }
}

#[test]
fn either_operand_can_supply_the_supporting_line() {
    if !native() {
        return;
    }
    let a = at(0, Start);
    let b = at(0, End);
    for (round, free) in [(circle(5., 3., 2.), 0), (arc(5., 3., 2., 0.3, 1.), 2)] {
        let f = drawing(
            vec![line([0., 0.], [5., 0.]), round],
            vec![
                fixed(a, 0., 0.),
                fixed(b, 5., 0.),
                size(1, 2.),
                Rule::Vertical {
                    a: b,
                    b: at(1, Center),
                },
            ],
            false,
        );
        for rule in [curves(0, 1), curves(1, 0)] {
            let s = check(&f, rule, [free + 1, free], distance(b, at(1, Center), 3.));
            let (SketchGeometry::Circle { center, .. } | SketchGeometry::Arc { center, .. }) =
                s.curves[1].geometry
            else {
                panic!("circular curve")
            };
            near(center.x, 5.);
            near(center.y, 2.);
        }
    }
}

// All three families contribute to the same extruded profile. One arc is clockwise.
pub(super) fn slot_row() -> Result<String, Box<dyn std::error::Error>> {
    let mut axis = line([10., 0.], [10., 5.]);
    axis.construction = true;
    let f = drawing(
        vec![
            arc(20., 0., 3., -FRAC_PI_2, FRAC_PI_2),
            arc(0., 0., 3., 3. * FRAC_PI_2, FRAC_PI_2),
            line([20., 3.], [0., 3.]),
            line([0., -3.], [20., -3.]),
            axis,
            dot(9., 1.),
        ],
        vec![],
        true,
    );
    let a = at(0, Center);
    let b = at(1, Center);
    let axis = SketchSegmentRef::new(at(4, Start), at(4, End));
    let rules = [
        joint(at(0, End), at(2, Start)),
        joint(at(2, End), at(1, End)),
        joint(at(1, Start), at(3, Start)),
        joint(at(3, End), at(0, Start)),
        fixed(axis.from, 10., 0.),
        fixed(axis.to, 10., 5.),
        Rule::Symmetric { a, b, axis },
        Rule::Horizontal { a, b: axis.from },
        distance(a, b, 20.),
        size(0, 3.),
        size(1, 3.),
        Rule::Midpoint {
            point: at(5, At),
            segment: SketchSegmentRef::new(a, b),
        },
    ];
    let changes: Vec<_> = rules
        .into_iter()
        .enumerate()
        .map(|(i, rule)| EditChange::AddConstraint {
            sketch: f.sketch,
            constraint: SketchConstraint {
                id: id(10 + i),
                rule,
            },
        })
        .collect();
    let out = f.root.path().join("tangent.fcad");
    accepted(&f.path, &out, &changes);
    measure(&f, &out, "tangent-slot", 3. * (120. + 9. * PI), |curves| {
        let SketchGeometry::Point { at: p } = curves[5].geometry() else {
            panic!("midpoint")
        };
        near(p.x, 10.);
        near(p.y, 0.);
    })
}

fn input(sketch: ferritecad_types::ObjectId, rule: serde_json::Value) -> serde_json::Value {
    json!({"request_version":1,"changes":[{
        "kind":"add_constraint","sketch":sketch,"constraint":{"id":id(40),"rule":rule}
    }]})
}

#[test]
fn edit_and_inspect_distinguish_curves_ends_axis_and_segment() -> TestResult {
    if !native() {
        return Ok(());
    }
    let f = drawing(
        vec![
            line([0., 0.], [5., 0.]),
            arc(5., 2., 2., -FRAC_PI_2, 0.),
            dot(2., 2.),
            dot(2., -2.),
            circle(9., 2., 1.),
            circle(0., 2., 2.),
        ],
        vec![],
        false,
    );
    let a = json!({"curve_id":id(0),"at":"start"});
    let b = json!({"curve_id":id(0),"at":"end"});
    let axis = json!({"from":a,"to":b});
    let p = json!({"curve_id":id(2),"at":"at"});
    let q = json!({"curve_id":id(3),"at":"at"});
    let segment = SketchSegmentRef::new(at(0, Start), at(0, End));
    let whole = json!({"kind":"tangent","curve_a":id(0),"curve_b":id(1)});
    for (i, (raw, expected, label)) in [
        (whole.clone(), whole, "Tangent: Line 1 and Arc 1"),
        (
            json!({"kind":"point_on_curve","point":at(0,End),"curve":id(1)}),
            json!({"kind":"point_on_curve","point":b,"curve_id":id(1)}),
            "Point on curve: Line 1 end on Arc 1",
        ),
        (
            json!({"kind":"point_on_curve","point":at(0,Start),"curve":id(5)}),
            json!({"kind":"point_on_curve","point":a,"curve_id":id(5)}),
            "Point on curve: Line 1 start on Circle 2",
        ),
        (
            json!({"kind":"tangent","a":at(0,End),"b":at(1,Start)}),
            json!({"kind":"tangent","a":b,"b":{"curve_id":id(1),"at":"start"}}),
            "Tangent joint: Line 1 end and Arc 1 start",
        ),
        (
            json!({"kind":"symmetric","a":at(2,At),"b":at(3,At),"axis":segment}),
            json!({"kind":"symmetric","a":p,"b":q,"axis":axis}),
            "Symmetric: Point 1 and Point 2 about Line 1",
        ),
        (
            json!({"kind":"midpoint","point":at(2,At),"segment":segment}),
            json!({"kind":"midpoint","point":p,"segment":axis}),
            "Midpoint: Point 1 on Line 1",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let out = f.root.path().join(format!("rule-{i}.fcad"));
        assert_eq!(
            response(edit(&f.path, &out, &input(f.sketch, raw)), 0)["ok"],
            true
        );
        let info = response(
            crate::cli()
                .arg("inspect")
                .arg(out)
                .arg("--json")
                .output()?,
            0,
        );
        assert_eq!(
            info["result"]["sketches"][0]["constraints"],
            json!([{"constraint_id":id(40),"label":label,"rule":expected}])
        );
    }
    Ok(())
}

#[test]
fn edit_rejects_mixed_and_mistyped_tangent_operands() {
    let f = drawing(
        vec![
            line([0., 0.], [1., 0.]),
            line([1., 0.], [2., 0.]),
            circle(0., 2., 2.),
            dot(0., 0.),
        ],
        vec![],
        false,
    );
    let out = f.root.path().join("invalid.fcad");
    for raw in [
        json!({"kind":"tangent","curve_a":id(0),"curve_b":id(2),"a":at(0,Start)}),
        json!({"kind":"tangent","a":at(0,Start),"b":{"curve":id(1),"at":"end","z":1}}),
        json!({"kind":"tangent","a":at(0,Start)}),
    ] {
        let info = response(edit(&f.path, &out, &input(f.sketch, raw)), 2);
        assert_eq!(
            info["error"]["message"],
            "invalid input: invalid edit request JSON"
        );
    }
    if !super::super::native() {
        return;
    }
    for (rule, label) in [
        (curves(0, 1), "Tangent: Line 1 and Line 2"),
        (curves(2, 2), "Tangent: Circle 1 and Circle 1"),
        (curves(2, 3), "Tangent: Circle 1 and Point 1"),
        (
            joint(at(0, Start), at(0, End)),
            "Tangent joint: Line 1 start and Line 1 end",
        ),
        (
            joint(at(0, Start), at(2, Center)),
            "Tangent joint: Line 1 start and Circle 1 center",
        ),
    ] {
        let raw = serde_json::to_value(rule).expect("rule");
        let info = response(edit(&f.path, &out, &input(f.sketch, raw)), 2);
        let message = format!(
            "invalid input: {label}. For tangency, select a line and a \
            circular curve, two circular curves, or the ends of two different curves"
        );
        assert_eq!(info["error"]["message"], message);
    }
}

#[test]
fn rejected_relations_name_the_operands_and_the_bad_direction() {
    let f = drawing(
        vec![
            line([0., 0.], [1., 0.]),
            line([0., 1.], [1., 1.]),
            circle(0., 2., 2.),
            dot(0., 0.),
        ],
        vec![],
        false,
    );
    let mut s = f.saved();
    let mut reject = |rule| {
        s.constraints = vec![SketchConstraint { id: id(40), rule }];
        solve_sketch(&s, f.sketch)
            .expect_err("invalid operands")
            .to_string()
    };
    assert_eq!(
        reject(curves(0, 1)),
        "constraint problem: Tangent: Line 1 and Line 2. Tangency requires at least one circle or arc"
    );
    if !solver_available() {
        return;
    }
    let collapsed = SketchSegmentRef::new(at(0, Start), at(3, At));
    for (rule, label) in [
        (
            Rule::Symmetric {
                a: at(1, Start),
                b: at(1, End),
                axis: collapsed,
            },
            "Symmetric: Line 2 start and Line 2 end about Line 1 start to Point 1",
        ),
        (
            Rule::Midpoint {
                point: at(1, Start),
                segment: collapsed,
            },
            "Midpoint: Line 2 start on Line 1 start to Point 1",
        ),
    ] {
        let reason = reject(rule);
        assert!(
            reason.contains(label) && reason.contains("no length"),
            "{reason}"
        );
        assert!(!reason.contains(&id(40).to_string()));
    }
}

#[test]
fn missing_solver_reports_the_same_reason_as_radius_for_every_relation() {
    if solver_available() {
        return;
    }
    let f = drawing(
        vec![
            line([0., 0.], [1., 0.]),
            arc(1., 2., 2., -FRAC_PI_2, 0.),
            dot(1., 2.),
        ],
        vec![],
        false,
    );
    let mut s = f.saved();
    let segment = SketchSegmentRef::new(at(0, Start), at(0, End));
    let mut failure = |rule| {
        s.constraints = vec![SketchConstraint { id: id(40), rule }];
        let e = solve_sketch(&s, f.sketch).expect_err("solver missing");
        assert_eq!(e.kind(), ferritecad_types::ErrorKind::Unsupported);
        e.to_string()
    };
    let message = failure(size(1, 2.));
    for rule in [
        Rule::PointOnCurve {
            point: at(0, End),
            curve: id(1),
        },
        curves(0, 1),
        joint(at(0, End), at(1, Start)),
        Rule::Symmetric {
            a: at(2, At),
            b: at(1, Center),
            axis: segment,
        },
        Rule::Midpoint {
            point: at(2, At),
            segment,
        },
    ] {
        assert_eq!(failure(rule), message);
    }
}

#[test]
fn arc_arc_and_line_line_joints_align_parallel_vectors() {
    if !native() {
        return;
    }
    for (pair, free) in [
        (
            vec![
                arc(0., 0., 5., -FRAC_PI_2, 0.),
                arc(8., 0., 3., PI + 0.05, 1.5 * PI),
            ],
            7,
        ),
        (
            vec![line([-5., 0.], [0., 0.]), line([0.1, 0.1], [4., 0.])],
            5,
        ),
    ] {
        let f = drawing(pair, vec![joint(at(0, End), at(1, Start))], false);
        let (s, r) = solve_sketch(&f.saved(), f.sketch)
            .expect("joint")
            .expect("solved");
        assert_eq!(r.degrees_of_freedom(), free);
        assert!(r.redundant().is_empty());
        let end = |i: usize| match s.curves[i].geometry {
            SketchGeometry::Line { start, end } => {
                if i == 0 {
                    (end, start)
                } else {
                    (start, end)
                }
            }
            SketchGeometry::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => {
                let angle = if i == 0 { end_angle } else { start_angle };
                (
                    point(
                        center.x + radius * angle.cos(),
                        center.y + radius * angle.sin(),
                    ),
                    center,
                )
            }
            _ => panic!("end required"),
        };
        let ((a, c), (b, d)) = (end(0), end(1));
        near(a.x, b.x);
        near(a.y, b.y);
        near((a.x - c.x) * (b.y - d.y) - (a.y - c.y) * (b.x - d.x), 0.);
    }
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
    let solved = check(
        &f,
        Rule::PointOnCurve {
            point,
            curve: id(0),
        },
        [2, 1],
        fixed(point, 7., 9.),
    );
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
    let mut reject = |point, curve| {
        let mut s = f.saved();
        s.constraints.push(SketchConstraint {
            id: id(40),
            rule: Rule::PointOnCurve { point, curve },
        });
        f.doc
            .write(|w| w.put_object(f.sketch, None, 0, None, &ObjectPayload::Sketch(s)))
            .expect_err("invalid reference")
            .to_string()
    };
    assert_eq!(
        reject(at(0, End), id(1)),
        "invalid input: Point on curve: Line 1 end on Point 1. Select a line, circle or arc as the target"
    );
    for (point, curve) in [
        (at(1, At), id(2)),
        (at(2, At), id(0)),
        (at(1, Start), id(0)),
    ] {
        let error = reject(point, curve);
        assert!(error.contains(&uuid(40)), "{error}");
    }
}
