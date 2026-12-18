// SPDX-License-Identifier: MIT
use ferritecad_sketch_solver::{
    Arc, ArcId, Constraint, ConstraintId, Outcome, PointId, Sketch, SolverError, Unavailable,
    diagnose, is_available, solve,
};

const ARC: ArcId = ArcId(733);
const SIZE: ConstraintId = ConstraintId(19);
const OTHER: ConstraintId = ConstraintId(473);

fn arc() -> Arc {
    Arc {
        arc: ARC,
        center: PointId(29),
        start: PointId(733),
        end: PointId(1),
        radius: 5.,
        start_angle: 0.,
        end_angle: std::f64::consts::FRAC_PI_2,
    }
}

fn sketch() -> Sketch {
    let a = arc();
    let mut s = Sketch::new();
    s.add_point(a.center, 0., 0.)
        .add_point(a.end, 0., 5.)
        .add_point(a.start, 5., 0.)
        .add_arc(a);
    s
}

fn radius(radius: f64) -> Constraint {
    Constraint::ArcRadius { arc: ARC, radius }
}

#[test]
fn intrinsic_arc_rules_leave_five_freedoms_and_radius_removes_one() {
    let mut s = sketch();
    if !is_available() {
        ferritecad_fixtures::native_dependencies(&[(false, "PLANEGCS")]);
        s.add_constraint(SIZE, radius(4.));
        assert!(matches!(
            solve(&s),
            Err(SolverError::Unavailable(Unavailable::NotLinked))
        ));
        return;
    }
    assert_eq!(diagnose(&s).expect("free").degrees_of_freedom(), 5);
    s.add_constraint(SIZE, radius(4.));
    let result = solve(&s).expect("sized");
    let solved = result.solution().expect("solution");
    assert_eq!(solved.degrees_of_freedom(), 4);
    let a = solved.arc(ARC).expect("arc");
    assert!((a.radius - 4.).abs() < 1e-9);
    let c = solved.position(a.center).expect("centre");
    for (id, angle) in [(a.start, a.start_angle), (a.end, a.end_angle)] {
        let p = solved.position(id).expect("end");
        assert!((p.x - c.x - 4. * angle.cos()).abs() < 1e-9);
        assert!((p.y - c.y - 4. * angle.sin()).abs() < 1e-9);
    }
    let mut repeated = s.clone();
    repeated.add_constraint(OTHER, radius(4.));
    let report = diagnose(&repeated).expect("repeated");
    assert_eq!(report.degrees_of_freedom(), 4);
    assert_eq!(report.redundant(), &[OTHER]);
    s.add_constraint(OTHER, radius(6.));
    let result = solve(&s).expect("contradiction");
    assert!(matches!(result, Outcome::Conflicting { constraints, .. }
        if constraints == [SIZE, OTHER]));
}

#[test]
fn arc_identity_and_all_three_point_references_are_checked() {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "PLANEGCS")]) {
        return;
    }
    let mut s = sketch();
    s.add_arc(arc());
    assert!(matches!(solve(&s), Err(SolverError::DuplicateArc(ARC))));
    let mut s = Sketch::new();
    s.add_constraint(SIZE, radius(4.));
    assert!(matches!(
        solve(&s),
        Err(SolverError::UnknownArc {
            constraint: SIZE,
            arc: ARC
        })
    ));
    let a = arc();
    let points = [a.center, a.start, a.end];
    for missing in points {
        let mut s = Sketch::new();
        for point in points {
            if point != missing {
                s.add_point(point, 0., 0.);
            }
        }
        s.add_arc(a);
        assert!(
            matches!(solve(&s), Err(SolverError::UnknownArcPoint { arc: ARC, point })
            if point == missing)
        );
    }
}
