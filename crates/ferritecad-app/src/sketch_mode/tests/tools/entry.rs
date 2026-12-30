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
