// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_eval::{solve_sketch, solver_available};
use ferritecad_types::ObjectId;
use std::f64::consts::{PI, TAU};

#[test]
fn an_apothem_edit_preserves_every_turn_in_a_rotated_polygon() -> TestResult {
    if !ferritecad_fixtures::native_dependencies(&[(solver_available(), "PlaneGCS")]) {
        return Ok(());
    }
    let id = ObjectId::new();
    for sides in 3..=12 {
        let n = f64::from(sides);
        for orientation in [0.1, 0.205, 0.31, 0.45] {
            let phase: f64 = orientation;
            let profile = SketchProfile::polygon(
                point(2., -3.),
                point(2. + 10. * phase.cos(), -3. + 10. * phase.sin()),
                sides,
                true,
            )?;
            let mut s = Sketch {
                plane: id,
                curves: profile.curves,
                constraints: profile.constraints,
            };
            // Neither recognition nor winding may depend on storage order.
            s.constraints.reverse();
            for factor in [0.01, 0.1, 10., 100.] {
                let target = 10. * factor;
                let SketchConstraintRule::PointLineDistance { distance, .. } =
                    &mut s.constraints[0].rule
                else {
                    panic!("one apothem")
                };
                *distance = Expression::constant(target)?;
                let saved = s.clone();
                let (solved, report) = solve_sketch(&s, id)?.expect("constrained");
                assert_eq!(s, saved);
                assert_eq!(solved.constraints, s.constraints);
                assert_eq!(report.degrees_of_freedom(), 3);
                assert!(report.redundant().is_empty());
                let SketchGeometry::Circle { center, .. } =
                    solved.curves.last().expect("circle").geometry
                else {
                    panic!("circumcircle")
                };
                let mut area = 0.;
                for edge in &solved.curves[..usize::from(sides)] {
                    let SketchGeometry::Line { start, end } = edge.geometry else {
                        panic!("edge")
                    };
                    let (x, y) = (start.x - center.x, start.y - center.y);
                    let (u, v) = (end.x - center.x, end.y - center.y);
                    let cross = x * v - y * u;
                    assert!(
                        (cross.atan2(x * u + y * v) - TAU / n).abs() < 1e-6,
                        "{sides}, {phase}, {factor}"
                    );
                    area += 0.5 * cross;
                }
                let expected = n * target * target * (PI / n).tan();
                assert!(
                    (area / expected - 1.).abs() < 1e-7,
                    "{sides}, {phase}, {factor}"
                );
            }
        }
    }
    Ok(())
}

// The regular seed fits the polygon only. The slot needs its own path.
#[test]
fn a_polygon_and_a_slot_in_one_drawing_change_size_together() -> TestResult {
    if !ferritecad_fixtures::native_dependencies(&[(solver_available(), "PlaneGCS")]) {
        return Ok(());
    }
    let id = ObjectId::new();
    for sides in [3, 4, 5, 6, 8] {
        let n = f64::from(sides);
        let slot = SketchProfile::slot(point(20., 0.), point(50., 40.), 12.)?;
        let split = slot.curves.len();
        let polygon = SketchProfile::polygon(point(0., 0.), point(10., 3.), sides, true)?;
        let mut s = Sketch {
            plane: id,
            curves: slot.curves,
            constraints: slot.constraints,
        };
        s.curves.extend(polygon.curves);
        s.constraints.extend(polygon.constraints);
        let circle = s.curves.last().expect("circle").id;
        let apothem = 10_f64.hypot(3.);
        for (factor, width) in [(0.02, 0.5), (0.1, 3.), (8., 0.4), (40., 2.)] {
            let mut t = s.clone();
            for c in &mut t.constraints {
                match &mut c.rule {
                    SketchConstraintRule::PointLineDistance {
                        distance, point, ..
                    } if point.curve == circle => {
                        *distance = Expression::constant(apothem * factor)?;
                    }
                    SketchConstraintRule::Distance { distance, .. }
                    | SketchConstraintRule::PointLineDistance { distance, .. } => {
                        *distance = Expression::constant(distance.value() * factor * width)?;
                    }
                    _ => {}
                }
            }
            let (solved, _) = solve_sketch(&t, id)?.expect("constrained");
            let area: f64 = solved.curves[split..split + usize::from(sides)]
                .iter()
                .map(|c| match c.geometry {
                    SketchGeometry::Line { start, end } => {
                        0.5 * (start.x * end.y - end.x * start.y)
                    }
                    _ => panic!("edge"),
                })
                .sum();
            let expected = n * (apothem * factor).powi(2) * (PI / n).tan();
            assert!((area / expected - 1.).abs() < 1e-7, "{sides}, {factor}");
        }
    }
    Ok(())
}
