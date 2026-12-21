// SPDX-License-Identifier: MIT
use super::*;
use crate::sketch_mode::tests::window::version;
use ferritecad_ui::ModelEdit;
use std::path::Path;

fn hover(w: &mut Window, p: Point2) -> G {
    let camera = w.input.camera();
    let pixel = geometry::screen(camera, SketchPlane::world_xy(), p).expect("screen");
    let editor = &mut w.creates.sketch.viewport;
    editor.pointer(camera, pixel, false, false);
    editor
        .highlight
        .clone()
        .unwrap_or_else(|| panic!("no highlight: {}", editor.status))
}

fn drawing(path: &Path, id: ObjectId) -> Sketch {
    let doc = Document::open_read_only(path).expect("open");
    let o = doc
        .objects()
        .expect("objects")
        .into_iter()
        .find(|o| o.id == id)
        .expect("sketch");
    let ObjectPayload::Sketch(sketch) = o.payload else {
        panic!("sketch")
    };
    sketch
}

#[test]
fn native_mouse_trims_to_a_half_round_end_with_one_undo_per_cut() {
    if !solver() {
        return;
    }
    let root = tempfile::tempdir().expect("round end");
    let (mut w, mut ui) = new_sketch(&root);
    ui.press(&mut w, "Off", false);
    ui.press(&mut w, "1 mm", false);
    w.input.frame(([-40.; 3], [40.; 3])).expect("frame");
    ui.press(&mut w, "Rectangle", false);
    click(&mut w, point(-30., -10.), false);
    click(&mut w, point(30., 10.), false);
    ui.press(&mut w, "Circle", false);
    click(&mut w, point(30., 0.), false);
    click(&mut w, point(40., 0.), false);
    let before = draft(&w).state.clone();
    assert_eq!(before.curves.len(), 5);
    let sketch = draft(&w).sketch;
    let first = finish(&mut w, &mut ui);
    parity(&mut w, first);
    let saved = version(&w);
    let source = w.sessions.export_path().expect("saved");
    let other = root.path().join("trimmed.fcad");
    let side = point(30., 0.);
    let rim = point(20., 0.);
    cli::cli_edit(
        &source,
        &other,
        saved,
        &[
            EditChange::TrimCurve {
                sketch,
                curve: before.curves[1].id,
                point: side,
            },
            EditChange::TrimCurve {
                sketch,
                curve: before.curves[4].id,
                point: rim,
            },
        ],
    );
    enter(&mut w, sketch, ModelEdit::Sketch);
    ui.press(&mut w, "Trim", false);
    let initial = draft(&w).state.clone();
    assert_eq!(hover(&mut w, side), initial.curves[1].geometry);
    assert_eq!(draft(&w).state, initial);
    click(&mut w, side, false);
    let open = draft(&w).state.clone();
    assert_eq!(open.curves.len(), 4, "{}", draft(&w).message);
    assert_eq!(
        draft(&w).message,
        concat!(
            "Removed: Coincident: Line 1 end, Line 2 start, ",
            "Coincident: Line 2 end, Line 3 start, Vertical on Line 2"
        )
    );
    let frame = ui.paint(
        &mut w.creates.sketch.viewport,
        w.input.camera(),
        w.input.region(),
    );
    assert!(text(&frame).contains(&draft(&w).message));
    let G::Arc {
        center,
        radius,
        start_angle,
        end_angle,
    } = hover(&mut w, rim)
    else {
        panic!("arc")
    };
    assert_eq!(center, side);
    assert_eq!(radius, 10.);
    assert!((end_angle - start_angle - PI).abs() < 1e-10);
    assert!((geometry::polar(center, radius, (start_angle + end_angle) / 2.).x - 20.).abs() < 1e-9);
    click(&mut w, rim, false);
    let cut = draft(&w).state.clone();
    assert!(
        matches!(cut.curves[3].geometry, G::Arc { .. }),
        "{}",
        draft(&w).message
    );
    ui.press(&mut w, "Undo", true);
    assert_eq!(draft(&w).state, open);
    ui.press(&mut w, "Undo", true);
    assert_eq!(draft(&w).state, initial);
    ui.press(&mut w, "Redo", true);
    ui.press(&mut w, "Redo", true);
    assert_eq!(draft(&w).state, cut);
    assert_eq!(version(&w), saved);
    let request = finish(&mut w, &mut ui);
    parity(&mut w, request);
    let result = drawing(&w.sessions.export_path().expect("accepted"), sketch);
    let mut peer = drawing(&other, sketch);
    // Independent trim transactions allocate fresh IDs for the two new joints.
    assert_eq!(peer.constraints.len(), result.constraints.len());
    for (actual, expected) in result.constraints.iter().zip(&mut peer.constraints) {
        if !initial.constraints.iter().any(|c| c.id == expected.id) {
            assert!(matches!(expected.rule, R::Coincident { .. }));
            expected.id = actual.id;
        }
    }
    assert_eq!(result, peer);
    extrude(&mut w, &mut ui, "5");
    volume(&w, (60. * 20. + PI * 50.) * 5.);
}

#[test]
fn native_extend_preview_and_click_stop_at_the_nearest_drawn_guide() {
    if !solver() {
        return;
    }
    let root = tempfile::tempdir().expect("extend");
    let (mut w, mut ui) = new_sketch(&root);
    ui.press(&mut w, "Off", false);
    ui.press(&mut w, "1 mm", false);
    for (a, b) in [
        ((-10., 0.), (0., 0.)),
        ((15., -10.), (15., 10.)),
        ((8., -10.), (8., 10.)),
    ] {
        ui.press(&mut w, "Line", false);
        click(&mut w, point(a.0, a.1), false);
        click(&mut w, point(b.0, b.1), false);
        ui.press(&mut w, "Select", false);
    }
    let sketch = draft(&w).sketch;
    let request = finish(&mut w, &mut ui);
    parity(&mut w, request);
    enter(&mut w, sketch, ModelEdit::Sketch);
    let original = draft(&w).state.clone();
    let subject = original.curves[0].id;
    let guide = original.curves[2].id;
    let other = root.path().join("extend.fcad");
    cli::cli_edit(
        &w.sessions.export_path().expect("saved"),
        &other,
        version(&w),
        &[EditChange::ExtendCurve {
            sketch,
            curve: subject,
            end: End,
        }],
    );
    ui.press(&mut w, "Extend", false);
    let pick = point(-1., 0.);
    assert_eq!(
        hover(&mut w, pick),
        G::Line {
            start: point(0., 0.),
            end: point(8., 0.)
        }
    );
    click(&mut w, pick, false);
    let extended = &draft(&w).state;
    assert_eq!(
        extended.curves[0].geometry,
        G::Line {
            start: point(-10., 0.),
            end: point(8., 0.)
        }
    );
    assert_eq!(extended.constraints.len(), 1);
    assert_eq!(
        extended.constraints[0].rule,
        R::PointOnCurve {
            point: P::new(subject, End),
            curve: guide
        }
    );
    let request = finish(&mut w, &mut ui);
    parity(&mut w, request);
    let actual = drawing(&w.sessions.export_path().expect("accepted"), sketch);
    let mut expected = drawing(&other, sketch);
    expected.constraints[0].id = actual.constraints[0].id;
    assert_eq!(actual, expected);
}

#[test]
fn native_point_on_curve_uses_shift_selection_in_either_order() {
    if !solver() {
        return;
    }
    let root = tempfile::tempdir().expect("point");
    let (mut w, mut ui) = new_sketch(&root);
    ui.press(&mut w, "Line", false);
    click(&mut w, point(-10., 0.), false);
    click(&mut w, point(10., 0.), false);
    ui.press(&mut w, "Point", false);
    click(&mut w, point(0., 6.), false);
    ui.press(&mut w, "Select", false);
    let target = draft(&w).state.curves[0].id;
    let p = P::new(draft(&w).state.curves[1].id, SketchPointSelector::At);
    for reverse in [false, true] {
        let (a, b) = (point(0., 6.), point(0., 0.));
        click(&mut w, if reverse { b } else { a }, false);
        click(&mut w, if reverse { a } else { b }, true);
        press_rule(&mut ui, &mut w, "Point on curve");
        let c = &draft(&w).state.constraints[0];
        assert_eq!(
            c.rule,
            R::PointOnCurve {
                point: p,
                curve: target
            }
        );
        assert_eq!(
            draft(&w).labels().constraint(c.id),
            "Point on curve: Point 1 on Line 1"
        );
        if !reverse {
            ui.press(&mut w, "Undo", true);
        }
    }
    let request = finish(&mut w, &mut ui);
    parity(&mut w, request);
}

#[test]
fn trim_preview_tracks_the_picked_interval_and_rejects_a_crossing_without_a_step() {
    let mut d = existing(vec![
        line([-12., 0.], [12., 0.]),
        line([-6., -5.], [-6., 5.]),
        line([8., -5.], [8., 5.]),
    ]);
    d.tool = Tool::Trim;
    let id = d.state.curves[0].id;
    let original = d.state.clone();
    for (pick, start, end) in [(-9., -12., -6.), (1., -6., 8.), (10., 8., 12.)] {
        assert_eq!(
            d.edit_at(id, point(pick, 0.1), false),
            Ok(Some(G::Line {
                start: point(start, 0.),
                end: point(end, 0.),
            }))
        );
    }
    let reason = "invalid input: pick inside the portion to trim, away from an intersection";
    for click in [false, true] {
        assert_eq!(d.edit_at(id, point(-6., 0.), click), Err(reason.into()));
    }
    assert_eq!(d.state, original);
    assert!(d.undo.is_empty() && d.redo.is_empty());
}

#[test]
fn clockwise_extension_previews_only_the_added_sweep_and_cannot_extend_a_circle() {
    let mut d = existing(vec![
        curve(G::Arc {
            center: point(0., 0.),
            radius: 5.,
            start_angle: FRAC_PI_2,
            end_angle: 0.,
        }),
        line([-8., -5.], [8., -5.]),
        curve(G::Circle {
            center: point(20., 0.),
            radius: 2.,
        }),
    ]);
    d.tool = Tool::Extend;
    let id = d.state.curves[0].id;
    assert_eq!(
        d.edit_at(id, point(5., 0.1), false),
        Ok(Some(G::Arc {
            center: point(0., 0.),
            radius: 5.,
            start_angle: 0.,
            end_angle: -FRAC_PI_2
        }))
    );
    let circle = d.state.curves[2].id;
    assert_eq!(
        d.edit_at(circle, point(22., 0.), true),
        Err("Choose the start or end of a line or arc.".into())
    );
    assert!(d.undo.is_empty());
}
