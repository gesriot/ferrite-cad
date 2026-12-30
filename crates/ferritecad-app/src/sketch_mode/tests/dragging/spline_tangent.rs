// SPDX-License-Identifier: MIT
use super::super::window::click;
use super::*;
use ferritecad_document::{SketchTangency, SplinePoint};
use std::f64::consts::FRAC_PI_2;

fn smooth(w: &Window) {
    let state = &d(w).state;
    let fit = state
        .curves
        .iter()
        .find(|c| matches!(c.geometry, SketchGeometry::Spline { .. }))
        .expect("spline")
        .fit_spline(&state.curves, &state.constraints, 1e-7)
        .expect("fitted stroke");
    let SketchGeometry::Line { start, end } = state.curves[1].geometry else {
        unreachable!()
    };
    let SketchGeometry::Arc {
        center,
        start_angle,
        radius,
        ..
    } = state
        .curves
        .iter()
        .find(|c| matches!(c.geometry, SketchGeometry::Arc { .. }))
        .expect("arc")
        .geometry
    else {
        unreachable!()
    };
    let p = &fit.poles;
    near(p[0], end);
    near(p[p.len() - 1], geometry::polar(center, radius, start_angle));
    for (pair, x, y) in [
        (&p[..2], end.x - start.x, end.y - start.y),
        (&p[p.len() - 2..], start_angle.sin(), -start_angle.cos()),
    ] {
        let u = pair[1].x - pair[0].x;
        let v = pair[1].y - pair[0].y;
        let angle = (x * v - y * u).atan2(x * u + y * v);
        assert!(angle.abs() < 1e-9, "{angle}");
    }
}

#[test]
fn spline_tangent_replaces_snaps_survives_drag_and_releases_a_deleted_line() {
    if !native() {
        return;
    }
    for arc_first in [true, false] {
        check_joint(arc_first);
    }
}

fn check_joint(arc_first: bool) {
    let points = [point(-5., 0.), point(0., 3.), point(5., 0.)].map(|at| SplinePoint {
        id: StableEntityId::new(),
        at,
    });
    let stroke = curve(SketchGeometry::Spline {
        points: points.to_vec(),
        closed: false,
    });
    let side = line([-12., 0.], [-5., 0.]);
    let cap = curve(SketchGeometry::Arc {
        center: point(5., -4.),
        radius: 4.,
        start_angle: FRAC_PI_2,
        end_angle: -FRAC_PI_2,
    });
    let handle = |i: usize| SketchPointRef::new(stroke.id, S::SplinePoint(points[i].id));
    let joints = [
        (handle(0), SketchPointRef::new(side.id, S::End)),
        (handle(2), SketchPointRef::new(cap.id, S::Start)),
    ];
    let rules = joints.map(|(a, b)| Rule::Coincident { a, b }).to_vec();
    let mut curves = vec![stroke, side, cap];
    if arc_first {
        curves.reverse();
    }
    let (_f, mut w, mut ui) = fixture(curves, rules, Drawn::Native);
    w.creates.sketch.viewport.snapping.grid = Snap::Off;
    // A plain snap to the arc is dragged by the spline point as well.
    press(&mut w, point(5., 0.));
    let moved = movement(&mut w, point(6., 1.));
    release(&mut w);
    near(at(&w, joints[1].0), moved);
    near(at(&w, joints[1].1), moved);
    ui.press(&mut w, "Undo", true);
    for (a, b) in joints {
        let pos = at(&w, a);
        click(&mut w, pos, false);
        click(&mut w, pos, true);
        let before = d(&w).state.clone();
        ui.press(&mut w, "Tangent", false);
        assert_eq!(d(&w).state.constraints.len(), 2);
        let joint = Rule::Tangent(SketchTangency::SplineEnd {
            spline: a,
            neighbour: b,
        });
        assert!(
            d(&w).state.constraints.iter().any(|c| c.rule == joint),
            "{}",
            d(&w).message
        );
        ui.press(&mut w, "Undo", true);
        assert_eq!(d(&w).state, before);
        ui.press(&mut w, "Redo", true);
    }
    smooth(&w);
    for (from, to) in [
        (point(-12., 0.), point(-12., -3.)),
        (point(5., 0.), point(6., 1.)),
    ] {
        press(&mut w, from);
        let actual = movement(&mut w, to);
        frame(&mut w);
        smooth(&w);
        release(&mut w);
        smooth(&w);
        let moved = if from.x < 0. {
            SketchPointRef::new(joints[0].1.curve, S::Start)
        } else {
            joints[1].0
        };
        near(at(&w, moved), actual);
        ui.press(&mut w, "Undo", true);
        smooth(&w);
    }
    click(&mut w, point(-9., 0.), false);
    ui.press(&mut w, "Delete", true);
    assert_eq!(d(&w).state.curves.len(), 2);
    assert_eq!(d(&w).state.constraints.len(), 1);
    assert!(
        d(&w).state.constraints[0]
            .rule
            .points()
            .contains(&joints[1].0)
    );
    ui.press(&mut w, "Undo", true);
    smooth(&w);
    let request = finish(&mut w, &mut ui);
    super::super::tools::parity(&mut w, request);
}
