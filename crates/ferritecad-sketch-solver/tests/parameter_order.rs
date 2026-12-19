// SPDX-License-Identifier: MIT
//! Changing the heap layout must not move a free arc when its diameter changes.

#[cfg(planegcs_linked)]
mod native {
    use std::f64::consts::FRAC_PI_2;

    use ferritecad_sketch_solver::{Arc, ArcId, Constraint, ConstraintId, PointId, Sketch, solve};

    #[link(name = "parameter_order_test", kind = "static")]
    #[allow(
        unsafe_code,
        reason = "The allocator is linked only to this test executable"
    )]
    unsafe extern "C" {
        fn order_begin(points: usize, arcs: usize, values: usize);
        fn order_end() -> bool;
    }

    #[allow(
        unsafe_code,
        reason = "Scope the C++ allocation order to one synchronous solve"
    )]
    pub(super) fn solution([points, arcs, values]: [usize; 3]) -> Vec<u64> {
        let mut sketch = Sketch::new();
        // The clockwise arc enters the solver with its ends exchanged.
        // Keep the two lines and the point from the original drawing.
        for (i, (x, y)) in [
            (0., 0.),
            (5., 0.),
            (5. * (-FRAC_PI_2).cos(), -5.),
            (-10., 0.),
            (10., 0.),
            (-10., 5.),
            (10., 5.),
            (0., 5.),
        ]
        .into_iter()
        .enumerate()
        {
            sketch.add_point(PointId(i as u64), x, y);
        }
        let arc = ArcId(0);
        sketch.add_arc(Arc {
            arc,
            center: PointId(0),
            start: PointId(2),
            end: PointId(1),
            radius: 5.,
            start_angle: -FRAC_PI_2,
            end_angle: 0.,
        });
        sketch.add_constraint(ConstraintId(1), Constraint::ArcRadius { arc, radius: 6. });

        // SAFETY: the caller supplies a permutation of 0..3. No other solve
        // is active on this thread. Release the unused blocks before asserting.
        unsafe { order_begin(points, arcs, values) };
        let result = solve(&sketch);
        // SAFETY: paired with order_begin on this thread.
        assert!(
            unsafe { order_end() },
            "some allocation ranges were bypassed"
        );
        let outcome = result.expect("solve the free arc");
        let solved = outcome.solution().expect("applied solution");
        assert_eq!(solved.degrees_of_freedom(), 14);
        let arc = solved.arc(arc).expect("arc");
        assert_eq!(solved.positions().len(), 8);
        assert!((arc.radius - 6.).abs() < 1e-9);
        solved
            .positions()
            .iter()
            .flat_map(|p| [p.x, p.y])
            .chain([arc.radius, arc.start_angle, arc.end_angle])
            .map(f64::to_bits)
            .collect()
    }
}

#[test]
fn a_free_arc_keeps_the_same_solution_in_every_allocation_order() {
    if !ferritecad_fixtures::native_dependencies(&[(
        ferritecad_sketch_solver::is_available(),
        "PLANEGCS",
    )]) {
        return;
    }
    #[cfg(planegcs_linked)]
    {
        let expected = native::solution([0, 1, 2]);
        assert!((f64::from_bits(expected[0]) + 0.05869042001815876).abs() < 1e-7);
        assert!((f64::from_bits(expected[1]) - 0.05869042001815876).abs() < 1e-7);
        println!("Free arc solution bits {expected:016x?}");
        for order in [[0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            assert_eq!(
                native::solution(order),
                expected,
                "allocation order {order:?}"
            );
        }
    }
}
