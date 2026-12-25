// SPDX-License-Identifier: MIT
use super::{accepted, edit, measurement, response, support::*};
use ferritecad_document::{SketchConstraintRule as Rule, SketchPointSelector::*, *};
use ferritecad_eval::{rebuild_cold, solve_sketch, solver_available};
use ferritecad_kernel::OperationContext;
use ferritecad_occt::OcctKernel;
use ferritecad_types::{StableEntityId, Tolerance};
use std::{
    f64::consts::{FRAC_PI_2, PI, TAU},
    fs,
    path::Path,
};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[
        (ferritecad_occt::is_available(), "OCCT"),
        (solver_available(), "PLANEGCS"),
    ])
}

fn uuid(i: usize) -> String {
    format!("0198f34f-0000-7000-8000-{i:012}")
}

fn id(i: usize) -> StableEntityId {
    uuid(i).parse().expect("stable fixture ID")
}

fn at(i: usize, selector: SketchPointSelector) -> SketchPointRef {
    SketchPointRef::new(id(i), selector)
}

fn mm(n: f64) -> Expression {
    Expression::constant(n).expect("length")
}

fn arc(x: f64, y: f64, radius: f64, start_angle: f64, end_angle: f64) -> SketchCurve {
    curve(SketchGeometry::Arc {
        center: point(x, y),
        radius,
        start_angle,
        end_angle,
    })
}

fn fixed(point: SketchPointRef, x: f64, y: f64) -> Rule {
    Rule::Fixed {
        point,
        x: mm(x),
        y: mm(y),
    }
}

fn join(i: usize, a: SketchPointSelector, j: usize, b: SketchPointSelector) -> Rule {
    Rule::Coincident {
        a: at(i, a),
        b: at(j, b),
    }
}

fn drawing(mut curves: Vec<SketchCurve>, rules: Vec<Rule>, body: bool) -> Drawing {
    for (i, c) in curves.iter_mut().enumerate() {
        c.id = id(i);
    }
    let ids = std::array::from_fn(|i| uuid(100 + i).parse().expect("object ID"));
    let mut f = Drawing::with_ids(curves, body, ids);
    let mut s = f.saved();
    s.constraints = rules
        .into_iter()
        .enumerate()
        .map(|(i, rule)| SketchConstraint {
            id: id(10 + i),
            rule,
        })
        .collect();
    f.doc
        .write(|w| {
            w.put_object(
                f.sketch,
                None,
                0,
                Some("Drawing"),
                &ObjectPayload::Sketch(s),
            )
        })
        .expect("constraints");
    f
}

fn set(f: &Drawing, slot: ExpressionSlot, n: f64) -> EditChange {
    EditChange::SetExpression {
        object: f.sketch,
        slot,
        expression: mm(n),
    }
}

fn measure(
    f: &Drawing,
    path: &Path,
    case: &str,
    expected: f64,
    check: impl FnOnce(&[ferritecad_eval::PresentedCurve]),
) -> Result<String, Box<dyn std::error::Error>> {
    let doc = Document::open_read_only(path)?;
    let mut k = OcctKernel::new()?;
    let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    assert_eq!(
        b.solve_report(f.sketch)
            .expect("solved")
            .degrees_of_freedom(),
        0
    );
    check(b.sketch_presentation(f.sketch).expect("drawing").curves());
    let (_, volume) = k.shape_stats(b.shape(f.feature).expect("solid"))?;
    assert!(
        (volume / expected - 1.).abs() <= 1e-7,
        "{case}: {volume} vs {expected}"
    );
    let line = measurement::row(case, &b, &mut k, f.feature)?;
    b.release_all(&mut k);
    Ok(line)
}

fn slot() -> Drawing {
    let curves = vec![
        arc(20., 0., 3., -FRAC_PI_2, FRAC_PI_2),
        arc(0., 0., 3., 3. * FRAC_PI_2, FRAC_PI_2),
        line([20., 3.], [0., 3.]),
        line([0., -3.], [20., -3.]),
    ];
    let mut rules = vec![
        join(0, End, 2, Start),
        join(2, End, 1, End),
        join(1, Start, 3, Start),
        join(3, End, 0, Start),
        fixed(at(1, Center), 0., 0.),
        Rule::Horizontal {
            a: at(1, Center),
            b: at(0, Center),
        },
        Rule::Distance {
            a: at(1, Center),
            b: at(0, Center),
            distance: mm(20.),
        },
        Rule::Radius {
            curve: id(1),
            radius: mm(3.),
        },
        Rule::Radius {
            curve: id(0),
            radius: mm(3.),
        },
    ];
    for i in [1, 0] {
        for end in [Start, End] {
            rules.push(Rule::Vertical {
                a: at(i, Center),
                b: at(i, end),
            });
        }
    }
    drawing(curves, rules, true)
}

fn cap(sign: f64) -> Drawing {
    let mut curves = rectangle();
    curves[2] = arc(5., 8., 5., 0., sign * PI);
    let rules = vec![
        fixed(at(0, Start), 0., 0.),
        fixed(at(0, End), 10., 0.),
        join(0, End, 1, Start),
        join(1, End, 2, Start),
        join(2, End, 3, Start),
        join(3, End, 0, Start),
        fixed(at(2, Center), 5., 8.),
        Rule::Horizontal {
            a: at(2, Center),
            b: at(2, Start),
        },
        Rule::Horizontal {
            a: at(2, Center),
            b: at(2, End),
        },
        Rule::Radius {
            curve: id(2),
            radius: mm(5.),
        },
    ];
    drawing(curves, rules, true)
}

#[test]
fn slot_and_complementary_caps_keep_their_stored_ends_after_set_expression() -> TestResult {
    if !native() {
        return Ok(());
    }
    use std::fmt::Write;
    let f = slot();
    let mut table = measurement::header();
    let changed = f.root.path().join("resized.fcad");
    accepted(
        &f.path,
        &changed,
        &[
            set(&f, ExpressionSlot::Distance { constraint: id(16) }, 32.),
            set(&f, ExpressionSlot::Radius { constraint: id(17) }, 5.),
            set(&f, ExpressionSlot::Radius { constraint: id(18) }, 5.),
        ],
    );
    for (path, case, l, r) in [(&f.path, "slot", 20., 3.), (&changed, "slot-edit", 32., 5.)] {
        let row = measure(&f, path, case, 3. * (2. * r * l + PI * r * r), |curves| {
            for (i, x, sign) in [(0, l, 1.), (1, 0., -1.)] {
                let SketchGeometry::Arc {
                    center,
                    radius,
                    start_angle,
                    end_angle,
                } = curves[i].geometry()
                else {
                    panic!("slot arc")
                };
                assert!((center.x - x).abs() <= 1e-7 && center.y.abs() <= 1e-7);
                assert!((radius - r).abs() <= 1e-7);
                assert!((end_angle - start_angle - sign * PI).abs() < 1e-9);
            }
            for (i, y, x0, x1) in [(2, r, l, 0.), (3, -r, 0., l)] {
                let SketchGeometry::Line { start, end } = curves[i].geometry() else {
                    panic!("slot side")
                };
                assert!((start.x - x0).abs() <= 1e-7 && (end.x - x1).abs() <= 1e-7);
                assert!((start.y - y).abs() <= 1e-7 && (end.y - y).abs() <= 1e-7);
            }
        })?;
        writeln!(table, "{row}")?;
    }
    for (sign, label) in [(1., "ccw"), (-1., "cw")] {
        let f = cap(sign);
        let changed = f.root.path().join("cap.fcad");
        accepted(
            &f.path,
            &changed,
            &[set(&f, ExpressionSlot::Radius { constraint: id(19) }, 4.)],
        );
        for (path, r) in [(&f.path, 5.), (&changed, 4.)] {
            let expected = 3. * ((5. + r) * 8. + sign * PI * r * r / 2.);
            let row = measure(&f, path, &format!("{label}-{r}"), expected, |curves| {
                let SketchGeometry::Arc {
                    radius,
                    start_angle,
                    end_angle,
                    ..
                } = curves[2].geometry()
                else {
                    panic!("cap arc")
                };
                assert!((radius - r).abs() < 1e-9);
                assert!(start_angle.abs() < 1e-9 && (end_angle - sign * PI).abs() < 1e-9);
            })?;
            writeln!(table, "{row}")?;
        }
    }
    writeln!(table, "{}", splines::tangent_row()?)?;
    writeln!(table, "{}", relations::slot_row()?)?;
    for row in trimming::round_end_rows()? {
        writeln!(table, "{row}")?;
    }
    if let Some(dir) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write as _;
        fs::File::create_new(Path::new(&dir).join("sketch-arcs.tsv"))?
            .write_all(table.as_bytes())?;
    }
    Ok(())
}

fn refuse(sign: f64, nearly_full: bool, target: f64, reason: &str) {
    if !native() {
        return;
    }
    let end = sign * if nearly_full { TAU - 0.1 } else { 0.1 };
    let y = 5. * end.sin();
    let f = drawing(
        vec![
            arc(0., 0., 5., 0., end),
            curve(SketchGeometry::Point { at: point(2., y) }),
        ],
        vec![
            fixed(at(0, Center), 0., 0.),
            Rule::Radius {
                curve: id(0),
                radius: mm(5.),
            },
            Rule::Horizontal {
                a: at(0, Start),
                b: at(0, Center),
            },
            fixed(at(1, At), 2., y),
            Rule::Horizontal {
                a: at(0, End),
                b: at(1, At),
            },
        ],
        false,
    );
    let change = set(&f, ExpressionSlot::FixedY { constraint: id(13) }, target);
    assert_refusal(&f, change, reason);
}

fn assert_refusal(f: &Drawing, change: EditChange, reason: &str) {
    let input = ferritecad_fixtures::edit_request_json(&[change]);
    let result = response(
        edit(&f.path, &f.root.path().join("refused.fcad"), &input),
        2,
    );
    assert_eq!(
        result["error"]["message"],
        format!("constraint problem: Sketch \"Drawing\": Arc 1 {reason}")
    );
}

#[test]
fn a_direction_change_refuses_the_entire_edit() {
    for sign in [1., -1.] {
        refuse(sign, false, -sign * 0.5, "changed sweep direction");
    }
}
#[test]
fn a_vanishing_length_refuses_the_entire_edit() {
    for sign in [1., -1.] {
        refuse(
            sign,
            false,
            0.,
            "collapsed to a length at or below the linear tolerance",
        );
    }
}
#[test]
fn a_full_turn_refuses_the_entire_edit() {
    for sign in [1., -1.] {
        refuse(sign, true, sign * 0.5, "reached or exceeded a full turn");
    }
}

#[test]
fn a_vanishing_radius_refuses_the_entire_edit() {
    if !native() {
        return;
    }
    for sign in [1., -1.] {
        let f = drawing(
            vec![arc(0., 0., 5., 0., sign * PI)],
            vec![Rule::Radius {
                curve: id(0),
                radius: mm(5.),
            }],
            false,
        );
        let change = set(
            &f,
            ExpressionSlot::Radius { constraint: id(10) },
            Tolerance::DEFAULT_LINEAR / 2.,
        );
        assert_refusal(
            &f,
            change,
            "collapsed to a radius at or below the linear tolerance",
        );
    }
}

#[test]
fn the_rebuild_uses_the_documents_linear_tolerance() -> TestResult {
    if !native() {
        return Ok(());
    }
    for (radius, angle, reason) in [(1., PI, "radius"), (2., 0.5, "length")] {
        let f = drawing(
            vec![arc(0., 0., radius, 0., angle)],
            vec![Rule::Radius {
                curve: id(0),
                radius: mm(radius),
            }],
            false,
        );
        let mut k = OcctKernel::new()?;
        assert!(solve_sketch(&f.saved(), f.sketch)?.is_some());
        let context = OperationContext::new(Tolerance::new(1., 1e-12)?);
        let built = rebuild_cold(&f.doc, &mut k, &context)?;
        let report = built.report();
        assert_eq!(report.failed.len(), 1);
        let message = format!(
            "constraint problem: Sketch \"Drawing\": Arc 1 collapsed to a {reason} at or below the linear tolerance"
        );
        assert_eq!(report.failed[0].message, message);
        built.release_all(&mut k);
    }
    Ok(())
}

#[test]
fn old_arcs_keep_their_file_bytes_and_signed_volume() -> TestResult {
    if !super::native() {
        return Ok(());
    }
    for (base, span, linked) in [
        (0., -PI, false),
        (0., PI, false),
        (0., -PI, true),
        (0., PI, true),
        (TAU, PI, true),
        (-TAU, -PI, true),
    ] {
        if linked && !native() {
            continue;
        }
        let mut curves = rectangle();
        curves[2] = arc(5., 8., 5., base, base + span);
        let mut rules = vec![];
        if linked {
            rules.push(Rule::Horizontal {
                a: at(0, Start),
                b: at(0, End),
            });
        }
        let f = drawing(curves, rules, true);
        let path = f.root.path().join("before.fcad");
        let after = f.root.path().join("after.fcad");
        f.doc.snapshot_to(&path)?;
        let bytes = fs::read(&path)?;
        let doc = Document::open(&path)?;
        let mut k = OcctKernel::new()?;
        let b = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
        assert!(b.all_built(), "{:?}", b.report());
        let volume = k.shape_stats(b.shape(f.feature).expect("body"))?.1;
        assert!((volume - 3. * (80. + span * 12.5)).abs() < 1e-7);
        let shown = b.sketch_presentation(f.sketch).expect("drawing").curves();
        assert_eq!(shown[2].geometry(), &f.saved().curves[2].geometry);
        b.release_all(&mut k);
        doc.snapshot_to(&after)?;
        doc.close()?;
        assert_eq!(fs::read(&path)?, bytes);
        assert_eq!(fs::read(&after)?, bytes);
    }
    Ok(())
}

#[test]
fn arcs_and_circles_share_the_solver_availability_rule() -> TestResult {
    if solver_available() {
        return Ok(());
    }
    let mut messages = vec![];
    for curve in [
        arc(0., 0., 5., 0., PI),
        curve(SketchGeometry::Circle {
            center: point(0., 0.),
            radius: 5.,
        }),
    ] {
        let f = drawing(vec![curve], vec![], false);
        let mut s = f.saved();
        assert_eq!(solve_sketch(&s, f.sketch)?, None);
        s.constraints.push(SketchConstraint {
            id: id(10),
            rule: Rule::Radius {
                curve: id(0),
                radius: mm(5.),
            },
        });
        let error = solve_sketch(&s, f.sketch).expect_err("solver required");
        assert_eq!(error.kind(), ferritecad_types::ErrorKind::Unsupported);
        messages.push(error.to_string());
    }
    assert_eq!(messages[0], messages[1]);
    Ok(())
}

#[test]
fn cli_accepts_arc_point_references_across_the_angle_seam() -> TestResult {
    if !native() {
        return Ok(());
    }
    use serde_json::json;
    let f = drawing(
        vec![
            arc(0., 0., 5., TAU + 0.1, TAU - 0.3),
            line([5. * 0.1f64.cos(), 5. * 0.1f64.sin()], [10., 2.]),
            curve(SketchGeometry::Point {
                at: point(1., -0.4),
            }),
        ],
        vec![],
        false,
    );
    let pin = json!({"value":0,"unit":"mm"});
    let rules = [
        json!({"kind":"fixed","point":at(0,Center),"x":pin,"y":pin}),
        json!({"kind":"radius","curve":id(0),"radius":{"value":5,"unit":"mm"}}),
        json!({"kind":"coincident","a":at(0,Start),"b":at(1,Start)}),
        json!({"kind":"fixed","point":at(1,Start),"x":{"value":5.*0.1f64.cos(),"unit":"mm"},
               "y":{"value":5.*0.1f64.sin(),"unit":"mm"}}),
        json!({"kind":"fixed","point":at(2,At),"x":{"value":1,"unit":"mm"},
               "y":{"value":-0.4,"unit":"mm"}}),
        json!({"kind":"horizontal","a":at(0,End),"b":at(2,At)}),
    ];
    let changes: Vec<_> = rules
        .iter()
        .enumerate()
        .map(|(i, rule)| {
            json!({
                "kind":"add_constraint","sketch":f.sketch,"constraint":{"id":id(10+i),"rule":rule}
            })
        })
        .collect();
    let path = f.root.path().join("constrained.fcad");
    let input = json!({"request_version":1,"changes":changes});
    assert_eq!(response(edit(&f.path, &path, &input), 0)["ok"], true);
    let doc = Document::open_read_only(&path)?;
    let ObjectPayload::Sketch(saved) = doc.object(f.sketch)?.expect("sketch").payload else {
        panic!("sketch")
    };
    assert_eq!(saved.curves, f.saved().curves);
    let (solved, _) = solve_sketch(&saved, f.sketch)?.expect("constraints");
    let SketchGeometry::Arc {
        start_angle,
        end_angle,
        ..
    } = solved.curves[0].geometry
    else {
        panic!("arc")
    };
    assert!((start_angle - TAU - 0.1).abs() < 1e-9);
    assert!((end_angle - TAU + 0.08f64.asin()).abs() < 1e-9);
    Ok(())
}

#[path = "relations.rs"]
mod relations;

#[path = "trimming.rs"]
mod trimming;

#[path = "point_line_distance.rs"]
mod point_line_distance;

#[path = "offset.rs"]
mod offset;

#[path = "corners.rs"]
mod corners;
#[path = "splines.rs"]
mod splines;
