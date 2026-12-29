// SPDX-License-Identifier: MIT
use super::{solver, support::*};
use ferritecad_document::{
    Expression, Sketch, SketchConstraint, SketchConstraintRule as Rule, SketchCurve,
    SketchGeometry as G, SketchPointRef as P,
    SketchPointSelector::{Center, End, Start},
    SketchTangency,
};
use ferritecad_eval::solve_sketch;
use ferritecad_types::{ObjectId, StableEntityId};
use std::f64::consts::{FRAC_PI_2, PI};

fn fixed(point: P, x: f64, y: f64) -> Rule {
    Rule::Fixed {
        point,
        x: size(x),
        y: size(y),
    }
}

fn size(value: f64) -> Expression {
    Expression::constant(value).expect("finite fixture dimension")
}

fn joint(a: P, b: P) -> Rule {
    Rule::Tangent(SketchTangency::Ends { a, b })
}

fn sketch(curves: Vec<SketchCurve>, rules: Vec<Rule>) -> Sketch {
    Sketch {
        plane: ObjectId::new(),
        curves,
        constraints: rules
            .into_iter()
            .map(|rule| SketchConstraint {
                id: StableEntityId::new(),
                rule,
            })
            .collect(),
    }
}

#[test]
fn the_curve_cannot_fold_back_at_a_joint_or_unfold_a_drawn_cusp() -> TestResult {
    if !solver() {
        return Ok(());
    }
    for (start, end_angle) in [(0., 0.), (20., 0.), (0., -PI), (20., -PI)] {
        let edge = line([start, 0.], [10., 0.]);
        let arc = curve(G::Arc {
            center: point(10., 5.),
            radius: 5.,
            start_angle: -FRAC_PI_2,
            end_angle,
        });
        let a = P::new(edge.id, Start);
        let b = P::new(edge.id, End);
        let rules = vec![
            fixed(a, start, 0.),
            fixed(P::new(arc.id, Center), 10., 5.),
            Rule::Horizontal { a, b },
            joint(b, P::new(arc.id, Start)),
        ];
        let mut s = sketch(vec![edge, arc], rules);
        let solved = solve_sketch(&s, s.plane)?.expect("constrained").0;
        let G::Line { end, .. } = solved.curves[0].geometry else {
            panic!("line")
        };
        assert!((end.x - 10.).abs() < 1e-7 && end.y.abs() < 1e-7);
        // The horizontal tangent must still meet the arc at (10, 0).
        // Moving just the far end across that contact reverses the joint.
        s.constraints[0].rule = fixed(a, 20. - start, 0.);
        let err = solve_sketch(&s, s.plane)
            .expect_err("inverted joint")
            .to_string();
        for label in ["Tangent joint", "Line 1", "Arc 1", "cusp"] {
            assert!(err.contains(label), "{err}");
        }
    }
    Ok(())
}

#[test]
fn two_tangent_arcs_cannot_switch_from_external_to_internal_contact() -> TestResult {
    if !solver() {
        return Ok(());
    }
    let left = curve(G::Arc {
        center: point(0., 0.),
        radius: 5.,
        start_angle: -FRAC_PI_2,
        end_angle: 0.,
    });
    let right = curve(G::Arc {
        center: point(10., 0.),
        radius: 5.,
        start_angle: PI,
        end_angle: FRAC_PI_2,
    });
    let rules = vec![
        fixed(P::new(left.id, Center), 0., 0.),
        fixed(P::new(right.id, Center), 3., 0.),
        Rule::Radius {
            curve: left.id,
            radius: size(5.),
        },
        joint(P::new(left.id, End), P::new(right.id, Start)),
    ];
    // Both possible contact points now have the centres on the same side.
    let s = sketch(vec![left, right], rules);
    let err = solve_sketch(&s, s.plane)
        .expect_err("internal contact")
        .to_string();
    assert!(
        err.contains("Arc 1") && err.contains("Arc 2") && err.contains("cusp"),
        "{err}"
    );
    Ok(())
}

#[test]
fn a_hand_drawn_corner_keeps_its_centre_inside_the_rectangle() -> TestResult {
    if !solver() {
        return Ok(());
    }
    let curves = vec![
        line([0., 0.], [60., 0.]),
        line([60., 0.], [60., 35.]),
        curve(G::Arc {
            center: point(55., 35.),
            radius: 5.,
            start_angle: 0.,
            end_angle: FRAC_PI_2,
        }),
        line([55., 40.], [0., 40.]),
        line([0., 40.], [0., 0.]),
    ];
    let at = |i: usize, end| P::new(curves[i].id, end);
    let mut rules = vec![fixed(at(0, Start), 0., 0.)];
    for i in 0..5 {
        let a = at(i, Start);
        let b = at(i, End);
        let next = at((i + 1) % 5, Start);
        rules.push(if i == 1 || i == 2 {
            joint(b, next)
        } else {
            Rule::Coincident { a: b, b: next }
        });
        match i {
            0 | 3 => rules.push(Rule::Horizontal { a, b }),
            1 | 4 => rules.push(Rule::Vertical { a, b }),
            _ => {}
        }
    }
    for (w, h, r) in [
        (1577.1346490032313, 40., 5.),
        (60., 1853.7994001892928, 5.),
        // A quarter turn outside both sides has the same signed area.
        (1804.9180955061408, 1203.278730337427, 150.40984129217838),
        (0.6, 0.4, 0.05),
    ] {
        let mut dimensions = rules.clone();
        for (i, n) in [(0, w), (4, h)] {
            dimensions.push(Rule::Distance {
                a: at(i, Start),
                b: at(i, End),
                distance: size(n),
            });
        }
        dimensions.push(Rule::Radius {
            curve: curves[2].id,
            radius: size(r),
        });
        let input = sketch(curves.clone(), dimensions);
        let (solved, report) = solve_sketch(&input, input.plane)?.expect("constrained");
        assert_eq!(solved.constraints, input.constraints);
        assert_eq!(report.degrees_of_freedom(), 0);
        assert!(report.redundant().is_empty());
        let G::Arc {
            center,
            start_angle,
            end_angle,
            ..
        } = solved.curves[2].geometry
        else {
            panic!("arc")
        };
        assert!(
            (center.x - (w - r)).abs() < 1e-7 && (center.y - (h - r)).abs() < 1e-7,
            "{center:?}"
        );
        assert!((end_angle - start_angle - FRAC_PI_2).abs() < 1e-7);
        assert_eq!(
            solved,
            solve_sketch(&input, input.plane)?.expect("repeat").0
        );
    }
    Ok(())
}
