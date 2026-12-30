// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::SketchProfile;
use ferritecad_viewport::PixelRect;

fn painted(editor: &mut Editor, camera: &Camera, scale: f32) -> Vec<String> {
    let ctx = egui::Context::default();
    ctx.set_pixels_per_point(scale);
    let mut output = ctx.run_ui(Default::default(), |ui| {
        editor.paint(
            ui.ctx(),
            camera,
            PixelRect::new(0, 0, camera.width(), camera.height()),
        )
    });
    output.textures_delta.clear();
    widgets::text(&output)
}

fn profiles() -> Editor {
    let mut profile = SketchProfile::slot(point(-15., -5.), point(-7., 6.), 5.).expect("slot");
    let other = SketchProfile::polygon(point(10., 0.), point(16., 2.), 6, true).expect("polygon");
    profile.curves.extend(other.curves);
    profile.constraints.extend(other.constraints);
    let mut draft = existing(profile.curves);
    draft.state.constraints = profile.constraints;
    Editor {
        draft: Some(draft),
        ..Default::default()
    }
}

fn view(scale: f32, reach: f32) -> Camera {
    let mut camera = Camera::new();
    camera.resize((450. * scale) as u32, (570. * scale) as u32);
    camera
        .frame(([-reach, -reach, -1.], [reach, reach, 1.]))
        .expect("bounds");
    camera.look_along([0., 0., 1.], [0., 1., 0.]);
    camera
}

#[test]
fn boxes_avoid_curves_and_each_other_and_every_icon_selects_its_rule() {
    for scale in [1., 2.] {
        for reach in [20., 60.] {
            let camera = view(scale, reach);
            let mut editor = profiles();
            let words = painted(&mut editor, &camera, scale);
            assert!(!words.iter().any(|w| w == "Tangent" || w == "Coincident"));
            let draft = editor.draft.as_ref().expect("open");
            let plane = draft.frame().expect("plane");
            assert_eq!(editor.labels.len(), draft.state.constraints.len());
            let mut order = draft.state.constraints.iter().collect::<Vec<_>>();
            order.sort_by_key(|c| draft::dimension(c).is_none());
            for (i, (&(_, [lo, hi]), expected)) in editor.labels.iter().zip(order).enumerate() {
                for &(_, [a, b]) in &editor.labels[..i] {
                    assert!(hi[0] < a[0] || hi[1] < a[1] || lo[0] > b[0] || lo[1] > b[1]);
                }
                let center = [(lo[0] + hi[0]) / 2., (lo[1] + hi[1]) / 2.];
                assert_eq!(
                    geometry::selection(
                        &draft.state,
                        &camera,
                        plane,
                        center,
                        false,
                        &editor.labels
                    ),
                    Some(Selection::Constraint(expected.id))
                );
                for curve in &draft.state.curves {
                    let trace = geometry::projected_curve(&camera, plane, &draft.state, curve);
                    for pair in trace.windows(2) {
                        let [x, y] = pair[0];
                        let [u, v] = pair[1];
                        let steps = (x - u).hypot(y - v).ceil() as usize + 1;
                        for j in 0..=steps {
                            let t = j as f64 / steps as f64;
                            let (x, y) = (x + (u - x) * t, y + (v - y) * t);
                            assert!(x < lo[0] || x > hi[0] || y < lo[1] || y > hi[1]);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn hover_names_the_rule_from_either_end_and_hidden_icons_leave_dimensions() {
    let camera = view(2., 22.);
    let mut editor = profiles();
    let draft = editor.draft.as_ref().expect("open");
    let tangent = &draft.state.constraints[0];
    let [a, b] = tangent.rule.points()[..] else {
        panic!("joint")
    };
    let id = tangent.id;
    editor.cursor = Some(point(0., 0.));
    for hit in [
        Selection::Constraint(id),
        Selection::Curve(a.curve),
        Selection::Curve(b.curve),
    ] {
        editor.hovered = Some(hit);
        let words = painted(&mut editor, &camera, 2.);
        assert!(words.iter().any(|w| w.contains("Tangent")), "{words:?}");
    }
    editor.hide_icons = true;
    editor.hovered = None;
    painted(&mut editor, &camera, 2.);
    assert_eq!(editor.labels.len(), 3);
    assert!(!editor.labels.iter().any(|(key, _)| *key == id));
}

#[test]
fn hiding_icons_keeps_a_redundant_marker_selectable() {
    if !ferritecad_eval::solver_available() {
        return;
    }
    let side = line([-5., 0.], [5., 0.]);
    let rule = SketchConstraintRule::Horizontal {
        a: SketchPointRef::new(side.id, SketchPointSelector::Start),
        b: SketchPointRef::new(side.id, SketchPointSelector::End),
    };
    let mut draft = existing(vec![side]);
    draft.state.constraints = [rule.clone(), rule]
        .map(|rule| SketchConstraint {
            id: ferritecad_types::StableEntityId::new(),
            rule,
        })
        .to_vec();
    let sketch = Sketch {
        plane: draft.planes[0].id,
        curves: draft.state.curves.clone(),
        constraints: draft.state.constraints.clone(),
    };
    let (_, report) = ferritecad_eval::solve_sketch(&sketch, sketch.plane)
        .expect("duplicate")
        .expect("constrained");
    let [id] = report.redundant()[..] else {
        panic!("one duplicate")
    };
    draft.state.report = Some(report);
    let mut editor = Editor {
        hide_icons: true,
        draft: Some(draft),
        ..Default::default()
    };
    painted(&mut editor, &view(1., 15.), 1.);
    assert_eq!(editor.labels.len(), 1);
    assert_eq!(editor.labels[0].0, id);
}

#[test]
fn a_dense_field_of_rules_leaves_the_world_axes_visible() {
    let mut editor = profiles();
    let draft = editor.draft.as_mut().expect("draft");
    let tangent = draft.state.constraints[0].rule.clone();
    for _ in 0..330 {
        draft.state.constraints.push(SketchConstraint {
            id: ferritecad_types::StableEntityId::new(),
            rule: tangent.clone(),
        });
    }
    let count = draft.state.constraints.len();
    let size = egui::vec2(450., 570.);
    let bounds =
        crate::interface_frame::indicator_bounds(egui::Rect::from_min_size(egui::Pos2::ZERO, size))
            .expect("visible");
    for scale in [1., 2.] {
        painted(&mut editor, &view(scale, 50.), scale);
        assert_eq!(editor.labels.len(), count);
        for (_, [a, b]) in &editor.labels {
            let at = |p: &[f64; 2]| egui::pos2(p[0] as f32, p[1] as f32) / scale;
            assert!(!bounds.intersects(egui::Rect::from_min_max(at(a), at(b))));
        }
    }
}

#[test]
fn close_up_only_sizes_of_visible_curves_remain() {
    // The middle of the near side is out of view, the far side entirely.
    let sides = [line([0., 0.], [100., 0.]), line([0., 50.], [100., 50.])];
    let rules = [0, 1].map(|i| SketchConstraint {
        id: ferritecad_types::StableEntityId::new(),
        rule: SketchConstraintRule::Distance {
            a: SketchPointRef::new(sides[i].id, SketchPointSelector::Start),
            b: SketchPointRef::new(sides[i].id, SketchPointSelector::End),
            distance: ferritecad_document::Expression::constant(100.).expect("size"),
        },
    });
    let near = rules[0].id;
    let mut draft = existing(sides.to_vec());
    draft.state.constraints = rules.to_vec();
    let mut editor = Editor {
        draft: Some(draft),
        ..Default::default()
    };
    painted(&mut editor, &view(1., 10.), 1.);
    let shown: Vec<_> = editor.labels.iter().map(|(id, _)| *id).collect();
    assert_eq!(shown, [near]);
}
