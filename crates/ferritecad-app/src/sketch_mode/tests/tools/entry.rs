// SPDX-License-Identifier: MIT
use super::*;

fn entry(w: &mut Window, ui: &mut Ui, values: &[&str]) {
    ui.settle(w);
    for (i, s) in values.iter().enumerate() {
        if i != 0 {
            ui.key(w, egui::Key::Tab);
            ui.settle(w);
        }
        ui.frame(w, vec![egui::Event::Text((*s).into())]);
    }
    ui.key(w, egui::Key::Enter);
    ui.wait_for_solve(w);
}

#[test]
fn first_size_fits_and_pins_a_signed_rectangle_until_manual_navigation() {
    if !native() {
        return;
    }
    for manual in [false, true] {
        let dir = tempfile::tempdir().expect("directory");
        let (mut w, mut ui) = new_sketch(&dir);
        let cam = w.input.camera();
        let plane = draft(&w).frame().expect("plane");
        let bottom =
            geometry::point_on_plane(cam, [0., f64::from(cam.height())], plane).expect("bottom");
        assert!((40.0..60.).contains(&bottom.y.abs()), "{bottom:?}");
        if manual {
            w.input.frame(([-2.; 3], [2.; 3])).expect("manual zoom");
        }
        let before = *w.input.camera();
        ui.press(&mut w, "Rectangle", false);
        click(&mut w, point(0.001, -0.002), false);
        entry(&mut w, &mut ui, &["-5 in", "3/2 in"]);
        w.creates.sketch.viewport.look(&mut w.input);
        let d = draft(&w);
        assert_eq!(d.undo.len(), 1, "{}", d.message);
        assert_eq!(
            d.state.curves[0].geometry,
            G::Line {
                start: point(0., 0.),
                end: point(-127., 0.)
            }
        );
        assert_eq!(
            d.state.curves[1].geometry,
            G::Line {
                start: point(-127., 0.),
                end: point(-127., 1.5 * 25.4)
            }
        );
        if ferritecad_eval::solver_available() {
            assert_eq!(
                d.state.report.as_ref().expect("solve").degrees_of_freedom(),
                0
            );
        }
        let cam = w.input.camera();
        assert_eq!(*cam == before, manual);
        if !manual {
            for p in d
                .state
                .curves
                .iter()
                .flat_map(|c| geometry::trace(&c.geometry))
            {
                let [x, y] = geometry::screen(cam, plane, p).expect("visible");
                assert!(
                    x >= 0.
                        && y >= 0.
                        && x <= f64::from(cam.width())
                        && y <= f64::from(cam.height())
                );
            }
        }
    }
}

#[test]
fn first_size_creates_driving_lengths_radii_and_slot_width_in_one_step() {
    if !solver() {
        return;
    }
    for (tool, values) in [
        ("Circle", vec!["1/2 in"]),
        ("Line", vec!["-20"]),
        ("Slot", vec!["-26", "6"]),
        ("3-point arc", vec!["10"]),
        ("Center arc", vec!["12"]),
    ] {
        let dir = tempfile::tempdir().expect("directory");
        let (mut w, mut ui) = new_sketch(&dir);
        ui.press(&mut w, tool, false);
        click(&mut w, point(0., 0.), false);
        if tool.contains("arc") {
            click(&mut w, point(10., 0.), false);
            let pixel = geometry::screen(
                w.input.camera(),
                draft(&w).frame().expect("plane"),
                point(0., 8.),
            )
            .expect("direction");
            w.creates
                .sketch
                .viewport
                .pointer(w.input.camera(), pixel, false, false);
        }
        entry(&mut w, &mut ui, &values);
        let d = draft(&w);
        assert_eq!(d.undo.len(), 1, "{tool} {}", d.message);
        let rules = &d.state.constraints;
        assert!(
            rules.iter().any(|c| matches!(c.rule, R::Fixed { .. })),
            "{tool}"
        );
        let dims: Vec<_> = rules
            .iter()
            .filter_map(draft::dimension)
            .map(|(_, e)| e.value())
            .collect();
        let expected: Vec<_> = values
            .iter()
            .map(|s| {
                crate::quantity::number(s, d.units.length_unit())
                    .expect("length")
                    .abs()
            })
            .collect();
        assert_eq!(dims, expected, "{tool}");
        if tool == "Slot" || tool == "Line" {
            assert!(
                matches!(d.state.curves[0].geometry,G::Line{end,..} if end.x<0.),
                "{tool}"
            );
        }
        w.creates.sketch.viewport.history(true);
        assert_eq!(draft(&w).state, draft::State::default());
    }
}

#[test]
fn first_size_uses_the_cursor_quadrant_without_reversing_the_distance_rule() {
    let mut d = empty();
    d.tool = Tool::Rectangle;
    d.click(point(2., 3.));
    d.enter_sizes(&["40".into(), "30".into()], point(-8., 12.));
    assert_eq!(
        d.state.curves[1].geometry,
        G::Line {
            start: point(-38., 3.),
            end: point(-38., 33.)
        }
    );
}

#[test]
fn first_size_double_click_edits_a_driving_label_in_place() {
    if !solver() {
        return;
    }
    let mut d = empty();
    d.tool = Tool::Circle;
    d.click(point(0., 0.));
    d.enter_sizes(&["6".into(), String::new()], point(6., 0.));
    d.tool = Tool::Select;
    let id = d.state.constraints[0].id;
    let mut editor = Editor {
        draft: Some(d),
        ..Default::default()
    };
    let cam = camera(SketchPlane::world_xy(), Projection::Orthographic);
    let ctx = egui::Context::default();
    let frame = |editor: &mut Editor, events: Vec<egui::Event>| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800., 600.),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                editor.paint(
                    ui.ctx(),
                    &cam,
                    ferritecad_viewport::PixelRect::sized(800, 600),
                )
            },
        );
        out.textures_delta.clear();
    };
    frame(&mut editor, vec![]);
    let [a, b] = editor
        .labels
        .iter()
        .find(|(k, _)| *k == id)
        .expect("radius label")
        .1;
    let pos = egui::pos2(((a[0] + b[0]) / 2.) as f32, ((a[1] + b[1]) / 2.) as f32);
    for _ in 0..2 {
        frame(&mut editor, super::super::widgets::clicks(pos));
    }
    assert!(editor.inline.is_some());
    frame(&mut editor, vec![]);
    frame(&mut editor, vec![egui::Event::Text("8".into())]);
    frame(
        &mut editor,
        vec![egui::Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
    );
    let d = editor.draft.as_ref().expect("draft");
    assert_eq!(d.state.constraints[0].id, id);
    assert_eq!(
        draft::dimension(&d.state.constraints[0])
            .expect("radius")
            .1
            .value(),
        8.,
        "{}",
        d.message
    );
    assert!(editor.inline.is_none());
}

#[test]
fn first_size_box_from_start_page_with_eight_clicks() {
    if !native() {
        return;
    }
    let mut w = Window::new(Drawn::Native, None);
    w.click_new_and_create(&egui::Context::default());
    let mut ui = Ui::new(&mut w);
    // New sketch, rectangle shortcut, origin and Finish.
    start_new(&mut w, &mut ui);
    crate::ribbon::keys::send(&ui.ctx, 'r');
    ui.frame(&mut w, vec![]);
    assert_eq!(draft(&w).tool, Tool::Rectangle);
    click(&mut w, point(0., 0.), false);
    entry(&mut w, &mut ui, &["40", "30"]);
    let request = finish(&mut w, &mut ui);
    parity(&mut w, request);
    // Extrude, height field and Apply.
    extrude(&mut w, &mut ui, "20");
    volume(&w, 24000.);
}

#[test]
fn centered_rectangle_keeps_the_picked_center_and_full_dimensions() {
    for typed in [false, true] {
        let mut d = empty();
        d.tool = Tool::CenterRectangle;
        let center = point(3., -4.);
        d.click(center);
        if typed {
            d.enter_sizes(&["2 in".into(), "20".into()], point(-9., 4.));
        } else {
            d.click(point(-22.4, 6.));
        }
        assert_eq!(d.undo.len(), 1, "{}", d.message);
        let expected = [
            point(28.4, -14.),
            point(-22.4, -14.),
            point(-22.4, 6.),
            point(28.4, 6.),
        ];
        check_corners(&d, expected);
        assert!(d.state.curves[4].construction);
        assert_eq!(d.state.curves[4].geometry, G::Point { at: center });
        if ferritecad_eval::solver_available() {
            assert!(
                d.state
                    .constraints
                    .iter()
                    .any(|c| matches!(c.rule, R::Midpoint { .. }))
            );
            assert_eq!(
                d.state
                    .constraints
                    .iter()
                    .filter_map(draft::dimension)
                    .count(),
                if typed { 2 } else { 0 }
            );
        }
        d.history(true);
        assert_eq!(d.state, draft::State::default());
        d.history(false);
        check_corners(&d, expected);
    }
}

fn check_corners(d: &Draft, expected: [Point2; 4]) {
    for (i, p) in expected.iter().enumerate() {
        let G::Line { start, end } = d.state.curves[i].geometry else {
            panic!("expected a line")
        };
        for (a, b) in [(start, *p), (end, expected[(i + 1) % 4])] {
            assert!(
                (a.x - b.x).hypot(a.y - b.y) < 1e-7,
                "corner {i}: {a:?} vs {b:?}"
            );
        }
    }
}

#[test]
fn three_point_rectangle_projects_the_height_on_either_side_and_refuses_a_line() {
    for sign in [-1., 1.] {
        let mut d = empty();
        d.tool = Tool::ThreePointRectangle;
        let a = point(1., 2.);
        let b = point(4., 6.);
        d.click(a);
        d.click(a);
        assert!(!d.message.is_empty() && d.undo.is_empty());
        d.click(b);
        d.click(point(7., 10.));
        assert!(d.undo.is_empty() && !d.message.is_empty());
        d.click(point(7. - 8. * sign, 10. + 6. * sign));
        assert_eq!(d.undo.len(), 1, "{}", d.message);
        check_corners(
            &d,
            [
                a,
                b,
                point(4. - 8. * sign, 6. + 6. * sign),
                point(1. - 8. * sign, 2. + 6. * sign),
            ],
        );
        if ferritecad_eval::solver_available() {
            assert_eq!(
                d.state
                    .constraints
                    .iter()
                    .filter(|c| matches!(c.rule, R::Perpendicular { .. }))
                    .count(),
                3
            );
        }
        d.click(a);
        d.click(b);
        d.escape();
        assert_eq!(d.undo.len(), 1);
        assert!(d.pending.is_none());
    }
}

#[test]
fn rectangle_methods_accept_typed_sizes_finish_and_extrude() {
    if !native() {
        return;
    }
    for (tool, name) in [
        (Tool::CenterRectangle, "Center rectangle"),
        (Tool::ThreePointRectangle, "3-point rectangle"),
    ] {
        let dir = tempfile::tempdir().expect("folder");
        let (mut w, mut ui) = new_sketch(&dir);
        ui.press(&mut w, name, false);
        assert_eq!(draft(&w).tool, tool);
        click(&mut w, point(0., 0.), false);
        if tool == Tool::ThreePointRectangle {
            click(&mut w, point(12., 16.), false);
        }
        entry(&mut w, &mut ui, &["25", "10"]);
        let d = draft(&w);
        assert_eq!(d.undo.len(), 1, "{tool:?} {}", d.message);
        if ferritecad_eval::solver_available() {
            let dims: Vec<_> = d
                .state
                .constraints
                .iter()
                .filter_map(draft::dimension)
                .map(|(_, e)| e.value())
                .collect();
            assert_eq!(dims, [25., 10.]);
            assert_eq!(
                d.state.report.as_ref().expect("solve").degrees_of_freedom(),
                if tool == Tool::ThreePointRectangle {
                    1
                } else {
                    0
                }
            );
        }
        let request = finish(&mut w, &mut ui);
        parity(&mut w, request);
        extrude(&mut w, &mut ui, "8");
        volume(&w, 2000.);
    }
}

#[test]
fn ellipse_takes_both_sizes_at_the_center_pick_and_finishes_as_one_profile() {
    if !native() {
        return;
    }
    let dir = tempfile::tempdir().expect("directory");
    let (mut w, mut ui) = new_sketch(&dir);
    ui.press(&mut w, "Ellipse", false);
    click(&mut w, point(0., 0.), false);
    entry(&mut w, &mut ui, &["1 in", "1/2 in"]);
    let d = draft(&w);
    assert_eq!(d.undo.len(), 1, "{}", d.message);
    assert!(
        matches!(d.state.curves[0].geometry,G::Ellipse{semi_a,semi_b,..} if (semi_a-25.4).abs()<1e-7 && (semi_b-12.7).abs()<1e-7)
    );
    let request = finish(&mut w, &mut ui);
    parity(&mut w, request);
    extrude(&mut w, &mut ui, "3");
    volume(&w, 3. * std::f64::consts::PI * 25.4 * 12.7);
}

fn press_enter(w: &mut Window, ui: &mut Ui) {
    ui.frame(
        w,
        [false, true, false]
            .map(|pressed| egui::Event::Key {
                key: egui::Key::Enter,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            })
            .into(),
    );
}

fn two_profiles() -> (Window, Ui, ObjectId, ObjectId, tempfile::TempDir) {
    let dir = tempfile::tempdir().expect("folder");
    let (mut w, mut ui) = new_sketch(&dir);
    let first = draft(&w).sketch;
    ui.press(&mut w, "Rectangle", false);
    click(&mut w, point(0., 0.), false);
    entry(&mut w, &mut ui, &["20", "12"]);
    let request = finish(&mut w, &mut ui);
    assert!(apply(&mut w, request));
    assert!(!w.creates.sketch.active());
    start_new(&mut w, &mut ui);
    let second = draft(&w).sketch;
    ui.press(&mut w, "Rectangle", false);
    click(&mut w, point(0., 0.), false);
    entry(&mut w, &mut ui, &["10", "8"]);
    ui.settle(&mut w);
    (w, ui, first, second, dir)
}

#[test]
fn fewer_clicks_finish_uses_the_new_profile_and_enter_checks_the_live_text() {
    if !solver() {
        return;
    }
    let (mut w, mut ui, first, second, _dir) = two_profiles();
    w.tabs.model_navigation(w.sessions.tab()).selected = Some((first, None, None));
    crate::ribbon::keys::send(&ui.ctx, 'e');
    ui.frame(&mut w, vec![]);
    let finish = w.creates.sketch.take_model_request().expect("finish only");
    assert!(apply(&mut w, finish));
    let finished = super::super::window::version(&w);
    ui.settle(&mut w);
    assert!(ui.ctx.text_edit_focused());
    assert!(w.creates.sketch.take_model_request().is_none());
    let field = w.creates.sketch.sweeps.size().expect("distance");
    assert!(
        matches!(field.anchor, crate::size_handles::Anchor::Extrude(id, None, _) if id == second)
    );
    ui.frame(&mut w, vec![egui::Event::Text("4.".into())]);
    press_enter(&mut w, &mut ui);
    assert!(w.creates.sketch.take_model_request().is_none());
    assert_eq!(super::super::window::version(&w), finished);
    ui.type_value(&mut w, "4.", "2+");
    press_enter(&mut w, &mut ui);
    assert!(w.creates.sketch.take_model_request().is_none());
    ui.type_value(&mut w, "2+", "3");
    press_enter(&mut w, &mut ui);
    let request = w.creates.sketch.take_model_request().expect("one Enter");
    assert!(w.creates.sketch.take_model_request().is_none());
    assert!(apply(&mut w, request));
    volume(&w, 240.);
    w.step(true);
    assert_eq!(super::super::window::version(&w), finished);
}

#[test]
fn fewer_clicks_escape_between_finish_and_publication_drops_the_follow_up() {
    if !solver() {
        return;
    }
    let (mut w, mut ui, _, second, _dir) = two_profiles();
    crate::ribbon::keys::send(&ui.ctx, 'e');
    ui.frame(&mut w, vec![]);
    let finish = w.creates.sketch.take_model_request().expect("finish");
    ui.key(&mut w, egui::Key::Escape);
    assert!(apply(&mut w, finish));
    ui.settle(&mut w);
    assert!(!w.creates.sketch.active());
    assert!(
        w.scene
            .edit_source
            .as_ref()
            .expect("source")
            .built_sketches
            .contains(&second)
    );
}

#[test]
fn fewer_clicks_repeat_rechecks_the_current_row_and_escape_beats_a_queued_pick() {
    if !solver() {
        return;
    }
    let (mut w, mut ui, first, second, _dir) = two_profiles();
    let request = finish(&mut w, &mut ui);
    assert!(apply(&mut w, request));
    let select = |w: &mut Window, id| {
        let nav = w.tabs.model_navigation(w.sessions.tab());
        nav.selected = Some((id, None, None));
        nav.picture = false;
    };
    select(&mut w, first);
    ui.press(&mut w, "Extrude…", false);
    ui.settle(&mut w);
    ui.key(&mut w, egui::Key::Escape);
    ui.settle(&mut w);
    select(&mut w, second);
    ui.key(&mut w, egui::Key::Space);
    let number = w.creates.sketch.sweeps.size().expect("repeated extrusion");
    assert!(
        matches!(number.anchor, crate::size_handles::Anchor::Extrude(id, None, _) if id == second)
    );
    ui.settle(&mut w);
    ui.key(&mut w, egui::Key::Escape);
    w.tabs.model_navigation(w.sessions.tab()).selected = None;
    ui.settle(&mut w);
    ui.key(&mut w, egui::Key::Space);
    let target = w.creates.sketch.target.as_mut().expect("ask for input");
    target.drawing(Some(first), ferritecad_ui::Language::English);
    target.drawing(Some(second), ferritecad_ui::Language::English);
    ui.key(&mut w, egui::Key::Escape);
    assert!(!w.creates.sketch.active());
    assert!(w.creates.sketch.take_model_request().is_none());
}
