// SPDX-License-Identifier: MIT
use super::*;
use crate::{
    edge_selection::Kind,
    holes::hole_model::{centre, id},
    sessions::tests::tabs::{Drawn, Window},
    sketch_mode::tests::{
        widgets::Ui,
        window::{enter, open},
    },
};
use ferritecad_document::{DatumPlane, Document, EditChange, Expression, Sketch, SolidOperation};
use ferritecad_fixtures::result_sets::{extrusion, rectangle};
use ferritecad_types::{Result, Transform};
use ferritecad_ui::ModelEdit;
use ferritecad_viewport::{RenderSnapshot, Visibility};
use std::path::Path;
use winit::{dpi::PhysicalPosition, event::DeviceId};

fn inclined(path: &Path, length: Unit) -> Result<()> {
    let mut doc = Document::create_with(path, length, Unit::Degree)?;
    let mut line = rectangle(id(5), [5., 10.], [25., 15.])?;
    line.curves.truncate(1);
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(1),
            name: None,
            plane: DatumPlane::Fixed {
                placement: Transform::from_rows([
                    [1., 0., 0., 0.],
                    [0., 0.8, -0.6, 0.],
                    [0., 0.6, 0.8, 0.],
                ])?,
            },
        },
        EditChange::AddSketch {
            object: id(4),
            name: None,
            sketch: rectangle(id(1), [0., 0.], [40., 30.])?,
        },
        EditChange::AddBody {
            object: id(2),
            name: None,
            feature_object: id(3),
            feature_name: None,
            feature: extrusion(id(4), SolidOperation::NewBody, 20.)?,
        },
        EditChange::AddDatumPlane {
            object: id(5),
            name: None,
            plane: DatumPlane::Offset {
                from: id(1),
                distance_mm: Expression::constant(20.)?,
            },
        },
        EditChange::AddSketch {
            object: id(6),
            name: None,
            sketch: Sketch {
                plane: id(5),
                curves: vec![centre(0, 20., 15.)?],
                constraints: vec![],
            },
        },
        EditChange::AddSketch {
            object: id(7),
            name: None,
            sketch: line,
        },
    ])?;
    doc.close()
}

fn paint(w: &mut Window, ui: &Ui, snapshot: &RenderSnapshot) -> Option<(usize, [f32; 3])> {
    let visible = Visibility::new(snapshot);
    let mut shift = None;
    let mut output = ui.ctx.run_ui(Default::default(), |root| {
        crate::interface_frame::prepare(&w.scene, snapshot, |scene| {
            shift = w.creates.sketch.paint_sizes(
                root.ctx(),
                View {
                    camera: w.input.camera(),
                    region: w.input.region(),
                    scene: &scene,
                    input: (snapshot, &visible),
                    preview: Some((snapshot, &visible)),
                    request: ui.preview.as_ref(),
                },
            );
        });
    });
    output.textures_delta.clear();
    shift
}

fn mouse(state: ElementState) -> WindowEvent {
    WindowEvent::MouseInput {
        device_id: DeviceId::dummy(),
        button: MouseButton::Left,
        state,
    }
}

fn move_by(w: &mut Window, a: Arrow, mm: f32) {
    w.input.handle(
        crate::ViewportEvent::PointerMoved {
            x: a.head.x,
            y: a.head.y,
        },
        false,
    );
    assert!(
        w.creates
            .sketch
            .pointer(&mut w.input, &mouse(ElementState::Pressed), true)
    );
    let p = a.head + a.per_mm * mm;
    let event = WindowEvent::CursorMoved {
        device_id: DeviceId::dummy(),
        position: PhysicalPosition::new(f64::from(p.x), f64::from(p.y)),
    };
    assert!(w.creates.sketch.pointer(&mut w.input, &event, false));
    assert_eq!(
        w.creates
            .sketch
            .handles
            .drag
            .as_ref()
            .expect("drag")
            .arrow
            .slot,
        a.slot
    );
}

fn arrow(w: &Window, slot: usize) -> Arrow {
    let arrows = &w.creates.sketch.handles.arrows;
    *arrows
        .iter()
        .find(|a| a.slot == slot)
        .expect("visible size handle")
}

fn inclined_dimension(command: &str, count: usize, reverse: Option<&str>) -> Result<()> {
    if !crate::feature_parity::native() {
        return Ok(());
    }
    for unit in [Unit::Millimeter, Unit::Inch] {
        let dir = tempfile::tempdir().expect("fixture");
        let path = dir.path().join("inclined.fcad");
        inclined(&path, unit)?;
        eprintln!("{command} in {unit}");
        let mut w = open(&path, Drawn::Native);
        let picture = w.picture(&path)?;
        let snapshot = &picture.snapshot;
        let source = w.scene.edit_source.as_ref().expect("source");
        let editor = &mut w.creates.sketch;
        editor.set_model_apply(true);
        match command {
            "Move" => assert!(editor.placement.begin(
                &path,
                source,
                id(2),
                None,
                ferritecad_ui::Language::English
            )),
            "Extrude" => enter(&mut w, id(3), ModelEdit::EditExtrude),
            "Hole" => assert!(editor.holes.begin(
                &path,
                source,
                id(6),
                ferritecad_ui::Language::English
            )),
            "Boss" => assert!(editor.boss.begin(
                &path,
                source,
                id(6),
                ferritecad_ui::Language::English
            )),
            "Rib" => assert!(editor.rib.begin(
                &path,
                source,
                id(7),
                ferritecad_ui::Language::English
            )),
            "Shell" | "Offset" => {
                let face = snapshot.face_of(0, 0).expect("face");
                let picked = Kind::Face.reference(&picture.faces.of(face, snapshot)[0]);
                let action = if command == "Shell" {
                    ModelEdit::Shell
                } else {
                    ModelEdit::MoveFaces
                };
                assert!(
                    editor
                        .shells
                        .begin_selected(&path, source, id(2), Some(picked), action)
                );
                editor
                    .shells
                    .picker()
                    .expect("picker")
                    .index_faces(snapshot, 0, &picture.faces);
            }
            _ => {
                let edge = snapshot.edge_of(0, 0).expect("edge");
                let picked = Kind::Edge.reference(&picture.edges.of(edge, snapshot)[0]);
                if command == "Fillet" {
                    editor.fillets.set_add(true);
                    assert!(
                        editor
                            .fillets
                            .begin_selected(&path, source, id(2), Some(picked))
                    );
                } else {
                    editor.chamfers.set_add(true);
                    assert!(
                        editor
                            .chamfers
                            .begin_selected(&path, source, id(2), Some(picked))
                    );
                }
                editor
                    .picker()
                    .expect("picker")
                    .index_edges(snapshot, 0, &picture.edges);
            }
        }
        let mut ui = Ui::new(&mut w);
        if command == "Hole" {
            ui.press(&mut w, "Blind", false);
        }
        ui.settle(&mut w);
        w.input.resize(1000, 800);
        w.input.handle(
            crate::ViewportEvent::Look(ferritecad_viewport::StandardView::Isometric),
            false,
        );
        w.input.frame(snapshot.bounds().expect("body"))?;
        let camera = *w.input.camera();
        for slot in 0..count {
            let initial = ui.preview.clone();
            if command == "Move" {
                let ready = Arc::new(initial.clone().expect("Move preview"));
                w.creates
                    .sketch
                    .bind_handles(Some(&picture.catalogue), &Feedback::Ready(ready));
            }
            paint(&mut w, &ui, snapshot);
            let a = arrow(&w, slot);
            let f = w.creates.sketch.field(slot).expect("field");
            assert_eq!(f.unit, unit);
            let old = f.text.clone();
            let start = f.number().expect("numeric");
            move_by(&mut w, a, 4.);
            ui.settle(&mut w);
            let number = w
                .creates
                .sketch
                .field(slot)
                .expect("live")
                .number()
                .expect("number");
            assert!((number - start - 4.).abs() < 1.5, "{start} to {number}");
            if command == "Move" {
                let (_, delta) = paint(&mut w, &ui, snapshot).expect("translation");
                assert!((f64::from(delta[slot]) + start - number).abs() < 1e-5);
            } else {
                assert!(
                    ui.preview.is_some() && ui.preview != initial,
                    "missing changed preview"
                );
            }
            ui.key(&mut w, egui::Key::Escape);
            ui.settle(&mut w);
            assert!(!w.creates.sketch.gesturing());
            assert_eq!(w.creates.sketch.field(slot).expect("still open").text, &old);
            if let Some(button) = reverse.filter(|_| slot + 1 == count) {
                ui.press(&mut w, button, false);
                ui.settle(&mut w);
                paint(&mut w, &ui, snapshot);
                assert!(arrow(&w, slot).per_mm.dot(a.per_mm) < 0.);
            }
            if command == "Fillet" {
                move_by(&mut w, a, 100.);
                assert!(crate::sessions::preview::tests::compute(&mut w, &mut ui).is_none());
                ui.key(&mut w, egui::Key::Escape);
                assert_eq!(w.creates.sketch.field(slot).expect("still open").text, &old);
            }
            paint(&mut w, &ui, snapshot);
            let a = arrow(&w, slot);
            move_by(&mut w, a, 3.);
            ui.settle(&mut w);
            assert!(
                w.creates
                    .sketch
                    .pointer(&mut w.input, &mouse(ElementState::Released), false)
            );
            ui.settle(&mut w);
            let editor = &mut w.creates.sketch;
            assert!(!editor.gesturing());
            assert!(editor.take_model_request().is_none());
            assert!(editor.fillets.take_add_request().is_none());
            assert!(editor.chamfers.take_add_request().is_none());
            assert_ne!(editor.field(slot).expect("still open").text, &old);
            assert_eq!(camera, *w.input.camera());
            assert!(!w.sessions.dirty());
        }
        *w.creates.sketch.field(0).expect("field").text = "pitch * 2".into();
        paint(&mut w, &ui, snapshot);
        assert!(!w.creates.sketch.handles.arrows.iter().any(|a| a.slot == 0));
        assert_eq!(
            w.creates.sketch.field(0).expect("formula").text,
            "pitch * 2"
        );
    }
    Ok(())
}

#[test]
fn steps_follow_zoom_and_display_units() {
    assert_eq!(step(4.), 1.);
    assert_eq!(step(80.), 0.05);
    assert_eq!(step(4. * Unit::Inch.per_base_unit()), 0.05);
}

#[test]
fn stored_quotients_keep_their_expression() -> Result<()> {
    let saved = Expression::new("3/8", 0.375)?;
    let mut text = saved.source.clone();
    let mut field = Field {
        label: crate::language::text!("Length"),
        text: &mut text,
        saved: Some(&saved),
        unit: Unit::Millimeter,
        anchor: Anchor::Extrude(id(4), None, false),
        refusal: None,
    };
    assert_eq!(field.number(), None);
    field.set("1/2 in".into());
    assert_eq!(field.number(), Some(12.7));
    Ok(())
}

#[test]
fn native_inclined_move_in_both_units() -> Result<()> {
    inclined_dimension("Move", 3, None)
}

#[test]
fn native_inclined_extrude_in_both_units() -> Result<()> {
    inclined_dimension("Extrude", 1, Some("Flip direction"))
}

#[test]
fn native_inclined_hole_in_both_units() -> Result<()> {
    inclined_dimension("Hole", 2, Some("Flip direction"))
}

#[test]
fn native_inclined_boss_in_both_units() -> Result<()> {
    inclined_dimension("Boss", 2, Some("Flip direction"))
}

#[test]
fn native_inclined_rib_in_both_units() -> Result<()> {
    inclined_dimension("Rib", 1, Some("Negative"))
}

#[test]
fn native_inclined_shell_in_both_units() -> Result<()> {
    inclined_dimension("Shell", 1, Some("Outward"))
}

#[test]
fn native_inclined_offset_in_both_units() -> Result<()> {
    inclined_dimension("Offset", 1, None)
}

#[test]
fn native_inclined_fillet_in_both_units() -> Result<()> {
    inclined_dimension("Fillet", 1, None)
}

#[test]
fn native_inclined_chamfer_in_both_units() -> Result<()> {
    inclined_dimension("Chamfer", 1, None)
}

pub(crate) fn drag_size(w: &mut Window, slot: usize, mm: f32) {
    let a = arrow(w, slot);
    move_by(w, a, mm);
    release_drag(w);
}

pub(crate) fn start_drag(w: &mut Window, mm: f32) -> bool {
    let Some(&arrow) = w.creates.sketch.handles.arrows.first() else {
        return false;
    };
    move_by(w, arrow, mm);
    true
}

pub(crate) fn release_drag(w: &mut Window) {
    assert!(
        w.creates
            .sketch
            .pointer(&mut w.input, &mouse(ElementState::Released), false)
    );
}
