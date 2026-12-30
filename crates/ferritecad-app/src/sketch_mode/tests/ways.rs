// SPDX-License-Identifier: MIT
use super::*;
use super::{
    widgets::Ui,
    window::{click, draft, enter, open},
};
use crate::sessions::tests::tabs::Drawn;
use ferritecad_document::{SketchConstraintRule as R, SketchGeometry as G, SketchTangency};

fn check_circle(d: &Draft, x: f64, y: f64, r: f64) {
    let Some(G::Circle { center, radius }) = d.state.curves.last().map(|c| &c.geometry) else {
        panic!("{}", d.message)
    };
    assert!(
        (center.x - x).hypot(center.y - y) < 1e-7 && (radius - r).abs() < 1e-7,
        "{center:?}, {radius}, {}",
        d.message
    );
}

#[test]
fn two_and_three_points_locate_the_same_circle_and_collinear_picks_can_be_retried() {
    for tool in [Tool::Diameter, Tool::ThreeCircle] {
        let mut d = empty();
        d.tool = tool;
        d.click(point(-3., 4.));
        d.click(point(7., 4.));
        if tool == Tool::ThreeCircle {
            d.click(point(9., 4.));
            assert!(d.state.curves.is_empty());
            d.click(point(2., 9.));
        }
        check_circle(&d, 2., 4., 5.);
    }
}

#[test]
fn ellipse_sizes_can_be_entered_as_soon_as_the_center_is_picked() {
    let mut d = empty();
    d.tool = Tool::Ellipse;
    d.click(point(2., 3.));
    d.enter_sizes(&["4".into(), "9".into()], point(2., 7.));
    assert!(
        matches!(d.state.curves.first().map(|c| &c.geometry), Some(G::Ellipse{semi_a,semi_b,angle,trim:None,..}) if (semi_a-4.).abs()<1e-8 && (semi_b-9.).abs()<1e-8 && (angle-std::f64::consts::FRAC_PI_2).abs()<1e-8),
        "{}",
        d.message
    );
    assert_eq!(
        d.state
            .constraints
            .iter()
            .filter(|r| matches!(r.rule, R::Distance { .. }))
            .count(),
        if ferritecad_eval::solver_available() {
            2
        } else {
            0
        }
    );
}

#[test]
fn midpoint_is_a_rule_and_the_centerline_is_construction_geometry() {
    let mut d = empty();
    d.tool = Tool::Axis;
    d.click(point(-2., 1.));
    d.click(point(4., 1.));
    assert!(d.state.curves[0].construction);
    d.tool = Tool::MidLine;
    d.click(point(4., 1.));
    d.click(point(6., 4.));
    if !ferritecad_eval::solver_available() {
        assert!(d.message.contains("solver"));
        return;
    }
    assert!(
        d.state
            .constraints
            .iter()
            .any(|c| matches!(c.rule, R::Midpoint { .. })),
        "{}",
        d.message
    );
    assert!(
        d.state
            .constraints
            .iter()
            .any(|c| matches!(c.rule, R::Coincident { .. }))
    );
    assert!(matches!(d.state.curves[1].geometry,G::Line{start,..} if start==point(2.,-2.)));
}

#[test]
fn tangent_circle_follows_the_picked_side_and_stores_each_contact() {
    if !ferritecad_eval::solver_available() {
        return;
    }
    let circle = |x, y| {
        curve(G::Circle {
            center: point(x, y),
            radius: 3.,
        })
    };
    let h = line([-20., 0.], [20., 0.]);
    let v = line([0., -20.], [0., 20.]);
    for sign in [-1., 1.] {
        let y = 5. * sign;
        let a = point(5., 0.);
        let b = point(0., y);
        let c = point(10., y);
        for (supports, picks) in [
            (vec![h.clone(), v.clone()], [a, b, point(8., 9. * sign)]),
            (
                vec![h.clone(), v.clone(), line([10., -20.], [10., 20.])],
                [a, b, c],
            ),
            (vec![h.clone(), v.clone(), circle(13., y)], [a, b, c]),
            (
                vec![circle(5., 13. * sign), circle(-3., y), circle(13., y)],
                [point(5., 10. * sign), b, c],
            ),
        ] {
            let n = supports.len();
            let mut d = existing(supports);
            d.tool = if n == 2 {
                Tool::TwoTangents
            } else {
                Tool::ThreeTangents
            };
            for (i, p) in picks.into_iter().enumerate() {
                d.contact(d.state.curves.get(i).map(|c| c.id), p);
            }
            assert_eq!(d.state.curves.len(), n + 1, "{}", d.message);
            check_circle(&d, 5., y, 5.);
            assert_eq!(
                d.state
                    .constraints
                    .iter()
                    .filter(|c| matches!(c.rule, R::Tangent(SketchTangency::Curves { .. })))
                    .count(),
                n
            );
        }
    }
}

#[test]
fn ribbon_remembers_the_ellipse_and_space_continues_the_line_chain() {
    let f = fixtures::Drawing::new(vec![], false);
    let mut w = open(&f.path, Drawn::Mock);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Ellipse", false);
    assert_eq!(draft(&w).tool, Tool::Ellipse);
    for p in [point(-10., 5.), point(-6., 5.), point(-10., 8.)] {
        click(&mut w, p, false);
    }
    ui.wait_for_solve(&mut w);
    assert!(matches!(
        draft(&w).state.curves[0].geometry,
        G::Ellipse { .. }
    ));
    ui.press(&mut w, "Line", false);
    let at = ui.command_rect("Ellipse").center();
    ui.frame(&mut w, widgets::clicks(at));
    assert_eq!(draft(&w).tool, Tool::Ellipse);
    ui.press(&mut w, "Line", false);
    click(&mut w, point(1., -5.), false);
    click(&mut w, point(8., -5.), false);
    ui.wait_for_solve(&mut w);
    ui.key(&mut w, egui::Key::Space);
    if !ferritecad_eval::solver_available() {
        assert!(draft(&w).message.contains("solver"));
        return;
    }
    assert_eq!(draft(&w).tool, Tool::TangentArc);
    click(&mut w, point(12., -1.), false);
    ui.wait_for_solve(&mut w);
    ui.key(&mut w, egui::Key::Space);
    assert_eq!(draft(&w).tool, Tool::Line);
    click(&mut w, point(12., 6.), false);
    ui.wait_for_solve(&mut w);
    let d = draft(&w);
    assert_eq!(d.state.curves.len(), 4, "{}", d.message);
    assert!(
        d.state
            .constraints
            .iter()
            .any(|c| matches!(c.rule, R::Tangent(SketchTangency::Ends { .. })))
    );
    assert!(
        d.state
            .constraints
            .iter()
            .any(|c| matches!(c.rule, R::Coincident { .. }))
    );
}

#[test]
fn mirror_offers_the_only_centerline_and_keeps_the_ellipse() {
    let mut axis = line([0., -15.], [0., 15.]);
    axis.construction = true;
    let ellipse = curve(G::Ellipse {
        center: point(8., 0.),
        semi_a: 4.,
        semi_b: 2.,
        angle: 0.,
        trim: None,
    });
    let f = fixtures::Drawing::new(vec![axis, ellipse], false);
    let mut w = open(&f.path, Drawn::Mock);
    enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
    let mut ui = Ui::new(&mut w);
    ui.press(&mut w, "Mirror", false);
    click(&mut w, point(12., 0.), false);
    ui.press(&mut w, "Mirror about centerline", true);
    ui.wait_for_solve(&mut w);
    let d = draft(&w);
    assert_eq!(d.state.curves.len(), 3, "{}", d.message);
    assert!(matches!(d.state.curves[2].geometry,G::Ellipse{center,..} if center==point(-8.,0.)));
}
