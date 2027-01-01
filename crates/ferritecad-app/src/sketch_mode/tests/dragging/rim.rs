// SPDX-License-Identifier: MIT
use super::*;
use crate::sketch::drag_tests::sql_facts;
use ferritecad_document::Document;
use ferritecad_kernel::OperationContext;

fn circle() -> SketchCurve {
    curve(round(10.))
}

fn round(radius: f64) -> SketchGeometry {
    SketchGeometry::Circle {
        center: point(0., 0.),
        radius,
    }
}

#[test]
fn a_saved_circle_resized_on_the_grid_matches_cli_and_cold_rebuild() {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return;
    }
    let saved = circle();
    let id = saved.id;
    let f = fixtures::Drawing::new(vec![saved], true);
    let before = std::fs::read(&f.path).expect("source bytes");
    let mut w = open(&f.path, Drawn::Native);
    let version = window::version(&w);
    enter(&mut w, f.sketch, ModelEdit::Sketch);
    let mut ui = Ui::new(&mut w);
    press(&mut w, point(10., 0.));
    release(&mut w);
    assert_eq!(d(&w).state.selected, [Selection::Curve(id)]);
    if !ferritecad_eval::solver_available() {
        for button in [rules::Button::Radius, rules::Button::Diameter] {
            let state = &d(&w).state;
            assert_eq!(
                button.rule(
                    &state.curves,
                    &state.selected,
                    false,
                    ferritecad_ui::Language::English
                ),
                Err("This build has no sketch solver, so constraints cannot be added.".into())
            );
            ui.press(&mut w, button.label(), false);
            assert_eq!(d(&w).state.curves[0].geometry, round(10.));
            assert!(d(&w).state.constraints.is_empty());
            assert!(d(&w).undo.is_empty());
        }
    }
    ui.press(&mut w, "Auto", false);
    ui.press(&mut w, "1 mm", false);
    let camera = *w.input.camera();
    press(&mut w, point(10., 0.));
    movement(&mut w, point(12.2, 5.1));
    release(&mut w);
    assert_eq!(*w.input.camera(), camera);
    assert_eq!(d(&w).state.curves[0].geometry, round(13.));
    assert_eq!(d(&w).undo.len(), 1);
    ui.press(&mut w, "Undo", true);
    assert_eq!(d(&w).state.curves[0].geometry, round(10.));
    ui.press(&mut w, "Redo", true);
    let changes = [EditChange::SetCurveGeometry {
        sketch: f.sketch,
        curve: id,
        geometry: round(13.),
    }];
    let request = finish(&mut w, &mut ui);
    assert_eq!(request.changes, changes);
    assert_eq!(std::fs::read(&f.path).expect("source bytes"), before);
    let peer = f.root.path().join("cli.fcad");
    cli::cli_edit(&f.path, &peer, version, &changes);
    assert!(apply(&mut w, request));
    let path = w.sessions.export_path().expect("accepted file");
    assert_eq!(sql_facts(&path), sql_facts(&peer));
    let window = Document::open_read_only(&path).expect("window document");
    let cli = Document::open_read_only(&peer).expect("CLI document");
    assert_eq!(
        window.objects().expect("objects"),
        cli.objects().expect("objects")
    );
    assert_eq!(
        window.dependencies().expect("links"),
        cli.dependencies().expect("links")
    );
    let source = w.scene.edit_source.as_ref().expect("accepted catalogue");
    let drawing = w
        .scene
        .sketches
        .presentation(source, f.sketch)
        .expect("drawing");
    for doc in [window, cli] {
        let mut kernel = ferritecad_occt::OcctKernel::new().expect("native kernel");
        let cold = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &OperationContext::default())
            .expect("independent cold rebuild");
        assert!(cold.report().all_built());
        assert_eq!(cold.sketch_presentation(f.sketch), Some(drawing));
        cold.release_all(&mut kernel);
    }
    for format in ["stl", "fbx"] {
        assert_eq!(
            cli::export(&path, format),
            cli::export(&peer, format),
            "{format}"
        );
    }
}

#[test]
fn a_linked_rim_moves_both_radii_and_keeps_the_dimension_editable() {
    if !native() {
        return;
    }
    use ferritecad_document::RadiusSide;
    for (side, gap) in [(RadiusSide::Smaller, -2.), (RadiusSide::Larger, 2.)] {
        let outer = circle();
        let inner = curve(round(10. + gap));
        let joint = Rule::Coincident {
            a: SketchPointRef::new(outer.id, S::Center),
            b: SketchPointRef::new(inner.id, S::Center),
        };
        let difference = Rule::RadiusDifference {
            source: outer.id,
            copy: inner.id,
            side,
            distance: Expression::constant(2.).expect("length"),
        };
        let (_f, mut w, mut ui) =
            fixture(vec![outer, inner], vec![joint, difference], Drawn::Native);
        w.creates.sketch.viewport.snapping.grid = Snap::One;
        press(&mut w, point(-10., 0.));
        movement(&mut w, point(-13., 0.));
        release(&mut w);
        let draft = d(&w);
        assert_eq!(draft.state.constraints.len(), 2);
        assert!(draft.message.is_empty(), "{}", draft.message);
        let radii = |w: &Window| -> Vec<f64> {
            d(w).state
                .curves
                .iter()
                .map(|c| match c.geometry {
                    SketchGeometry::Circle { radius, .. } => radius,
                    _ => panic!("circle"),
                })
                .collect()
        };
        let moved = radii(&w);
        assert!(
            (moved[0] - 13.).abs() < 1e-7 && (moved[1] - 13. - gap).abs() < 1e-7,
            "{moved:?}"
        );
        let id = draft.state.constraints[1].id;
        super::super::constraint_widgets::click_label(&mut w, &mut ui, id);
        ui.replace_dimension_text(&mut w, "3");
        ui.press(&mut w, "Set", false);
        let changed = radii(&w);
        assert!(
            (changed[1] - changed[0] - gap.signum() * 3.).abs() < 1e-7,
            "{changed:?}"
        );
        ui.press(&mut w, "Undo", true);
        assert_eq!(radii(&w), moved);
        let request = finish(&mut w, &mut ui);
        super::super::tools::parity(&mut w, request);
    }
}

#[test]
fn a_rejected_linked_rim_drag_shows_the_conflict_and_keeps_the_drawing() {
    if !native() {
        return;
    }
    let outer = circle();
    let inner = curve(round(8.));
    let difference = Rule::RadiusDifference {
        source: outer.id,
        copy: inner.id,
        side: ferritecad_document::RadiusSide::Smaller,
        distance: Expression::constant(2.).expect("length"),
    };
    let held = Rule::Radius {
        curve: inner.id,
        radius: Expression::constant(8.).expect("length"),
    };
    let (_f, mut w, _) = fixture(vec![outer, inner], vec![difference, held], Drawn::Native);
    let before = d(&w).state.clone();
    press(&mut w, point(-10., 0.));
    movement(&mut w, point(-13., 0.));
    frame(&mut w);
    assert!(d(&w).rejected.is_some(), "{}", d(&w).message);
    assert_eq!(d(&w).state.curves, before.curves);
    assert_eq!(d(&w).state.constraints, before.constraints);
    release(&mut w);
    assert!(d(&w).undo.is_empty());
}

#[test]
fn a_radius_added_to_the_draft_holds_the_rim_without_a_solve_or_history_step() {
    if !native() {
        return;
    }
    let (_f, mut w, mut ui) = fixture(vec![circle()], vec![], Drawn::Native);
    press(&mut w, point(-10., 0.));
    release(&mut w);
    constraint_widgets::press_rule(&mut ui, &mut w, "Radius");
    let before = d(&w).state.clone();
    let steps = d(&w).undo.len();
    reset();
    press(&mut w, point(-10., 0.));
    assert!(w.creates.sketch.viewport.gesturing());
    movement(&mut w, point(-14., -4.));
    release(&mut w);
    assert_eq!(
        d(&w).state.curves,
        before.curves,
        "the dimension holds the radius"
    );
    assert_eq!(d(&w).state, before);
    assert_eq!(d(&w).undo.len(), steps);
    assert_eq!(d(&w).message, "");
    assert_eq!(counts(), (0, 0, 0));
}

#[test]
fn a_fixed_centre_and_its_coincident_line_stay_put_while_the_rim_moves() {
    if !native() {
        return;
    }
    let circle = circle();
    let side = line([0., 0.], [7., 7.]);
    let center = SketchPointRef::new(circle.id, S::Center);
    let fixed = Rule::Fixed {
        point: center,
        x: Expression::constant(0.).expect("x"),
        y: Expression::constant(0.).expect("y"),
    };
    let joint = Rule::Coincident {
        a: center,
        b: SketchPointRef::new(side.id, S::Start),
    };
    let (_f, mut w, _ui) = fixture(
        vec![circle, side.clone()],
        vec![fixed, joint],
        Drawn::Native,
    );
    w.creates.sketch.viewport.snapping.grid = Snap::One;
    reset();
    press(&mut w, point(-10., 0.));
    movement(&mut w, point(-12.2, -5.2));
    release(&mut w);
    assert_eq!(d(&w).state.curves[0].geometry, round(13.));
    assert_eq!(d(&w).state.curves[1], side);
    assert_eq!(d(&w).undo.len(), 1);
    assert_eq!(counts(), (0, 0, 0));
}

#[test]
fn a_line_handle_at_the_circle_rim_owns_the_drag() {
    let side = line([10., 0.], [14., 6.]);
    let (_f, mut w, _ui) = fixture(vec![circle(), side], vec![], Drawn::Mock);
    w.creates.sketch.viewport.snapping.grid = Snap::One;
    press(&mut w, point(10., 0.));
    movement(&mut w, point(13., -4.));
    release(&mut w);
    assert_eq!(
        d(&w).state.curves[1].geometry,
        SketchGeometry::Line {
            start: point(13., -4.),
            end: point(14., 6.)
        },
        "the endpoint owns the press"
    );
    assert_eq!(d(&w).state.curves[0].geometry, round(10.));
}

#[test]
fn a_rim_uses_circle_snaps_and_cancellation_restores_the_press() {
    let dot = curve(SketchGeometry::Point {
        at: point(14.25, 0.),
    });
    let (_f, mut w, mut ui) = fixture(vec![circle(), dot], vec![], Drawn::Mock);
    let before = d(&w).state.clone();
    w.creates.sketch.viewport.snapping.grid = Snap::One;
    w.creates.sketch.viewport.snapping.guides = Mode::Orthogonal;
    for cancel in 0..3 {
        press(&mut w, point(10., 0.));
        movement(&mut w, point(14.3, 0.1));
        frame(&mut w);
        assert_eq!(d(&w).state.curves[0].geometry, round(14.25));
        movement(&mut w, point(0., 0.));
        frame(&mut w);
        assert_eq!(d(&w).state.curves[0].geometry, round(14.25));
        movement(&mut w, point(15.3, 1.1));
        frame(&mut w);
        assert_eq!(d(&w).state.curves[0].geometry, round(15_f64.hypot(1.)));
        assert_eq!(w.creates.sketch.viewport.snapping.held, None);
        match cancel {
            0 => ui.key(&mut w, egui::Key::Escape),
            1 => event(&mut w, E::GestureCancelled),
            _ => {
                movement(&mut w, point(0., 10.));
                release(&mut w);
            }
        }
        assert_eq!(d(&w).state, before);
        assert!(d(&w).undo.is_empty());
    }
}

#[test]
fn a_new_construction_circle_keeps_its_role_and_uses_the_unsnapped_pointer() {
    let (f, mut w, mut ui) = fixture(vec![], vec![], Drawn::Mock);
    w.creates.sketch.viewport.snapping.grid = Snap::Off;
    ui.press(&mut w, "Circle", false);
    window::click(&mut w, point(2., 3.), false);
    window::click(&mut w, point(12., 3.), false);
    ui.press(&mut w, "Select", false);
    press(&mut w, point(12., 3.));
    release(&mut w);
    ui.press(&mut w, "Construction", true);
    let saved = &d(&w).state.curves[0];
    assert!(saved.construction);
    let id = saved.id;
    let SketchGeometry::Circle { center, .. } = saved.geometry else {
        panic!("created circle");
    };
    press(&mut w, point(12., 3.));
    let raw = movement(&mut w, point(-4.3, 13.7));
    release(&mut w);
    let geometry = SketchGeometry::Circle {
        center,
        radius: (raw.x - center.x).hypot(raw.y - center.y),
    };
    assert_eq!(
        finish(&mut w, &mut ui).changes,
        [EditChange::AddCurve {
            sketch: f.sketch,
            curve: SketchCurve {
                projection: None,
                id,
                geometry,
                construction: true
            },
        }]
    );
}
