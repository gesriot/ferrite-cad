// SPDX-License-Identifier: MIT
use super::*;
use serde_json::json;

pub(super) fn trim(f: &Drawing, i: usize, x: f64, y: f64) -> EditChange {
    EditChange::TrimCurve {
        sketch: f.sketch,
        curve: id(i),
        point: point(x, y),
    }
}
pub(super) fn extend(f: &Drawing, i: usize, end: SketchPointSelector) -> EditChange {
    EditChange::ExtendCurve {
        sketch: f.sketch,
        curve: id(i),
        end,
    }
}

pub(super) fn saved(f: &Drawing, path: &Path) -> Sketch {
    let doc = Document::open_read_only(path).expect("edited file");
    let ObjectPayload::Sketch(sketch) =
        doc.object(f.sketch).expect("read").expect("sketch").payload
    else {
        panic!("missing drawing")
    };
    sketch
}

pub(super) fn round_end_rows() -> Result<Vec<String>, Box<dyn std::error::Error>> {
    let length = |i, n| Rule::Distance {
        a: at(i, Start),
        b: at(i, End),
        distance: mm(n),
    };
    let horizontal = |i| Rule::Horizontal {
        a: at(i, Start),
        b: at(i, End),
    };
    let f = drawing(
        vec![
            line([0., 0.], [60., 0.]),
            line([60., 0.], [60., 20.]),
            line([60., 20.], [0., 20.]),
            line([0., 20.], [0., 0.]),
            curve(SketchGeometry::Circle {
                center: point(60., 10.),
                radius: 10.,
            }),
        ],
        vec![
            length(3, 20.),
            Rule::Radius {
                curve: id(4),
                radius: mm(10.),
            },
            fixed(at(0, Start), 0., 0.),
            horizontal(0),
            horizontal(2),
            Rule::Vertical {
                a: at(3, Start),
                b: at(3, End),
            },
            length(0, 60.),
            length(2, 60.),
            join(3, End, 0, Start),
            join(2, End, 3, Start),
            Rule::Vertical {
                a: at(4, Center),
                b: at(0, End),
            },
            join(0, End, 1, Start),
            join(1, End, 2, Start),
        ],
        false,
    );
    let solid = f.root.path().join("round.fcad");
    let changes = [
        trim(&f, 1, 60., 10.),
        trim(&f, 4, 50., 10.),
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
    let out = response(
        edit(
            &f.path,
            &solid,
            &ferritecad_fixtures::edit_request_json(&changes),
        ),
        0,
    );
    let reports = &out["result"]["curve_edits"];
    assert_eq!(reports[0]["curve_label"], "Line 2");
    assert_eq!(
        reports[0]["removed_constraints"],
        json!([
            {"constraint_id":id(21),"label":"Coincident: Line 1 end, Line 2 start"},
            {"constraint_id":id(22),"label":"Coincident: Line 2 end, Line 3 start"}
        ])
    );
    assert_eq!(
        reports[0]["written_curves"],
        json!([
            {"curve_id":id(0),"label":"Line 1"},
            {"curve_id":id(2),"label":"Line 2"}
        ])
    );
    assert_eq!(reports[1]["curve_label"], "Circle 1");
    assert_eq!(
        reports[1]["written_curves"],
        json!([{"curve_id":id(4),"label":"Arc 1"}])
    );
    let before = f.saved();
    let cut = saved(&f, &solid);
    assert_eq!(cut.curves.len(), 4);
    for (i, j) in [(0, 0), (1, 2), (2, 3)] {
        assert_eq!(cut.curves[i], before.curves[j]);
    }
    assert_eq!(cut.curves[3].id, id(4));
    assert_eq!(&cut.constraints[..11], &before.constraints[..11]);
    assert_eq!(cut.constraints.len(), 13);
    assert_eq!(cut.constraints[11].rule, join(4, Start, 0, End));
    assert_eq!(cut.constraints[12].rule, join(4, End, 2, Start));
    let resized = f.root.path().join("narrow.fcad");
    accepted(
        &solid,
        &resized,
        &[
            set(&f, ExpressionSlot::Distance { constraint: id(10) }, 16.),
            set(&f, ExpressionSlot::Radius { constraint: id(11) }, 8.),
        ],
    );
    assert_eq!(saved(&f, &resized).curves, cut.curves);
    let mut rows = Vec::new();
    for (path, w) in [(&solid, 20.), (&resized, 16.)] {
        let r = w / 2.;
        rows.push(measure(
            &f,
            path,
            &format!("trim-{w}"),
            5. * (60. * w + PI * r * r / 2.),
            |curves| {
                let SketchGeometry::Arc {
                    center,
                    radius,
                    start_angle,
                    end_angle,
                } = curves[3].geometry()
                else {
                    panic!("round end")
                };
                assert!(
                    (radius - r).abs() <= 1e-7
                        && (center.x - 60.).abs() <= 1e-7
                        && (center.y - r).abs() <= 1e-7
                );
                assert!((end_angle - start_angle - PI).abs() * r <= 1e-7);
                for (i, angle, y) in [(0, start_angle, 0.), (1, end_angle, w)] {
                    let SketchGeometry::Line { start, end } = curves[i].geometry() else {
                        panic!("straight side")
                    };
                    let p = if i == 0 { end } else { start };
                    assert!((p.x - 60.).hypot(p.y - y) <= 1e-7);
                    assert!(
                        (p.x - center.x - radius * angle.cos())
                            .hypot(p.y - center.y - radius * angle.sin())
                            <= 1e-7
                    );
                }
            },
        )?);
    }
    Ok(rows)
}

fn on(point: SketchPointRef, target: usize) -> Rule {
    Rule::PointOnCurve {
        point,
        curve: id(target),
    }
}

fn apply(f: &Drawing, change: EditChange, removed: &[usize]) -> Sketch {
    let out = f.root.path().join("changed.fcad");
    let reply = response(
        edit(
            &f.path,
            &out,
            &ferritecad_fixtures::edit_request_json(&[change]),
        ),
        0,
    );
    let report = &reply["result"]["curve_edits"][0];
    let before = SketchLabels::new(&f.saved(), SketchUnits::default());
    assert_eq!(report["sketch_name"], "Drawing");
    assert_eq!(report["curve_label"], before.curve(id(0)));
    assert_eq!(
        report["removed_constraints"],
        json!(
            removed
                .iter()
                .map(|&i| json!({"constraint_id":id(i),"label":before.constraint(id(i))}))
                .collect::<Vec<_>>()
        )
    );
    assert_eq!(report["sketch_id"], json!(f.sketch));
    assert_eq!(report["curve_id"], json!(id(0)));
    let s = saved(f, &out);
    let (solved, _) = solve_sketch(&s, f.sketch)
        .expect("solve")
        .expect("constraints");
    assert_eq!(solved.curves.len(), s.curves.len());
    let count = s.curves.len() + 1 - f.saved().curves.len();
    let after = SketchLabels::new(&s, SketchUnits::default());
    assert_eq!(
        report["written_curves"],
        json!(
            s.curves[..count]
                .iter()
                .map(|c| json!({"curve_id":c.id,"label":after.curve(c.id)}))
                .collect::<Vec<_>>()
        )
    );
    s
}

#[test]
fn middle_trim_preserves_start_and_transfers_end_to_new_piece() {
    if !native() {
        return;
    }
    let f = drawing(
        vec![
            line([0., 0.], [12., 0.]),
            SketchCurve {
                projection: None,
                construction: true,
                ..line([3., -2.], [3., 2.])
            },
            line([8., 0.], [8., 3.]),
            curve(SketchGeometry::Point { at: point(9., 0.) }),
        ],
        vec![
            fixed(at(0, Start), 0., 0.),
            fixed(at(0, End), 12., 0.),
            Rule::Horizontal {
                a: at(0, Start),
                b: at(0, End),
            },
            on(at(3, At), 0),
            fixed(at(2, End), 8., 3.),
        ],
        false,
    );
    let before = f.saved();
    let s = apply(&f, trim(&f, 0, 5., 0.), &[]);
    assert_eq!(s.curves[0].id, id(0));
    assert_eq!(s.curves[0].geometry, line([0., 0.], [3., 0.]).geometry);
    let right = s.curves[1].id;
    assert!(!before.curves.iter().any(|c| c.id == right));
    assert_eq!(s.curves[1].geometry, line([8., 0.], [12., 0.]).geometry);
    assert_eq!(s.curves[2..], before.curves[1..]);
    let end = SketchPointRef::new(right, End);
    assert_eq!(s.constraints.len(), 7);
    assert_eq!(s.constraints[0], before.constraints[0]);
    assert_eq!(s.constraints[1].id, id(11));
    assert_eq!(s.constraints[1].rule, fixed(end, 12., 0.));
    assert_eq!(
        s.constraints[2].rule,
        Rule::Horizontal {
            a: at(0, Start),
            b: end
        }
    );
    assert_eq!(
        s.constraints[3].rule,
        Rule::PointOnCurve {
            point: at(3, At),
            curve: right
        }
    );
    assert_eq!(s.constraints[4], before.constraints[4]);
    assert_eq!(s.constraints[5].rule, on(at(0, End), 1));
    assert_eq!(
        s.constraints[6].rule,
        Rule::Coincident {
            a: SketchPointRef::new(right, Start),
            b: at(2, Start)
        }
    );
}

#[test]
fn end_trim_uses_the_solved_guide_and_reports_only_lost_points() {
    if !native() {
        return;
    }
    let f = drawing(
        vec![line([0., 0.], [12., 0.]), line([6., -2.], [6., 2.])],
        vec![
            fixed(at(0, Start), 0., 0.),
            fixed(at(0, End), 12., 0.),
            Rule::Horizontal {
                a: at(0, Start),
                b: at(0, End),
            },
            fixed(at(1, Start), 3., -2.),
            fixed(at(1, End), 3., 2.),
        ],
        false,
    );
    let before = f.saved();
    let s = apply(&f, trim(&f, 0, 1., 0.), &[10, 12]);
    let right = s.curves[0].id;
    assert_ne!(right, id(0));
    assert_eq!(s.curves[0].geometry, line([3., 0.], [12., 0.]).geometry);
    assert_eq!(s.curves[1..], before.curves[1..]);
    assert_eq!(s.constraints.len(), 4);
    assert_eq!(s.constraints[0].id, id(11));
    assert_eq!(
        s.constraints[0].rule,
        fixed(SketchPointRef::new(right, End), 12., 0.)
    );
    assert_eq!(s.constraints[1..3], before.constraints[3..]);
    assert_eq!(
        s.constraints[3].rule,
        on(SketchPointRef::new(right, Start), 1)
    );
    // The cut end should keep following its guide after a dimension change.
    let moved = f.root.path().join("moved.fcad");
    accepted(
        &f.root.path().join("changed.fcad"),
        &moved,
        &[
            set(&f, ExpressionSlot::FixedX { constraint: id(13) }, 4.),
            set(&f, ExpressionSlot::FixedX { constraint: id(14) }, 4.),
        ],
    );
    let edited = saved(&f, &moved);
    assert_eq!(edited.curves, s.curves);
    let (solved, _) = solve_sketch(&edited, f.sketch)
        .expect("solve")
        .expect("constrained");
    let SketchGeometry::Line { start, .. } = solved.curves[0].geometry else {
        panic!("trimmed line")
    };
    assert!((start.x - 4.).abs() <= 1e-7);
}

#[test]
fn opposite_picks_keep_complementary_semicircles() {
    if !native() {
        return;
    }
    for (x, first, second, start) in [(5., 2, 1, FRAC_PI_2), (-5., 1, 2, 3. * FRAC_PI_2)] {
        let f = drawing(
            vec![
                curve(SketchGeometry::Circle {
                    center: point(0., 0.),
                    radius: 5.,
                }),
                line([0., -8.], [0., -2.]),
                line([0., 2.], [0., 8.]),
            ],
            vec![Rule::Radius {
                curve: id(0),
                radius: mm(5.),
            }],
            false,
        );
        let s = apply(&f, trim(&f, 0, x, 0.), &[]);
        assert_eq!(s.curves[0].id, id(0));
        assert_eq!(s.curves[1..], f.saved().curves[1..]);
        assert_arc(&s.curves[0], start, start + PI);
        assert_eq!(s.constraints.len(), 3);
        assert_eq!(s.constraints[0], f.saved().constraints[0]);
        assert_eq!(s.constraints[1].rule, on(at(0, Start), first));
        assert_eq!(s.constraints[2].rule, on(at(0, End), second));
    }
}

fn assert_arc(c: &SketchCurve, a: f64, b: f64) {
    let SketchGeometry::Arc {
        center,
        radius,
        start_angle,
        end_angle,
    } = c.geometry
    else {
        panic!("arc")
    };
    assert_eq!(center, point(0., 0.));
    assert_eq!(radius, 5.);
    assert!((start_angle - a).abs() * radius <= 1e-7 && (end_angle - b).abs() * radius <= 1e-7);
}

#[test]
fn clockwise_split_and_tangent_cut_leave_only_positive_lengths() {
    if !native() {
        return;
    }
    let f = drawing(
        vec![arc(0., 0., 5., 0., -PI), line([-6., -3.], [6., -3.])],
        vec![fixed(at(0, End), -5., 0.)],
        false,
    );
    let s = apply(&f, trim(&f, 0, 0., -5.), &[]);
    let right = s.curves[1].id;
    assert_ne!(right, id(0));
    assert_eq!(s.curves[0].id, id(0));
    assert_eq!(s.curves[2..], f.saved().curves[1..]);
    let a = 0.6f64.asin();
    assert_arc(&s.curves[0], 0., -a);
    assert_arc(&s.curves[1], -PI + a, -PI);
    assert_eq!(s.constraints.len(), 3);
    assert_eq!(s.constraints[0].id, id(10));
    assert_eq!(
        s.constraints[0].rule,
        fixed(SketchPointRef::new(right, End), -5., 0.)
    );
    assert_eq!(s.constraints[1].rule, on(at(0, End), 1));
    assert_eq!(
        s.constraints[2].rule,
        on(SketchPointRef::new(right, Start), 1)
    );

    let f = drawing(
        vec![
            line([0., 0.], [12., 0.]),
            curve(SketchGeometry::Circle {
                center: point(4., 3.),
                radius: 3.,
            }),
        ],
        vec![fixed(at(0, End), 12., 0.)],
        false,
    );
    let s = apply(&f, trim(&f, 0, 10., 0.), &[10]);
    assert_eq!(s.curves[0].id, id(0));
    assert_eq!(s.curves[0].geometry, line([0., 0.], [4., 0.]).geometry);
    assert_eq!(s.curves[1..], f.saved().curves[1..]);
    assert_eq!(s.constraints.len(), 1);
    assert_eq!(s.constraints[0].rule, on(at(0, End), 1));
}

#[test]
fn extend_chooses_the_nearest_drawn_hit_in_the_requested_direction() {
    if !native() {
        return;
    }
    for (other, x) in [
        (line([16., -5.], [16., 5.]), 16.),
        (
            curve(SketchGeometry::Circle {
                center: point(20., 0.),
                radius: 3.,
            }),
            17.,
        ),
        (arc(20., 0., 3., -1., 1.), 23.),
    ] {
        let f = drawing(
            vec![
                line([0., 0.], [12., 0.]),
                other,
                line([13., 1.], [13., 2.]),
                line([25., -5.], [25., 5.]),
            ],
            vec![fixed(at(0, Start), 0., 0.), fixed(at(0, End), 12., 0.)],
            false,
        );
        let s = apply(&f, extend(&f, 0, End), &[11]);
        assert_eq!(s.curves[0].id, id(0));
        assert_eq!(s.curves[0].geometry, line([0., 0.], [x, 0.]).geometry);
        assert_eq!(s.curves[1..], f.saved().curves[1..]);
        assert_eq!(s.constraints.len(), 2);
        assert_eq!(s.constraints[0], f.saved().constraints[0]);
        assert_eq!(s.constraints[1].rule, on(at(0, End), 1));
    }
    let f = drawing(
        vec![line([0., 0.], [12., 0.]), line([-4., -3.], [-4., 0.])],
        vec![],
        false,
    );
    let s = apply(&f, extend(&f, 0, Start), &[]);
    assert_eq!(s.curves[0].id, id(0));
    assert_eq!(s.curves[0].geometry, line([-4., 0.], [12., 0.]).geometry);
    assert_eq!(s.constraints.len(), 1);
    assert_eq!(s.constraints[0].rule, join(0, Start, 1, End));
}

#[test]
fn extending_either_arc_end_preserves_the_sweep_direction() {
    if !native() {
        return;
    }
    for sign in [-1., 1.] {
        for end in [Start, End] {
            let f = drawing(
                vec![
                    arc(0., 0., 5., 0., sign * FRAC_PI_2),
                    curve(SketchGeometry::Circle {
                        center: point(-5., -sign * 5.),
                        radius: 5.,
                    }),
                ],
                vec![Rule::Radius {
                    curve: id(0),
                    radius: mm(5.),
                }],
                false,
            );
            let s = apply(&f, extend(&f, 0, end), &[]);
            let (a, b) = if end == Start {
                (-sign * FRAC_PI_2, sign * FRAC_PI_2)
            } else {
                (0., sign * PI)
            };
            assert_arc(&s.curves[0], a, b);
            assert_eq!(s.curves[0].id, id(0));
            assert_eq!(s.curves[1..], f.saved().curves[1..]);
            assert_eq!(s.constraints.len(), 2);
            assert_eq!(s.constraints[0], f.saved().constraints[0]);
            assert_eq!(s.constraints[1].rule, on(at(0, end), 1));
        }
    }
}

#[test]
fn invalid_picks_targets_and_curve_kinds_leave_no_output() {
    if !super::super::native() {
        return;
    }
    let f = drawing(
        vec![
            line([0., 0.], [12., 0.]),
            curve(SketchGeometry::Circle {
                center: point(4., 5.),
                radius: 3.,
            }),
            curve(SketchGeometry::Point { at: point(10., 0.) }),
        ],
        vec![],
        false,
    );
    let out = f.root.path().join("bad.fcad");
    for (change, message) in [
        (trim(&f, 99, 3., 0.), "cannot trim a missing curve"),
        (extend(&f, 99, Start), "cannot extend a missing curve"),
        (
            EditChange::ExtendCurve {
                sketch: f.plane,
                curve: id(0),
                end: End,
            },
            "datum plane \"XY\" is not a sketch",
        ),
        (trim(&f, 0, 3., 0.), "no intersection"),
        (trim(&f, 0, 3., 1.), "point on the drawn curve"),
        (trim(&f, 0, 14., 0.), "point on the drawn curve"),
        (
            extend(&f, 0, End),
            "no intersection in the extension direction",
        ),
        (extend(&f, 1, Start), "line or arc"),
        (extend(&f, 0, Center), "start or end"),
        (trim(&f, 2, 10., 0.), "line, circle or arc"),
    ] {
        let info = response(
            edit(
                &f.path,
                &out,
                &ferritecad_fixtures::edit_request_json(&[change]),
            ),
            2,
        );
        let text = info["error"]["message"].as_str().expect("message");
        assert!(text.contains(message), "{info}");
        assert!(!text.contains("0198f34f-"), "{text}");
    }
}

#[test]
fn released_point_keeps_its_visible_position_and_gains_two_degrees_of_freedom() {
    if !native() {
        return;
    }
    let f = drawing(
        vec![
            line([0., 0.], [12., 0.]),
            line([8., -2.], [8., 0.]),
            curve(SketchGeometry::Point { at: point(16., 1.) }),
            curve(SketchGeometry::Point { at: point(20., 7.) }),
        ],
        vec![
            fixed(at(0, End), 12., 0.),
            join(0, End, 2, At),
            fixed(at(3, At), 21., 7.),
        ],
        false,
    );
    let before = f.saved();
    let out = f.root.path().join("released.fcad");
    let request = ferritecad_fixtures::edit_request_json(&[trim(&f, 0, 11., 0.)]);
    let info = response(edit(&f.path, &out, &request), 0);
    let report = &info["result"]["curve_edits"][0];
    assert_eq!(
        report["removed_constraints"],
        json!([
            {"constraint_id":id(10),"label":"Fixed Line 1 end at x 12 mm, y 0 mm"},
            {"constraint_id":id(11),"label":"Coincident: Line 1 end, Point 1"}
        ])
    );
    assert_eq!(
        report["written_curves"],
        json!([
            {"curve_id":id(0),"label":"Line 1"},
            {"curve_id":id(2),"label":"Point 1"}
        ])
    );
    assert_eq!(report["degrees_of_freedom_before"], 6);
    assert_eq!(report["degrees_of_freedom_after"], 8);
    let cut = saved(&f, &out);
    let unaffected = |s: &Sketch, rule: usize| {
        Envelope::encode(
            "unchanged",
            &(&s.curves[1], &s.curves[3], &s.constraints[rule]),
        )
        .expect("CBOR")
        .payload
    };
    assert_eq!(unaffected(&cut, 0), unaffected(&before, 2));
    assert_eq!(cut.constraints[1].rule, join(0, End, 1, End));
    let (solved, _) = solve_sketch(&cut, f.sketch)
        .expect("solve")
        .expect("constrained");
    for s in [&cut, &solved] {
        let SketchGeometry::Point { at: p } = s.curves[2].geometry else {
            panic!("point")
        };
        assert!((p.x - 12.).hypot(p.y) <= 1e-7);
    }
    let readable = crate::cli()
        .arg("edit")
        .arg(&f.path)
        .args([
            "--expect-version",
            &f.doc.content_version().expect("version").to_string(),
            "--request",
        ])
        .arg(out.with_extension("json"))
        .arg("-o")
        .arg(f.root.path().join("plain.fcad"))
        .output()
        .expect("edit");
    assert!(readable.status.success());
    let text = String::from_utf8(readable.stdout).expect("CLI text");
    assert!(
        text.contains("Sketch \"Drawing\", Line 1 changed degrees of freedom from 6 to 8"),
        "{text}"
    );
    for item in ["removed_constraints", "written_curves"] {
        let key = if item == "removed_constraints" {
            "constraint_id"
        } else {
            "curve_id"
        };
        for entry in report[item].as_array().expect("entries") {
            let label = entry["label"].as_str().expect("label");
            let id = entry[key].as_str().expect("ID");
            assert!(text.contains(&format!("{label} ({id})")), "{text}");
        }
    }
}

#[test]
fn pick_and_intersections_use_the_solved_subject() {
    if !native() {
        return;
    }
    let f = drawing(
        vec![line([0., 5.], [12., 5.]), line([8., -1.], [8., 1.])],
        vec![fixed(at(0, Start), 0., 0.), fixed(at(0, End), 12., 0.)],
        false,
    );
    let s = apply(&f, trim(&f, 0, 10., 0.), &[11]);
    assert_eq!(s.curves[0].geometry, line([0., 0.], [8., 0.]).geometry);
    assert_eq!(s.curves[0].id, id(0));
    assert_eq!(s.constraints[0], f.saved().constraints[0]);
    assert_eq!(s.constraints[1].rule, on(at(0, End), 1));
}

#[test]
fn an_unsolved_sketch_cannot_be_cut_or_extended() {
    if !super::super::native() {
        return;
    }
    let f = drawing(
        vec![
            line([0., 0.], [12., 0.]),
            line([8., -1.], [8., 1.]),
            line([14., -1.], [14., 1.]),
        ],
        vec![fixed(at(0, End), 12., 0.), fixed(at(0, End), 11., 0.)],
        false,
    );
    let out = f.root.path().join("conflict.fcad");
    for change in [trim(&f, 0, 10., 0.), extend(&f, 0, End)] {
        let result = edit(
            &f.path,
            &out,
            &ferritecad_fixtures::edit_request_json(&[change]),
        );
        assert!(!result.status.success());
        let info: serde_json::Value =
            serde_json::from_slice(&result.stdout).expect("error response");
        assert_eq!(
            info["error"]["kind"],
            if solver_available() {
                "constraint"
            } else {
                "unsupported"
            },
            "{info}"
        );
    }
}

#[test]
fn removed_rule_label_matches_inspection_in_document_units() -> TestResult {
    if !native() {
        return Ok(());
    }
    use ferritecad_types::Unit;
    let f = drawing(
        vec![line([0., 0.], [25.4, 0.]), line([30., -1.], [30., 1.])],
        vec![fixed(at(0, End), 25.4, 0.)],
        false,
    );
    let source = f.root.path().join("inches.fcad");
    let mut d = Document::create_with(&source, Unit::Inch, Unit::Degree)?;
    put(
        &mut d,
        f.plane,
        "XY",
        f.doc.object(f.plane)?.expect("plane").payload,
    );
    put(&mut d, f.sketch, "Rail", ObjectPayload::Sketch(f.saved()));
    d.close()?;
    let inspected = response(
        crate::cli()
            .arg("inspect")
            .arg(&source)
            .arg("--json")
            .output()?,
        0,
    );
    let original = &inspected["result"]["sketches"][0]["constraints"][0];
    let out = f.root.path().join("extended.fcad");
    let info = response(
        edit(
            &source,
            &out,
            &ferritecad_fixtures::edit_request_json(&[extend(&f, 0, End)]),
        ),
        0,
    );
    let report = &info["result"]["curve_edits"][0];
    assert_eq!(report["sketch_name"], "Rail");
    let removed = &report["removed_constraints"][0];
    assert_eq!(removed["constraint_id"], original["constraint_id"]);
    assert_eq!(removed["label"], original["label"]);
    assert_eq!(removed["label"], "Fixed Line 1 end at x 1 in, y 0 in");
    Ok(())
}
