// SPDX-License-Identifier: MIT
use super::super::dragging;
use super::*;
use crate::sketch_mode::{point_line, rules::Button};
use SketchPointSelector::At;
use ferritecad_document::{ExpressionSlot, LineSide};
use ferritecad_ui::ModelEdit;

#[test]
fn only_zero_suggests_a_geometric_relation() {
    let original = R::PointLineDistance {
        point: P::new(StableEntityId::new(), At),
        line: StableEntityId::new(),
        side: LineSide::Right,
        distance: size(5.),
    };
    let mut rule = original.clone();
    for text in ["", "abc", "  ", "-2", "NaN", "inf"] {
        let error = crate::quantity::Inputs::default()
            .value(text, ferritecad_types::Unit::Millimeter, None)
            .and_then(|e| ferritecad_document::LineLengthMm::new(e.value()))
            .expect_err("invalid length")
            .to_string();
        assert_eq!(
            rules::set_in(
                &mut rule,
                text,
                false,
                &Default::default(),
                ferritecad_ui::Language::English
            ),
            Err(error)
        );
    }
    for text in ["0", " -0.0 ", "0e2"] {
        assert_eq!(
            rules::set_in(
                &mut rule,
                text,
                false,
                &Default::default(),
                ferritecad_ui::Language::English
            ),
            Err(point_line::zero_refusal(ferritecad_ui::Language::English).into())
        );
    }
    assert_eq!(rule, original);
}

#[test]
fn either_pick_order_measures_the_same_infinite_support() {
    use Selection::{Curve, Point};
    let target = line([1., 2.], [4., 6.]);
    let p = curve(G::Point { at: point(11., 7.) });
    let pick = P::new(p.id, At);
    let curves = [target.clone(), p];
    for pair in [
        [Point(pick), Curve(target.id)],
        [Curve(target.id), Point(pick)],
    ] {
        let rule = Button::Distance
            .rule(&curves, &pair, true, ferritecad_ui::Language::English)
            .expect("point and line");
        assert_eq!(
            rule,
            R::PointLineDistance {
                point: pick,
                line: target.id,
                side: LineSide::Right,
                distance: size(5.)
            }
        );
        let span = point_line::span(&curves, &rule).expect("normal");
        assert_eq!(span.foot, point(7., 10.));
        assert_eq!(span.extension, Some(point(4., 6.)));
    }
    let other = line([6., 2.], [6., 2.]);
    let pick = [Point(pick), Curve(other.id)];
    assert!(
        Button::Distance
            .rule(
                &[curves[1].clone(), other],
                &pick,
                true,
                ferritecad_ui::Language::English
            )
            .expect_err("collapsed")
            .contains("nonzero")
    );
    let p = curve(G::Point { at: point(7., 10.) });
    let pick = [Point(P::new(p.id, At)), Curve(target.id)];
    assert_eq!(
        Button::Distance.rule(&[target, p], &pick, true, ferritecad_ui::Language::English),
        Err(point_line::zero_refusal(ferritecad_ui::Language::English).into())
    );
}

#[test]
fn parallel_pair_adds_only_independent_rules_in_a_single_step() {
    if !solver() {
        return;
    }
    for held in [0, 1, 2] {
        let a = line([-8., 0.], [8., 0.]);
        let b = line([9., 4.], [-6., 4.]);
        let pair = [Selection::Curve(a.id), Selection::Curve(b.id)];
        let mut d = existing(vec![a, b]);
        let mut add = |button: Button, selection: &[Selection]| {
            let rule = button
                .rule(
                    &d.state.curves,
                    selection,
                    true,
                    ferritecad_ui::Language::English,
                )
                .expect("rule");
            d.add_rule(rule, button);
        };
        match held {
            1 => add(Button::Parallel, &pair),
            2 => {
                for s in pair {
                    add(Button::Horizontal, &[s]);
                }
            }
            _ => {}
        }
        d.state.selected = pair.to_vec();
        let before = d.state.clone();
        let rule = Button::Distance
            .rule(
                &d.state.curves,
                &pair,
                true,
                ferritecad_ui::Language::English,
            )
            .expect("parallel");
        d.add_rule(rule, Button::Distance);
        assert_eq!(
            d.state.constraints.len(),
            if held == 2 { 3 } else { 2 },
            "{}",
            d.message
        );
        let id = d.state.constraints.last().expect("gap").id;
        d.set_value(id, "6");
        let report = d.state.report.as_ref().expect("solve");
        assert_eq!(report.degrees_of_freedom(), if held == 2 { 5 } else { 6 });
        assert!(report.redundant().is_empty());
        for at in [Start, End] {
            let R::PointLineDistance {
                mut point, line, ..
            } = d.state.constraints.last().expect("dimension").rule
            else {
                panic!("gap")
            };
            point.at = at;
            let span = point_line::span(
                &d.state.curves,
                &R::PointLineDistance {
                    point,
                    line,
                    side: LineSide::Left,
                    distance: size(6.),
                },
            )
            .expect("normal");
            assert!(
                ((span.point.x - span.foot.x).hypot(span.point.y - span.foot.y) - 6.).abs() < 1e-7
            );
        }
        d.history(true);
        d.history(true);
        assert_eq!(d.state, before);
    }
}

#[test]
fn native_dimension_label_edit_drag_delete_and_cold_cli_parity() {
    if !solver() {
        return;
    }
    let a = line([-10., 0.], [10., 0.]);
    let p = curve(G::Point { at: point(2., -6.) });
    let pick = P::new(p.id, At);
    let mut f = fixtures::Drawing::new(vec![a.clone(), p], false);
    let pins = [(Start, -10.), (End, 10.)].map(|(at, x)| EditChange::AddConstraint {
        sketch: f.sketch,
        constraint: SketchConstraint {
            id: StableEntityId::new(),
            rule: R::Fixed {
                point: P::new(a.id, at),
                x: size(x),
                y: size(0.),
            },
        },
    });
    f.doc.write_changes(&pins).expect("fixed line");
    let mut w = open(&f.path, Drawn::Native);
    enter(&mut w, f.sketch, ModelEdit::Sketch);
    let mut ui = Ui::new(&mut w);
    click(&mut w, point(2., -6.), false);
    click(&mut w, point(0., 0.), true);
    press_rule(&mut ui, &mut w, "Distance");
    let c = draft(&w).state.constraints.last().expect("rule").clone();
    assert_eq!(
        c.rule,
        R::PointLineDistance {
            point: pick,
            line: a.id,
            side: LineSide::Right,
            distance: size(6.)
        }
    );
    let request = finish(&mut w, &mut ui);
    parity(&mut w, request);
    enter(&mut w, f.sketch, ModelEdit::Sketch);
    click_label(&mut w, &mut ui, c.id);
    let before = draft(&w).state.clone();
    ui.type_value(&mut w, "6", "0");
    ui.press(&mut w, "Set", false);
    assert_eq!(draft(&w).state, before);
    assert!(draft(&w).message.contains("Collinear"));
    ui.type_value(&mut w, "0", "3");
    ui.press(&mut w, "Set", false);
    let at = |w: &Window| rules::position(&draft(w).state.curves, pick).expect("point");
    assert!((at(&w).y + 3.).abs() < 1e-7);
    ui.press(&mut w, "Undo", true);
    assert_eq!(draft(&w).state, before);
    ui.press(&mut w, "Redo", true);
    let request = finish(&mut w, &mut ui);
    assert!(request.changes.iter().any(|change|matches!(change,EditChange::SetExpression{slot:ExpressionSlot::Distance{constraint},..} if *constraint==c.id)));
    parity(&mut w, request);
    enter(&mut w, f.sketch, ModelEdit::Sketch);
    assert!((at(&w).y + 3.).abs() < 1e-7);
    let before_drag = at(&w);
    dragging::press(&mut w, before_drag);
    dragging::movement(&mut w, point(8., 6.));
    dragging::frame(&mut w);
    dragging::release(&mut w);
    assert!(
        (at(&w).y + 3.).abs() < 1e-7 && at(&w).x > 6.,
        "{:?}",
        at(&w)
    );
    ui.press(&mut w, "Undo", true);
    assert_eq!(at(&w), before_drag);
    let d = w.creates.sketch.viewport.draft.as_mut().expect("sketch");
    d.select(Some(Selection::Curve(a.id)), false);
    d.delete();
    assert!(d.state.constraints.is_empty());
    d.history(true);
    assert_eq!(d.state.constraints.len(), 3);
}
