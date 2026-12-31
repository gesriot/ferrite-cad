// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::SplinePoint;

fn points(w: &Window, periodic: bool) -> &[SplinePoint] {
    let d = draft(w);
    let [c] = d.state.curves.as_slice() else {
        panic!("{}", d.message)
    };
    let G::Spline { points, closed } = &c.geometry else {
        panic!("expected a spline")
    };
    assert_eq!(*closed, periodic);
    points
}

#[test]
fn spline_stroke_rejects_duplicates_and_loops_without_creating_history() {
    let mut d = empty();
    d.tool = Tool::Spline;
    d.click(point(0., 0.));
    d.end_spline(false);
    assert!(!d.message.is_empty());
    d.click(point(0., 0.));
    assert!(d.message.contains("distinct"));
    for p in [point(8., 8.), point(0., 8.), point(8., 0.)] {
        d.click(p);
    }
    d.end_spline(false);
    assert!(!d.message.is_empty());
    assert!(d.undo.is_empty());
    assert!(d.state.curves.is_empty());
    d.history(true);
    d.end_spline(false);
    assert_eq!(d.state.curves.len(), 1, "{}", d.message);
    assert_eq!(d.undo.len(), 1);
    let id = d.state.curves[0].id;
    for tool in [Tool::Trim, Tool::Extend] {
        d.tool = tool;
        assert!(
            d.edit_at(id, point(8., 8.), true)
                .expect_err("unsupported")
                .contains("spline")
        );
    }
    d.tool = Tool::Spline;
    d.click(point(1., 1.));
    d.escape();
    assert!(d.pending.is_none());
    assert_eq!(d.undo.len(), 1);
}

#[test]
fn open_spline_enter_insert_delete_and_history_match_cli() {
    if !native() {
        return;
    }
    let root = tempfile::tempdir().expect("open");
    let (mut w, mut ui) = new_sketch(&root);
    w.creates.sketch.viewport.snapping.grid = crate::sketch::grid::Snap::One;
    ui.settle(&mut w);
    let tool_y = |name| ui.command_rect(name).center().y;
    assert!((tool_y("Spline") - tool_y("Rectangle")).abs() < 3.);
    assert!((tool_y("Point") - tool_y("Offset")).abs() < 3.);
    ui.press(&mut w, "Spline", false);
    for p in [
        point(-10., 0.),
        point(0., 6.),
        point(10., 0.),
        point(12., 1.),
    ] {
        click(&mut w, p, false);
    }
    ui.key(&mut w, egui::Key::Backspace);
    ui.key(&mut w, egui::Key::Enter);
    let initial = points(&w, false).to_vec();
    assert_eq!(initial.len(), 3);
    let id = draft(&w).state.curves[0].id;
    click(&mut w, initial[0].at, false);
    assert!(draft(&w).selected_spline());
    ui.press(&mut w, "Insert after", false);
    assert_eq!(&points(&w, false)[2..], &initial[1..]);
    let inserted = points(&w, false)[1];
    assert!(!initial.iter().any(|p| p.id == inserted.id));
    let undo = |ui: &mut Ui, w: &mut Window| {
        ui.settle(w);
        ui.command_rect("Undo")
    };
    let before = undo(&mut ui, &mut w);
    ui.press(&mut w, "Delete point", false);
    assert_eq!(undo(&mut ui, &mut w), before);
    assert_eq!(points(&w, false), initial);
    ui.press(&mut w, "Undo", true);
    assert_eq!(points(&w, false)[1], inserted);
    ui.press(&mut w, "Redo", true);
    click(&mut w, initial[2].at, false);
    ui.press(&mut w, "Insert before", false);
    assert_eq!(points(&w, false)[3], initial[2]);
    assert_eq!(draft(&w).state.curves[0].id, id);
    let request = finish(&mut w, &mut ui);
    parity(&mut w, request);
}

#[test]
fn spline_closes_at_first_pick_and_extrudes_as_one_side() {
    if !native() {
        return;
    }
    let root = tempfile::tempdir().expect("closed");
    let (mut w, mut ui) = new_sketch(&root);
    w.creates.sketch.viewport.snapping.grid = crate::sketch::grid::Snap::One;
    ui.press(&mut w, "Spline", false);
    for p in [
        point(10., 0.),
        point(0., 10.),
        point(-10., 0.),
        point(0., -10.),
        point(10., 0.),
    ] {
        click(&mut w, p, false);
    }
    let saved = points(&w, true).to_vec();
    assert_eq!(saved.len(), 4);
    ui.press(&mut w, "Undo", true);
    assert!(draft(&w).state.curves.is_empty());
    ui.press(&mut w, "Redo", true);
    assert_eq!(points(&w, true), saved);
    let request = finish(&mut w, &mut ui);
    parity(&mut w, request);
    extrude(&mut w, &mut ui, "5");
    // Integral of x dy on a quadrant, x=10-15t²+5t³, y=15t-5t³.
    volume(&w, 4. * 76.25 * 5.);
}

#[test]
fn spline_point_can_supply_a_rule_operand_but_the_stroke_cannot_be_the_target() {
    use Selection::{Curve, Point};
    use rules::Button;
    let mut d = empty();
    d.tool = Tool::Spline;
    d.click(point(-2., 0.));
    d.click(point(2., 1.));
    d.end_spline(false);
    let first = rules::handles(&d.state.curves[0])[0].0;
    let axis = line([-4., 0.], [4., 0.]);
    let other = P::new(axis.id, Start);
    let on_line = [Point(first), Curve(axis.id)];
    d.state.curves.push(axis);
    let curves = &d.state.curves;
    assert!(
        matches!(Button::PointOnCurve.rule(curves,&on_line,true, ferritecad_ui::Language::English), Ok(R::PointOnCurve { point, .. }) if point==first)
    );
    assert!(
        Button::PointOnCurve
            .rule(
                curves,
                &[Point(other), Curve(first.curve)],
                true,
                ferritecad_ui::Language::English
            )
            .expect_err("spline target")
            .contains("target")
    );
    for pair in [[Point(first), Point(other)], [Point(other), Point(first)]] {
        assert!(
            matches!(Button::Tangent.rule(curves, &pair, true, ferritecad_ui::Language::English),
            Ok(R::Tangent(ferritecad_document::SketchTangency::SplineEnd { spline, neighbour }))
                if spline == first && neighbour == other)
        );
    }
    d.select(Some(Point(first)), false);
    let before = d.state.clone();
    d.delete();
    assert_eq!(d.state, before);
    assert!(d.message.contains("at least two"));
    assert_eq!(d.undo.len(), 1);
}
