// SPDX-License-Identifier: MIT
//! §30K: the Chamfer Add form's document Add, through real egui widgets and the
//! same predicate (`can_add_chamfer`) the window handler uses. Kernel-free fixtures.
use super::*;
use crate::cuts::tests::add_session::{dirty, opened};
use crate::feature_tests::RequestFacts;
use crate::{Loads, can_add_chamfer, can_apply_chamfer_distance, creates, exports, sessions};

/// The awkward free plate of §30G's gates with no edge feature yet: reversed
/// rowids/ordinals, every name `same`, moved capability rowids, an optional
/// capability and an unrelated table.
pub(crate) fn plate() -> (tempfile::TempDir, PathBuf, ExtrudeEditSource) {
    crate::fillets::tests::session_apply::fixture(0)
}
fn ready(c: &creates::Creates, s: &sessions::Sessions) -> bool {
    can_add_chamfer(c, &Loads::default(), &exports::Exports::default(), s)
}
fn tell(c: &mut creates::Creates, s: &sessions::Sessions) {
    let apply = can_apply_chamfer_distance(c, &Loads::default(), &exports::Exports::default(), s);
    c.sketch.chamfers.set_session(true, apply);
    c.sketch.chamfers.set_add(ready(c, s));
}
fn settle(ctx: &egui::Context, e: &mut Editor) {
    for _ in 0..3 {
        frame(ctx, e, false);
    }
}
fn typed(e: &Editor) -> Typed {
    e.draft.as_ref().expect("draft").typed.clone()
}
// Feed a resolved corner through the same single-use input as a click.
fn corner_at(e: &mut Editor, at: [f64; 2]) -> crate::feature_tests::FixtureCorner {
    let reading = crate::sketch_facts::read(&e.draft.as_ref().expect("draft").source)
        .expect("fixture reading");
    let corner = crate::feature_tests::fixture_corner(&reading, at);
    e.picker().expect("edge picker").receive(
        crate::edge_selection::Kind::Edge,
        Ok(crate::feature_facts::PickedEdge {
            reference: corner.reference,
            description: "Fixture edge".into(),
        }),
    );
    corner
}

/// The Add form's own widgets, as the window leaves them: a corner chosen by its
/// stored position, a distance typed and **Add chamfer** pressed without
/// confirming the draft. Shared by the native gates.
pub(crate) fn typed_add(
    path: &Path,
    reading: &ExtrudeEditSource,
    s: &sessions::Sessions,
    at: [f64; 2],
    distance_text: &str,
) -> (crate::sketch::Editor, EditRequest) {
    let mut c = creates::Creates::default();
    assert!(
        c.sketch
            .chamfers
            .begin(path, reading, reading.chamfer_bodies[0].body)
    );
    assert!(ready(&c, s), "own Add form must allow its Add in idle");
    tell(&mut c, s);
    let ctx = egui::Context::default();
    let e = &mut c.sketch.chamfers;
    settle(&ctx, e);
    let corner = corner_at(e, at);
    frame(&ctx, e, false);
    distance(&ctx, e, distance_text);
    click(&ctx, e, "Apply");
    let request = e.take_add_request().expect("valid widget Add request");
    assert_eq!(request.chamfer().edges[0].meaning, corner.reference.meaning);
    (c.sketch, request)
}
/// The Add form's whole draft (corner, distance text, refusal).
pub(crate) fn add_draft_state(e: &crate::sketch::Editor) -> String {
    format!("{:?}", e.chamfers.draft)
}

#[test]
fn enter_activates_the_focused_control_and_submits_only_after_leaving_a_number() {
    use egui::{Event, Key};
    let (_root, path, reading) = plate();
    let session = opened(&path);
    for target in [
        "Cancel",
        "Remove edge",
        "Preview",
        "Toolbar",
        "1.0625",
        "unfocused",
    ] {
        let (mut editor, _) = typed_add(&path, &reading, &session, [-4.5, 15.5], "1.0625");
        let ctx = egui::Context::default();
        let mut toolbar = false;
        let mut draw = |key: Option<Key>| {
            let events = key
                .into_iter()
                .flat_map(|key| {
                    [true, false].map(|pressed| Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Default::default(),
                    })
                })
                .collect();
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(300., 768.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    toolbar |= ui.button("Toolbar").clicked();
                    editor.chamfers.draw(ui, false, &mut editor.preview);
                },
            );
            out.textures_delta.clear();
            (out, editor.chamfers.take_add_request().is_some())
        };
        draw(None);
        let (out, _) = draw(None);
        if target == "unfocused" {
            assert!(!ctx.egui_wants_keyboard_input());
        } else {
            let point = find(&out, target).expect("visible form control");
            let focused = || {
                ctx.memory(|m| m.focused())
                    .and_then(|id| ctx.read_response(id))
                    .is_some_and(|r| r.rect.contains(point))
            };
            for _ in 0..12 {
                draw(Some(Key::Tab));
                if focused() {
                    break;
                }
            }
            assert!(focused(), "Tab did not reach {target}");
        }
        let (_, mut applied) = draw(Some(Key::Enter));
        if target == "1.0625" {
            // The first Enter leaves the number, so a view key cannot extend it.
            assert!(!applied && !ctx.egui_wants_keyboard_input());
            (_, applied) = draw(Some(Key::Enter));
        }
        assert_eq!(
            applied,
            matches!(target, "1.0625" | "unfocused"),
            "{target}"
        );
        assert_eq!(toolbar, target == "Toolbar");
        assert_eq!(editor.chamfers.draft.is_none(), target == "Cancel");
        if target != "Cancel" {
            assert_eq!(
                typed(&editor.chamfers).edges.is_empty(),
                target == "Remove edge"
            );
            assert_eq!(
                editor.take_preview(true).is_some(),
                !matches!(target, "Preview" | "Remove edge"),
                "{target}"
            );
        }
    }
}

#[test]
fn add_chamfer_reads_the_current_fields_on_clean_and_dirty_documents() {
    let (_root, path, reading) = plate();
    let mut s = opened(&path);
    let body = reading.chamfer_bodies[0].body;
    let base = crate::feature_tests::fixture_target(&reading).base_feature;
    let mut c = creates::Creates::default();
    assert!(!ready(&c, &s), "nothing to add before the form is open");
    assert!(c.sketch.chamfers.begin(&path, &reading, body));
    assert!(c.busy(), "New and Open still wait for this form");
    assert!(ready(&c, &s), "the Add form must not block its own Add");
    assert!(
        !can_apply_chamfer_distance(&c, &Loads::default(), &exports::Exports::default(), &s),
        "the distance edit's Apply never serves the Add form"
    );
    let ctx = egui::Context::default();
    // The window says "not ready": the button is there and asks for nothing.
    c.sketch.chamfers.set_add(false);
    let e = &mut c.sketch.chamfers;
    settle(&ctx, e);
    let out = frame(&ctx, e, false);
    for label in ["Apply", "Preview", "Cancel", "Chamfer selected edges"] {
        assert!(painted(&out, label), "{label}");
    }
    let corner = corner_at(e, [-4.5, 15.5]);
    frame(&ctx, e, false);
    distance(&ctx, e, "1.06250");
    click(&ctx, e, "Apply");
    assert!(e.take_add_request().is_none(), "disabled asked");
    // The window says what it computes: one press, one request, nothing confirmed.
    tell(&mut c, &s);
    let e = &mut c.sketch.chamfers;
    click(&ctx, e, "Apply");
    let request = e.take_add_request().expect("unconfirmed current fields");
    assert!(e.take_add_request().is_none(), "one press, one request");
    assert_eq!(request.addition().1, body);
    assert_eq!(request.expected, reading.version);
    assert_eq!(request.source, path);
    assert_eq!(request.chamfer().edges[0].meaning.producer, base);
    assert_eq!(request.chamfer().edges[0].meaning, corner.reference.meaning);
    assert_eq!(request.chamfer().distance_mm, 1.0625);
    assert!(e.take_apply_request().is_none());
    click(&ctx, e, "Remove edge");
    let _ = corner_at(e, [33., 3.25]);
    frame(&ctx, e, false);
    distance(&ctx, e, "2.5");
    click(&ctx, e, "Apply");
    assert_eq!(
        e.take_add_request()
            .expect("changed edge")
            .chamfer()
            .distance_mm,
        2.5
    );
    assert_eq!(typed(e).edges.len(), 1);
    dirty(&mut s, base);
    tell(&mut c, &s);
    let e = &mut c.sketch.chamfers;
    click(&ctx, e, "Apply");
    assert!(
        e.take_add_request().is_some(),
        "Add works on a dirty document"
    );
}

#[test]
fn add_chamfer_busy_guard_proves_idle_request_then_excludes_other_work_and_forms() {
    let (_root, path, reading) = plate();
    let mut s = opened(&path);
    let (sketch, _) = typed_add(&path, &reading, &s, [-4.5, 15.5], "1.0625");
    let mut c = creates::Creates::default();
    c.sketch = sketch;
    let ctx = egui::Context::default();
    settle(&ctx, &mut c.sketch.chamfers);
    let mut ex = exports::Exports::default();
    let mut loads = Loads::default();
    for mode in 0..4 {
        loads.stop_all();
        loads = Loads::default();
        ex.stop_all();
        ex = exports::Exports::default();
        let mut generation = None;
        match mode {
            0 => {
                loads
                    .open(
                        Some(&path),
                        std::sync::Arc::new(crate::ProgressRelay::default()),
                        |_, _| std::thread::spawn(|| {}),
                    )
                    .expect("load");
            }
            1 => generation = s.begin_apply(|_, _, _| std::thread::spawn(|| {})),
            2 => {
                exports::begin_export(
                    &mut ex,
                    &mut crate::ViewportInput::default(),
                    Some(&path),
                    Some(path.with_extension("fbx")),
                    |_, _, _, _| std::thread::spawn(|| {}),
                )
                .expect("export");
            }
            _ => {
                let form = std::mem::take(&mut c.sketch);
                assert!(creates::open_form(
                    &mut c,
                    &mut crate::ViewportInput::default()
                ));
                c.sketch = form;
            }
        }
        let available = can_add_chamfer(&c, &loads, &ex, &s);
        assert!(!available, "busy mode {mode}");
        c.sketch.chamfers.set_add(available);
        click(&ctx, &mut c.sketch.chamfers, "Apply");
        assert!(
            c.sketch.chamfers.take_add_request().is_none(),
            "mode {mode}"
        );
        if let Some(g) = generation {
            s.cancel();
            s.finish_apply(g, Err(CadError::Cancelled));
        }
    }
    // While the worker runs the form is disabled: a press starts nothing.
    let (sketch, _) = typed_add(&path, &reading, &s, [-4.5, 15.5], "1.0625");
    let mut c = creates::Creates::default();
    c.sketch = sketch;
    tell(&mut c, &s);
    let e = &mut c.sketch.chamfers;
    for _ in 0..3 {
        frame(&ctx, e, true);
    }
    let at = find(&frame(&ctx, e, true), "Apply").expect("Add chamfer painted while running");
    press(&ctx, e, at, true);
    assert!(e.take_add_request().is_none(), "a running form asked");
    // Another editor's form, no session, a closed form: never Add.
    let base = crate::feature_tests::fixture_target(&reading).profile;
    let mut c = creates::Creates::default();
    assert!(c.sketch.begin_test_drawing(&path, &reading, base));
    assert!(!ready(&c, &s));
    let mut c = creates::Creates::default();
    assert!(
        c.sketch
            .chamfers
            .begin(&path, &reading, reading.chamfer_bodies[0].body)
    );
    assert!(!ready(&c, &sessions::Sessions::default()), "no session");
    c.sketch.chamfers.dismiss();
    assert!(!ready(&c, &s), "a closed form");
}

#[test]
fn add_chamfer_dirty_discovery_refusals_keep_draft_status_dismissal_and_closed_classes() {
    let (_root, path, reading) = plate();
    let original = std::fs::read(&path).expect("source");
    let mut s = opened(&path);
    let base = crate::feature_tests::fixture_target(&reading).base_feature;
    dirty(&mut s, base);
    let current = s.export_path().expect("current");
    let reading = crate::sketch_facts::read(&current).expect("reading");
    let choice = &reading.chamfer_bodies[0];
    let label = "Chamfer".to_owned();
    // Opens on a dirty document only when the window says the session is idle;
    // the form is on the accepted snapshot, not the user's file.
    for (session_idle, opens) in [(false, false), (true, true)] {
        let mut c = creates::Creates::default();
        c.sketch.chamfers.set_session(session_idle, false);
        let ctx = egui::Context::default();
        let draw = |c: &mut creates::Creates, events: Vec<egui::Event>| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1000., 900.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| {
                    crate::commands::bar::tests::add_entry(
                        ui,
                        &mut c.sketch,
                        &current,
                        &reading,
                        choice.body,
                        session_idle,
                    )
                },
            );
            out.textures_delta.clear();
            out
        };
        draw(&mut c, vec![]);
        let at = find(&draw(&mut c, vec![]), &label).expect("Add entry painted");
        draw(&mut c, vec![egui::Event::PointerMoved(at)]);
        for pressed in [true, false] {
            draw(
                &mut c,
                vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }],
            );
        }
        assert_eq!(
            c.sketch.chamfers.adding(),
            opens,
            "session_idle={session_idle}"
        );
        if opens {
            assert_eq!(
                c.sketch.chamfers.draft.as_ref().expect("draft").source,
                current,
                "the form reads the accepted snapshot"
            );
        }
    }
    let mut c = creates::Creates::default();
    assert!(c.sketch.chamfers.begin(&current, &reading, choice.body));
    tell(&mut c, &s);
    let ctx = egui::Context::default();
    let e = &mut c.sketch.chamfers;
    settle(&ctx, e);
    // No corner, not a number, below 0.001 mm, beyond the shorter side less
    // 0.01 mm (12.25 − 0.01): the draft stays, nothing is clamped or asked.
    click(&ctx, e, "Apply");
    assert!(e.take_add_request().is_none(), "no corner");
    let _ = corner_at(e, [-4.5, 3.25]);
    frame(&ctx, e, false);
    assert!(!painted(&frame(&ctx, e, false), "finite chamfer distance"));
    {
        let (text, why) = ("banana", "unknown parameter 'banana'");
        distance(&ctx, e, text);
        let out = frame(&ctx, e, false);
        click(&ctx, e, "Apply");
        assert!(e.take_add_request().is_none(), "{text}");
        assert_eq!(typed(e).distance, text);
        assert_eq!(typed(e).edges.len(), 1);
        let shown = e
            .draft
            .as_ref()
            .expect("draft")
            .chamfer(&typed(e))
            .expect_err("refused")
            .to_string();
        assert!(shown.contains(why), "{text}: {shown}");
        assert!(painted(&out, &shown), "the reason is shown in the form");
    }
    distance(&ctx, e, "12.24");
    click(&ctx, e, "Apply");
    assert_eq!(
        e.take_add_request()
            .expect("the bound itself")
            .chamfer()
            .distance_mm,
        12.24
    );
    for text in ["0.0005", "12.2401"] {
        distance(&ctx, e, text);
        click(&ctx, e, "Apply");
        assert!(
            e.take_add_request().is_some(),
            "the evaluator judges geometric bounds"
        );
    }
    // The document's line is drawn inside the open form, where it can be read.
    e.set_outcome("Could not apply the change: this slice chamfers a free plate".into());
    let out = frame(&ctx, e, false);
    let text = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with("Could not apply") => {
                Some((s.clip_rect, t.visual_bounding_rect()))
            }
            _ => None,
        })
        .expect("status");
    assert!(text.0.contains(text.1.center()), "status inside form");
    c.sketch.finish_session_change();
    assert!(
        !c.sketch.active(),
        "the draft outlived the picture it described"
    );
    assert!(
        c.sketch.chamfers.add_session(),
        "the window's word survives the draft"
    );
    assert_eq!(std::fs::read(&path).expect("source"), original);

    // A plate with a Chamfer offers no second one.
    let (_rootc, pathc, chamfered) = chamfered(1.5);
    assert!(
        chamfered.chamfer_bodies[0].target.is_some(),
        "a second Chamfer is offered"
    );
    assert!(creates::Creates::default().sketch.chamfers.begin(
        &pathc,
        &chamfered,
        chamfered.chamfer_bodies[0].body
    ));
    // A constrained plate is not a creation target: the domain's reason, unchanged.
    let (_rootk, pathk, plain) = plate();
    let profile = crate::feature_tests::fixture_target(&plain).profile;
    let mut d = Document::open(&pathk).expect("document");
    let ferritecad_document::ObjectPayload::Sketch(sketch) =
        d.object(profile).expect("object").expect("sketch").payload
    else {
        panic!("Sketch");
    };
    let prepared = ferritecad_fixtures::constraint_changes(
        &d,
        profile,
        &ferritecad_document::SketchConstraintEdits {
            remove: vec![],
            add: vec![ferritecad_document::AddSketchConstraint::Line(
                ferritecad_document::AddLineConstraint::Line {
                    curve: sketch.curves[0].id,
                    kind: ferritecad_document::LineConstraintKind::Vertical,
                },
            )],
        },
    )
    .expect("constraint");
    d.write_changes(&prepared).expect("write");
    d.close().expect("close");
    let constrained = crate::sketch_facts::read(&pathk).expect("reading");
    assert!(constrained.chamfer_bodies[0].refusal.is_none());
    assert!(creates::Creates::default().sketch.chamfers.begin(
        &pathk,
        &constrained,
        constrained.chamfer_bodies[0].body
    ));
}
