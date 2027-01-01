// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::{
    SketchConstraintRule as R, SketchGeometry as G, SketchPointSelector as S,
};

fn draw(e: &mut Editor, cam: &Camera, p: Point2, click: bool) {
    let at = geometry::screen(cam, SketchPlane::world_xy(), p).expect("pixel");
    e.pointer(cam, at, click, false);
    background::drain(e.draft.as_mut().expect("draft"));
}

fn editor() -> Editor {
    let mut d = empty();
    d.tool = Tool::Line;
    Editor {
        draft: Some(d),
        ..Default::default()
    }
}

#[test]
fn nine_grid_clicks_keep_the_steps_axial_when_a_radius_changes() {
    if !ferritecad_eval::solver_available() {
        return;
    }
    let cam = camera(SketchPlane::world_xy(), Projection::Orthographic);
    let mut e = editor();
    e.snapping.grid = crate::sketch::grid::Snap::Five;
    for (i, (x, y)) in [
        (0., -30.),
        (10., -30.),
        (10., -10.),
        (15., -10.),
        (15., 15.),
        (20., 15.),
        (20., 30.),
        (0., 30.),
        (0., -30.),
    ]
    .into_iter()
    .enumerate()
    {
        let p = point(x + 0.2, y - 0.1);
        draw(&mut e, &cam, p, false);
        if i > 0 {
            assert!(
                e.inference
                    .label(Default::default(), ferritecad_ui::Language::English)
                    .contains(if i % 2 == 1 { "Horizontal" } else { "Vertical" }),
                "{}",
                e.inference
                    .label(Default::default(), ferritecad_ui::Language::English)
            );
        }
        draw(&mut e, &cam, p, true);
        let d = e.draft.as_ref().expect("draft");
        assert_eq!(d.state.curves.len(), i, "{}", d.message);
    }
    let d = e.draft.as_mut().expect("draft");
    assert_eq!(d.undo.len(), 8);
    let report = d.state.report.as_ref().expect("report");
    assert!(report.degrees_of_freedom() <= 2, "{report:?}");
    assert!(report.redundant().is_empty());
    for (i, line) in d.state.curves.iter().enumerate() {
        assert!(
            d.state.constraints.iter().any(|c| match c.rule {
                R::Horizontal { a, b } if i % 2 == 0 => a.curve == line.id && b.curve == line.id,
                R::Vertical { a, b } if i % 2 == 1 => a.curve == line.id && b.curve == line.id,
                _ => false,
            }),
            "side {i}"
        );
    }
    let id = d
        .state
        .constraints
        .iter()
        .find(|c| matches!(c.rule,R::Distance{a,..} if a.curve==d.state.curves[2].id))
        .expect("step")
        .id;
    d.set_value(id, "6");
    background::drain(d);
    assert!(d.message.is_empty(), "{}", d.message);
    let G::Line { start, end } = d.state.curves[3].geometry else {
        panic!("side")
    };
    let G::Line { start: origin, .. } = d.state.curves[0].geometry else {
        panic!("base")
    };
    assert!(
        (start.x - origin.x - 16.).abs() < 1e-7,
        "{start:?} {origin:?}"
    );
    assert!((end.x - start.x).abs() < 1e-7);
    assert!(d.changes().is_ok());
    if ferritecad_occt::is_available() {
        check_shaft(d);
    }
}

#[test]
fn points_picked_during_a_solve_are_placed_in_order_and_escape_drops_them() {
    if !ferritecad_eval::solver_available() {
        return;
    }
    let cam = camera(SketchPlane::world_xy(), Projection::Orthographic);
    // A comb of twenty teeth soon needs a background solve for every click.
    let mut picks = vec![point(-20., -10.)];
    for i in 0..10 {
        let x = -20. + 4. * f64::from(i);
        picks.extend([
            point(x, 10.),
            point(x + 2., 10.),
            point(x + 2., 0.),
            point(x + 4., 0.),
        ]);
    }
    let run = |stop: Option<usize>| {
        let mut e = editor();
        e.snapping.grid = crate::sketch::grid::Snap::One;
        let mut waited = 0;
        for (i, p) in picks.iter().enumerate() {
            let at = geometry::screen(&cam, SketchPlane::world_xy(), *p).expect("pixel");
            e.pointer(&cam, at, true, false);
            waited += usize::from(e.draft.as_ref().expect("draft").busy());
            if stop == Some(i) {
                e.draft.as_mut().expect("draft").escape();
            }
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        while e.draft.as_ref().expect("draft").busy() {
            assert!(std::time::Instant::now() < deadline, "no reply");
            assert!(e.draft.as_mut().expect("draft").poll().is_none());
            e.replay_clicks();
            std::thread::yield_now();
        }
        let d = e.draft.expect("draft");
        assert!(d.message.is_empty(), "{}", d.message);
        (d.state.curves.len(), waited)
    };
    let (curves, waited) = run(None);
    assert!(waited > 1, "the drawing never needed a background solve");
    assert_eq!(curves, picks.len() - 1);
    assert!(run(Some(picks.len() - 1)).0 < curves);
}

// The two remaining freedoms translate the whole drawing. Use the closing
// line as the axis so the check works at any position on the sketch plane.
fn check_shaft(d: &Draft) {
    use ferritecad_kernel::{
        GeometryKernel, PlanarPoint, RevolveAxis, RevolveRequest, RevolveTurn,
    };
    let sketch = Sketch {
        plane: d.planes[d.plane].id,
        curves: d.state.curves.clone(),
        constraints: d.state.constraints.clone(),
    };
    let profile =
        ferritecad_eval::profile_from_sketch(&sketch, d.sketch, d.frame().expect("plane"))
            .and_then(|drawing| drawing.profile)
            .expect("closed shaft");
    let G::Line { start, end } = d.state.curves[7].geometry else {
        panic!("axis")
    };
    let axis = RevolveAxis::Line {
        start: PlanarPoint::new(start.x, start.y).expect("start"),
        end: PlanarPoint::new(end.x, end.y).expect("end"),
    };
    let mut kernel = ferritecad_occt::OcctKernel::new().expect("kernel");
    let request = RevolveRequest::new(profile, axis, RevolveTurn::Full);
    let shape = kernel
        .revolve(&request, &Default::default())
        .expect("shaft")
        .shape;
    let (faces, volume) = kernel.shape_stats(shape).expect("shaft stats");
    kernel.release(shape);
    let expected = std::f64::consts::PI * (100. * 20. + 256. * 25. + 441. * 15.);
    assert_eq!(faces, 7);
    assert!(
        (volume - expected).abs() <= expected * 1e-7,
        "{volume} vs {expected}"
    );
}

#[test]
fn a_grid_length_is_a_round_number_in_the_units_of_the_document() {
    use ferritecad_types::Unit;
    if !ferritecad_eval::solver_available() {
        return;
    }
    let cam = camera(SketchPlane::world_xy(), Projection::Orthographic);
    let dir = tempfile::tempdir().expect("directory");
    for (unit, from, to, length) in [
        // Neither difference is exact in binary.
        (Unit::Millimeter, 10.1, 21.3, "11.2"),
        (Unit::Inch, 1.1, 2.3, "1.2"),
    ] {
        let path = dir.path().join(format!("{unit}.fcad"));
        let doc = ferritecad_document::Document::create_with(path, unit, Unit::Radian);
        let mut e = editor();
        let units = ferritecad_document::SketchUnits::from(doc.expect("document").meta());
        e.draft.as_mut().expect("draft").units = units;
        e.snapping.units = units;
        e.snapping.grid = crate::sketch::grid::Snap::Tenth;
        let at = |x: f64| point(x * unit.per_base_unit(), 12.);
        draw(&mut e, &cam, at(from), true);
        draw(&mut e, &cam, at(to), false);
        let label = e.inference.label(units, ferritecad_ui::Language::English);
        assert!(label.ends_with(&format!("{length} {unit}")), "{label}");
        draw(&mut e, &cam, at(to), true);
        let d = e.draft.as_ref().expect("draft");
        let saved = d.state.constraints.iter().find_map(|c| match &c.rule {
            R::Distance { distance, .. } => Some(crate::quantity::text(distance, unit)),
            _ => None,
        });
        assert_eq!(saved.as_deref(), Some(length), "{unit}");
    }
}

#[test]
fn inference_keeps_the_cued_operand_and_suppresses_automatic_rules() {
    if !ferritecad_eval::solver_available() {
        return;
    }
    let cam = camera(SketchPlane::world_xy(), Projection::Orthographic);
    for (p, word) in [
        (point(0., 5.), "Midpoint"),
        (point(-10., 5.), "Coincident"),
        (point(4., 5.), "Point on curve"),
    ] {
        let mut e = editor();
        let base = line([-10., 5.], [10., 5.]);
        let d = e.draft.as_mut().expect("draft");
        d.tool = Tool::Point;
        d.state.curves.push(base.clone());
        draw(&mut e, &cam, p, false);
        assert_eq!(
            e.inference
                .label(Default::default(), ferritecad_ui::Language::English),
            word
        );
        draw(&mut e, &cam, p, true);
        let d = e.draft.as_ref().expect("draft");
        let rule = &d.state.constraints[0].rule;
        assert!(
            rule.points()
                .contains(&SketchPointRef::new(d.state.curves[1].id, S::At))
        );
        assert!(
            rule.points().iter().any(|p| p.curve == base.id) || rule.curves().contains(&base.id)
        );
    }
    let mut e = editor();
    e.inference.disabled = true;
    for p in [point(1., 2.), point(9., 2.), point(9., 10.)] {
        draw(&mut e, &cam, p, true);
    }
    assert!(
        e.inference
            .label(Default::default(), ferritecad_ui::Language::English)
            .is_empty()
    );
    // The chain keeps its joint and gets nothing else, not even a pinned start.
    let rules = e.draft.expect("draft").state.constraints;
    assert!(
        matches!(rules.as_slice(), [joint] if matches!(joint.rule, R::Coincident { .. })),
        "{rules:?}"
    );
}

#[test]
fn inference_shows_the_neighbour_relation_before_the_click() {
    if !ferritecad_eval::solver_available() {
        return;
    }
    let cam = camera(SketchPlane::world_xy(), Projection::Orthographic);
    for (x, y, word) in [
        (10., 5., "Parallel"),
        (-5., 10., "Perpendicular"),
        (5., -10., "Tangent"),
    ] {
        let mut e = editor();
        let seed = if word == "Tangent" {
            curve(G::Circle {
                center: point(-10., -5.),
                radius: 125f64.sqrt(),
            })
        } else {
            line([-15., -10.], [-5., -5.])
        };
        let d = e.draft.as_mut().expect("draft");
        d.state.curves.push(seed);
        draw(&mut e, &cam, point(0., 0.), true);
        draw(&mut e, &cam, point(x, y), false);
        assert!(
            e.inference
                .label(Default::default(), ferritecad_ui::Language::English)
                .contains(word),
            "{}",
            e.inference
                .label(Default::default(), ferritecad_ui::Language::English)
        );
        draw(&mut e, &cam, point(x, y), true);
        let d = e.draft.as_ref().expect("draft");
        if word == "Tangent" {
            assert!(
                d.state
                    .constraints
                    .iter()
                    .any(|c| matches!(c.rule, R::Perpendicular { .. })),
                "{:?}",
                d.state.constraints
            );
        }
        assert!(
            d.state.constraints.iter().any(|c| matches!(
                (&c.rule, word),
                (R::Parallel { .. }, "Parallel")
                    | (R::Perpendicular { .. }, "Perpendicular")
                    | (R::Tangent(..), "Tangent")
            )),
            "{:?}",
            d.state.constraints
        );
    }
}

#[test]
fn a_line_joining_two_fixed_points_skips_the_redundant_direction() {
    if !ferritecad_eval::solver_available() {
        return;
    }
    let cam = camera(SketchPlane::world_xy(), Projection::Orthographic);
    let mut e = editor();
    let d = e.draft.as_mut().expect("draft");
    let endpoints = [point(2., 3.), point(2., 14.)];
    for at in endpoints {
        let c = curve(G::Point { at });
        d.state.constraints.push(SketchConstraint {
            id: StableEntityId::new(),
            rule: R::Fixed {
                point: SketchPointRef::new(c.id, S::At),
                x: ferritecad_document::Expression::constant(at.x).expect("x"),
                y: ferritecad_document::Expression::constant(at.y).expect("y"),
            },
        });
        d.state.curves.push(c);
    }
    let before = d.state.clone();
    draw(&mut e, &cam, endpoints[0], true);
    draw(&mut e, &cam, endpoints[1], false);
    assert!(
        e.inference
            .label(Default::default(), ferritecad_ui::Language::English)
            .contains("Vertical")
    );
    draw(&mut e, &cam, endpoints[1], true);
    let d = e.draft.as_ref().expect("draft");
    assert_eq!(&d.state.curves[..2], before.curves);
    assert_eq!(d.state.constraints.len(), 4, "{:?}", d.state.constraints);
    assert!(
        d.state.constraints[2..]
            .iter()
            .all(|c| matches!(c.rule, R::Coincident { .. }))
    );
    let report = d.state.report.as_ref().expect("solution");
    assert!(report.redundant().is_empty());
    assert_eq!(report.degrees_of_freedom(), 0);
}
