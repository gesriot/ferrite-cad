// SPDX-License-Identifier: MIT
use super::constraint_widgets::{click_label, details, press_rule};
use super::widgets::{Ui, text};
use super::window::{apply, click, draft, enter, finish, open, start_new};
use super::*;
use crate::sessions::tests::tabs::{Drawn, Window};
use crate::sketch::drag_tests::sql_facts;
use ferritecad_document::{
    Document, Expression, SketchConstraintRule as R, SketchGeometry as G, SketchPointRef as P,
    SketchPointSelector::{Center, End, Start},
    SketchSegmentRef, SketchTangency as Contact,
};
use ferritecad_kernel::OperationContext;
use std::f64::consts::{FRAC_PI_2, PI};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn solver() -> bool {
    ferritecad_fixtures::native_dependencies(&[
        (ferritecad_occt::is_available(), "OCCT"),
        (ferritecad_eval::solver_available(), "PLANEGCS"),
    ])
}

fn new_sketch(dir: &tempfile::TempDir) -> (Window, Ui) {
    let path = dir.path().join("empty.fcad");
    Document::create(&path)
        .expect("create")
        .close()
        .expect("close");
    let mut w = open(&path, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    start_new(&mut w, &mut ui);
    (w, ui)
}

/// Run the same versioned transaction through the CLI, with the same fresh IDs.
/// Compare every SQL cell (including payload bytes) except the modification time.
pub(crate) fn parity(w: &mut Window, request: EditRequest) {
    let root = tempfile::tempdir().expect("CLI");
    let peer = root.path().join("peer.fcad");
    cli::cli_edit(&request.source, &peer, request.expected, &request.changes);
    assert!(apply(w, request), "{}", w.sessions.status);
    let path = w.sessions.export_path().expect("published");
    assert_eq!(sql_facts(&path), sql_facts(&peer));
}

fn extrude(w: &mut Window, ui: &mut Ui, height: &str) {
    assert_eq!(ui.press(w, "Extrude…", false).tool_refusal, None);
    ui.type_value(w, "10", height);
    ui.press(w, "Apply", true);
    let extrude = w.creates.sketch.sweeps.take_request().expect("height");
    parity(w, extrude);
}

pub(crate) fn volume(w: &Window, expected: f64) {
    let path = w.sessions.export_path().expect("solid");
    let doc = Document::open_read_only(&path).expect("open");
    let body = doc
        .objects()
        .expect("objects")
        .into_iter()
        .find(|o| matches!(o.payload, ObjectPayload::Body(_)))
        .expect("body");
    let mut k = ferritecad_occt::OcctKernel::new().expect("native kernel");
    let built = ferritecad_eval::rebuild_cold(&doc, &mut k, &OperationContext::default())
        .expect("cold rebuild");
    assert!(built.all_built(), "{:?}", built.report());
    let v = k
        .shape_stats(built.shape(body.id).expect("shape"))
        .expect("stats")
        .1;
    built.release_all(&mut k);
    assert!(
        (v - expected).abs() < expected * 1e-7,
        "volume {v} vs {expected}"
    );
}

fn size(value: f64) -> Expression {
    Expression::constant(value).expect("dimension")
}

#[test]
fn rectangle_is_one_step_with_four_joints_and_only_the_requested_dimensions() {
    for typed in [false, true] {
        let mut d = empty();
        d.tool = Tool::Rectangle;
        let first = point(0., 0.);
        d.click(first);
        d.click(point(0., 10.));
        assert_eq!(
            d.message,
            "Choose a rectangle with nonzero width and height."
        );
        assert!(d.undo.is_empty());
        if typed {
            d.sized_rectangle(first, &["0".into(), "30".into()]);
            assert!(d.undo.is_empty());
            d.sized_rectangle(first, &["40".into(), "30".into()]);
        } else {
            d.click(point(-40., 30.));
        }
        assert_eq!(d.undo.len(), 1, "{}", d.message);
        let shown = d.state.clone();
        let width = if typed { 40. } else { -40. };
        let points = [first, point(width, 0.), point(width, 30.), point(0., 30.)];
        assert_eq!(shown.curves.len(), 4);
        let mut rules = vec![];
        for (i, curve) in shown.curves.iter().enumerate() {
            let j = (i + 1) % 4;
            assert_eq!(
                curve.geometry,
                G::Line {
                    start: points[i],
                    end: points[j]
                }
            );
            let (a, b) = (P::new(curve.id, Start), P::new(curve.id, End));
            rules.push(R::Coincident {
                a: b,
                b: P::new(shown.curves[j].id, Start),
            });
            rules.push(if i % 2 == 0 {
                R::Horizontal { a, b }
            } else {
                R::Vertical { a, b }
            });
        }
        if typed {
            for (curve, n) in shown.curves.iter().zip([40., 30.]) {
                rules.push(R::Distance {
                    a: P::new(curve.id, Start),
                    b: P::new(curve.id, End),
                    distance: size(n),
                });
            }
        }
        if !ferritecad_eval::solver_available() {
            rules.clear();
        }
        assert_eq!(
            shown
                .constraints
                .iter()
                .map(|c| c.rule.clone())
                .collect::<Vec<_>>(),
            rules,
            "four corners"
        );
        d.history(true);
        assert_eq!(d.state, draft::State::default());
        d.history(false);
        assert_eq!(d.state, shown);
    }
}

#[test]
fn native_box_one_corner_tab_enter_two_free_coordinates_and_extrude_twenty() {
    if !native() {
        return;
    }
    let root = tempfile::tempdir().expect("box");
    let (mut w, mut ui) = new_sketch(&root);
    ui.press(&mut w, "Rectangle", false);
    click(&mut w, point(-20., -15.), false);
    ui.settle(&mut w);
    ui.frame(&mut w, vec![egui::Event::Text("40".into())]);
    ui.key(&mut w, egui::Key::Tab);
    ui.settle(&mut w);
    ui.frame(&mut w, vec![egui::Event::Text("30".into())]);
    ui.key(&mut w, egui::Key::Enter);
    let d = draft(&w);
    assert_eq!(d.state.curves.len(), 4, "{}", d.message);
    assert_eq!(
        d.state.report.as_ref().map(|r| r.degrees_of_freedom()),
        ferritecad_eval::solver_available().then_some(2)
    );
    if ferritecad_eval::solver_available() {
        assert!(
            text(&ui.settle(&mut w))
                .iter()
                .any(|s| s == "2 degrees of freedom")
        );
    }
    let request = finish(&mut w, &mut ui);
    parity(&mut w, request);
    extrude(&mut w, &mut ui, "20");
    volume(&w, 24000.);
}

#[test]
fn three_point_arc_chooses_the_signed_sweep_through_the_pick() {
    for (y, sweep) in [(1., FRAC_PI_2), (-1., -3. * FRAC_PI_2)] {
        let mut d = empty();
        d.tool = Tool::ThreePointArc;
        d.click(point(1., 0.));
        d.click(point(0., 1.));
        d.click(point(0.5, 0.5));
        assert_eq!(
            d.message,
            "Choose three distinct points that are not on one line."
        );
        assert!(d.undo.is_empty());
        let mid = y * std::f64::consts::FRAC_1_SQRT_2;
        d.click(point(mid, mid));
        let G::Arc {
            start_angle,
            end_angle,
            ..
        } = d.state.curves[0].geometry
        else {
            panic!("arc")
        };
        assert!(
            (end_angle - start_angle - sweep).abs() < 1e-12,
            "sweep {sweep}"
        );
    }
}

#[test]
fn native_clockwise_and_counterclockwise_profiles_have_the_expected_areas() {
    if !native() {
        return;
    }
    for sign in [1., -1.] {
        let root = tempfile::tempdir().expect("arc");
        let (mut w, mut ui) = new_sketch(&root);
        w.creates.sketch.viewport.snapping.grid = crate::sketch::grid::Snap::One;
        ui.press(&mut w, "Line", false);
        click(&mut w, point(-5., 0.), false);
        click(&mut w, point(5., 0.), false);
        ui.press(&mut w, "3-point arc", false);
        for p in [point(5., 0.), point(-5., 0.), point(0., 5. * sign)] {
            click(&mut w, p, false);
        }
        let d = draft(&w);
        let G::Arc {
            start_angle,
            end_angle,
            ..
        } = d.state.curves[1].geometry
        else {
            panic!("arc")
        };
        assert_eq!(end_angle - start_angle, sign * PI);
        assert_eq!(
            d.state.constraints.len(),
            if ferritecad_eval::solver_available() {
                4
            } else {
                0
            }
        );
        let request = finish(&mut w, &mut ui);
        parity(&mut w, request);
        extrude(&mut w, &mut ui, "1");
        volume(&w, PI * 25. / 2.);
    }
}

fn slot(w: &mut Window, ui: &mut Ui) {
    w.creates.sketch.viewport.snapping.grid = crate::sketch::grid::Snap::One;
    ui.press(w, "Line", false);
    // Exercise the manual Horizontal and Distance buttons below.
    w.creates.sketch.viewport.inference.disabled = true;
    for y in [-3., 3.] {
        click(w, point(-10., y), false);
        click(w, point(10., y), false);
        ui.key(w, egui::Key::Escape);
    }
    w.creates.sketch.viewport.inference.disabled = false;
    ui.press(w, "3-point arc", false);
    for p in [point(10., -3.), point(10., 3.), point(13., 0.)] {
        click(w, p, false);
    }
    ui.press(w, "Center arc", false);
    for p in [point(-10., 0.), point(-10., 3.), point(-10., -3.)] {
        click(w, p, false);
    }
    let d = draft(w);
    assert_eq!(d.state.curves.len(), 4, "{}", d.message);
    let end = |i: usize, at| P::new(d.state.curves[i].id, at);
    let hits = [
        (end(0, End), end(2, Start), point(10., -3.)),
        (end(1, End), end(2, End), point(10., 3.)),
        (end(1, Start), end(3, Start), point(-10., 3.)),
        (end(0, Start), end(3, End), point(-10., -3.)),
    ];
    let joints: Vec<_> = d.state.constraints.iter().map(|c| c.rule.clone()).collect();
    assert_eq!(
        joints,
        hits.map(|(a, b, _)| R::Coincident { a, b }),
        "four endpoint snaps"
    );
    ui.press(w, "Select", false);
    for (a, b, at) in hits {
        click(w, at, false);
        click(w, at, true);
        let before = draft(w).state.clone();
        assert!(before.selected.contains(&Selection::Point(a)));
        assert!(before.selected.contains(&Selection::Point(b)));
        ui.press(w, "Tangent", false);
        let d = draft(w);
        assert_eq!(d.state.constraints.len(), 4);
        let joint = d.state.constraints.last().expect("joint");
        let rule = &joint.rule;
        assert!(
            matches!(rule, R::Tangent(Contact::Ends{a:p,b:q}) if
            (*p==a && *q==b)||(*p==b && *q==a)),
            "{}",
            d.message
        );
        let joint_id = joint.id;
        let caption = d.labels().rule(rule);
        assert_eq!(details(ui, w, joint_id), caption);
        ui.press(w, "Undo", true);
        assert_eq!(draft(w).state, before);
        ui.press(w, "Redo", true);
    }
    // Equal radii and the four tangent ends already make the opposite side parallel.
    for label in ["Horizontal", "Distance"] {
        click(w, point(0., -3.), false);
        press_rule(ui, w, label);
    }
    for x in [13., -13.] {
        click(w, point(x, 0.), false);
        press_rule(ui, w, "Radius");
    }
    assert!(
        draft(w)
            .state
            .report
            .as_ref()
            .expect("solve")
            .redundant()
            .is_empty()
    );
}

fn verify_slot(w: &Window, sketch: ObjectId, radius: f64) {
    let path = w.sessions.export_path().expect("slot");
    let doc = Document::open_read_only(&path).expect("open slot");
    let mut k = ferritecad_occt::OcctKernel::new().expect("kernel");
    let cold = ferritecad_eval::rebuild_cold(&doc, &mut k, &OperationContext::default())
        .expect("solve slot");
    let curves: Vec<_> = cold
        .sketch_presentation(sketch)
        .expect("solved sketch")
        .curves()
        .iter()
        .map(|c| SketchCurve {
            projection: None,
            id: c.id(),
            construction: false,
            geometry: c.geometry().clone(),
        })
        .collect();
    cold.release_all(&mut k);
    for line in &curves[..2] {
        let G::Line { start, end } = line.geometry else {
            panic!("side")
        };
        assert!((start.y - end.y).abs() < 1e-7);
        assert!((end.x - start.x - 20.).abs() < 1e-7);
    }
    for (i, (x, y)) in [(2, (0, 1)), (3, (1, 0))] {
        let G::Arc {
            center, radius: r, ..
        } = curves[i].geometry
        else {
            panic!("cap")
        };
        assert!((r - radius).abs() < 1e-7);
        for (at, side) in [(Start, x), (End, y)] {
            let p = rules::position(&curves, P::new(curves[i].id, at)).expect("end");
            let q = rules::position(
                &curves,
                P::new(curves[side].id, if i == 2 { End } else { Start }),
            )
            .expect("side end");
            assert!((p.x - q.x).hypot(p.y - q.y) < 1e-7);
            assert!(
                (p.x - center.x).abs() < 1e-7,
                "vertical radius at horizontal joint"
            );
        }
    }
    volume(w, 3. * (2. * radius * 20. + PI * radius * radius));
}

#[test]
fn native_tangent_slot_and_cli_stay_smooth_at_both_radii() {
    if !solver() {
        return;
    }
    let root = tempfile::tempdir().expect("slot");
    let (mut w, mut ui) = new_sketch(&root);
    slot(&mut w, &mut ui);
    let d = draft(&w);
    let sketch = d.sketch;
    let ids = [d.state.constraints[6].id, d.state.constraints[7].id];
    let drawing = finish(&mut w, &mut ui);
    parity(&mut w, drawing);
    extrude(&mut w, &mut ui, "3");
    verify_slot(&w, sketch, 3.);
    enter(&mut w, sketch, ferritecad_ui::ModelEdit::Sketch);
    for id in ids {
        click_label(&mut w, &mut ui, id);
        ui.replace_dimension_text(&mut w, "4");
        ui.press(&mut w, "Set", false);
        assert_eq!(draft(&w).message, "");
    }
    let resize = finish(&mut w, &mut ui);
    parity(&mut w, resize);
    verify_slot(&w, sketch, 4.);
}

#[test]
fn native_arc_handles_and_new_buttons_match_the_cli() {
    if !solver() {
        return;
    }
    let arc = curve(G::Arc {
        center: point(0., 0.),
        radius: 5.,
        start_angle: 0.,
        end_angle: -FRAC_PI_2,
    });
    let axis = line([-10., 0.], [10., 0.]);
    let top = line([-10., 5.], [10., 5.]);
    let other = curve(G::Point { at: point(0., 5.) });
    let a = P::new(arc.id, Start);
    let b = P::new(arc.id, End);
    let c = P::new(arc.id, Center);
    let p = P::new(other.id, SketchPointSelector::At);
    let segment = SketchSegmentRef::new(P::new(axis.id, Start), P::new(axis.id, End));
    let from = point(5., 0.);
    let to = point(0., -5.);
    let origin = point(0., 0.);
    let rim = geometry::polar(origin, 5., -PI / 4.);
    let line_hit = point(-8., 0.);
    let far = point(0., 5.);
    let contact = R::Tangent(Contact::Curves {
        curve_a: arc.id,
        curve_b: top.id,
    });
    let cases = [
        (
            "Fix",
            "Fixed Arc 1 center at x 0 mm, y 0 mm",
            vec![origin],
            R::Fixed {
                point: c,
                x: size(0.),
                y: size(0.),
            },
        ),
        (
            "Horizontal",
            "Horizontal on Arc 1 start to Arc 1 center",
            vec![from, origin],
            R::Horizontal { a, b: c },
        ),
        (
            "Vertical",
            "Vertical on Arc 1 end to Arc 1 center",
            vec![to, origin],
            R::Vertical { a: b, b: c },
        ),
        (
            "Distance",
            "Distance 5 mm between Arc 1 center and Arc 1 start",
            vec![origin, from],
            R::Distance {
                a: c,
                b: a,
                distance: size(5.),
            },
        ),
        (
            "Coincident",
            "Coincident: Arc 1 end, Point 1",
            vec![to, far],
            R::Coincident { a: b, b: p },
        ),
        (
            "Radius",
            "Radius 5 mm on Arc 1",
            vec![rim],
            R::Radius {
                curve: arc.id,
                radius: size(5.),
            },
        ),
        (
            "Diameter",
            "Radius 6 mm on Arc 1",
            vec![rim],
            R::Radius {
                curve: arc.id,
                radius: size(5.),
            },
        ),
        (
            "Tangent",
            "Tangent: Arc 1 and Line 2",
            vec![rim, point(7., 5.)],
            contact,
        ),
        (
            "Symmetric",
            "Symmetric: Arc 1 end and Point 1 about Line 1",
            vec![to, far, line_hit],
            R::Symmetric {
                a: b,
                b: p,
                axis: segment,
            },
        ),
        (
            "Midpoint",
            "Midpoint: Arc 1 center on Line 1",
            vec![origin, line_hit],
            R::Midpoint { point: c, segment },
        ),
    ];
    let f = fixtures::Drawing::new(vec![arc, axis, top, other], false);
    for (label, description, picks, expected) in cases {
        let mut w = open(&f.path, Drawn::Native);
        enter(&mut w, f.sketch, ferritecad_ui::ModelEdit::Sketch);
        let mut ui = Ui::new(&mut w);
        for (i, pick) in picks.into_iter().enumerate() {
            click(&mut w, pick, i > 0);
        }
        press_rule(&mut ui, &mut w, label);
        let saved = &draft(&w).state.constraints[0];
        assert_eq!(saved.rule, expected, "{label}");
        let id = saved.id;
        if label == "Diameter" {
            ui.replace_dimension_text(&mut w, "12");
            ui.press(&mut w, "Set", false);
            assert_eq!(
                draft(&w).state.constraints[0].rule,
                R::Radius {
                    curve: a.curve,
                    radius: size(6.)
                }
            );
        }
        click_label(&mut w, &mut ui, id);
        assert_eq!(details(&mut ui, &mut w, id), description, "{label}");
        let request = finish(&mut w, &mut ui);
        parity(&mut w, request);
    }
}

#[test]
fn center_arc_crosses_the_seam_projects_the_end_and_cancels_without_history() {
    let mut d = empty();
    d.tool = Tool::CenterArc;
    d.click(point(0., 0.));
    d.click(point(-1., -1.));
    d.escape();
    assert_eq!(d.pending, None);
    assert!(d.undo.is_empty());
    d.click(point(0., 0.));
    d.click(point(0., 0.));
    assert_eq!(d.message, "Choose a different second point.");
    d.click(point(-1., -1.));
    d.click(point(-2., -2.));
    assert_eq!(
        d.message,
        "Choose a nonzero radius and a different end direction."
    );
    assert!(d.undo.is_empty());
    d.click(point(-2., 2.));
    let G::Arc {
        radius,
        start_angle,
        end_angle,
        ..
    } = d.state.curves[0].geometry
    else {
        panic!("center arc")
    };
    assert_eq!(radius, 2_f64.sqrt());
    assert_eq!(end_angle - start_angle, -FRAC_PI_2);
    assert!(d.state.constraints.is_empty());
}
mod trimming;

mod offset;
mod point_line_distance;
mod splines;

mod corners;
mod mirror;
mod projections;

mod entry;
mod lettering;
