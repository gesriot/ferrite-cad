// SPDX-License-Identifier: MIT
//! §30G: real widgets using the handler's production predicate.
use super::*;
use crate::{Loads, can_apply_fillet_radius, creates, edits, exports, sessions};

pub(crate) fn fixture(count: usize) -> (tempfile::TempDir, PathBuf, ExtrudeEditSource) {
    let spec = [
        ([33., 3.25], 2.375),
        ([-4.5, 15.5], 3.0625),
        ([33., 15.5], 1.5),
        ([-4.5, 3.25], 4.25),
    ];
    let (root, path, _) = rounded_n(&spec[..count]);
    let db = rusqlite::Connection::open(&path).expect("SQL");
    db.execute_batch(
        "UPDATE objects SET rowid=-rowid, ordinal=100-ordinal, name='same';


        CREATE TABLE extra_data(id INTEGER PRIMARY KEY,bytes BLOB);
        INSERT INTO extra_data VALUES(91,x'010203');",
    )
    .expect("reordered fixture");
    drop(db);
    let reading = crate::sketch_facts::read(&path).expect("reading");
    (root, path, reading)
}
pub(crate) struct Selected {
    pub feature: ferritecad_types::ObjectId,
    pub body: ferritecad_types::ObjectId,
    pub base_feature: ferritecad_types::ObjectId,
    pub profile: ferritecad_types::ObjectId,
}
pub(crate) fn selected(reading: &ExtrudeEditSource, index: usize) -> Selected {
    use ferritecad_document::ObjectPayload;
    let objects = &reading.objects;
    let (base, profile) = objects
        .iter()
        .find_map(|o| match &o.payload {
            ObjectPayload::Extrude(e) => Some((o.id, e.profile)),
            _ => None,
        })
        .expect("base");
    let body = objects
        .iter()
        .find(|o| matches!(o.payload, ObjectPayload::Body(_)))
        .expect("body")
        .id;
    let mut previous = base;
    for i in 0..=index {
        let id = objects
            .iter()
            .find_map(|o| match &o.payload {
                ObjectPayload::Fillet(f) if f.previous == previous => Some(o.id),
                _ => None,
            })
            .expect("fillet in history");
        if i == index {
            return Selected {
                feature: id,
                body,
                base_feature: base,
                profile,
            };
        }
        previous = id;
    }
    unreachable!("inclusive history index")
}

fn ready(c: &creates::Creates, s: &sessions::Sessions) -> bool {
    can_apply_fillet_radius(
        c,
        &Loads::default(),
        &exports::Exports::default(),
        &edits::Edits::default(),
        s,
    )
}
fn tell(c: &mut creates::Creates, s: &sessions::Sessions) {
    c.sketch.fillets.set_session(true, ready(c, s), s.dirty());
}
fn opened(path: &Path) -> sessions::Sessions {
    let mut s = sessions::Sessions::default();
    s.adopt(crate::sessions::test_open::open(path).expect("session"));
    s
}
pub(crate) fn typed_radius(
    path: &Path,
    reading: &ExtrudeEditSource,
    s: &sessions::Sessions,
    feature: ObjectId,
    value: &str,
) -> (crate::sketch::Editor, EditRequest) {
    let mut c = creates::Creates::default();
    assert!(c.sketch.fillets.begin_radius(path, reading, feature));
    assert!(ready(&c, s), "own form allows a changed idle request");
    tell(&mut c, s);
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, &mut c.sketch.fillets, false);
    }
    enter(&ctx, &mut c.sketch.fillets, "New radius (mm):", value);
    click(&ctx, &mut c.sketch.fillets, "Apply radius");
    let r = c
        .sketch
        .fillets
        .take_apply_request()
        .expect("changed widget request");
    assert_eq!(r.changes[0].object(), feature);
    assert_eq!(r.expected, reading.version);
    (c.sketch, r)
}
pub(crate) fn draft_state(e: &crate::sketch::Editor) -> String {
    format!("{:?}", e.fillets.radius)
}

pub(crate) fn visible_outcome(
    e: &mut crate::sketch::Editor,
    outcome: crate::sessions::Outcome<&str>,
) {
    e.fillets.set_outcome(outcome);
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, &mut e.fillets, false);
    }
    let shown = frame(&ctx, &mut e.fillets, false);
    assert!(painted(&shown, outcome.text));
    if let Some(raw) = outcome.details {
        assert!(painted(&shown, "Details"));
        assert!(!painted(&shown, raw));
    }
}

#[test]
fn radius_current_text_confirmation_noop_clean_copy_and_add_exclusion() {
    let (_root, path, reading) = fixture(1);
    let original = std::fs::read(&path).expect("original");
    let s = opened(&path);
    let chosen = selected(&reading, 0);
    let (form, r) = typed_radius(&path, &reading, &s, chosen.feature, "3.12500");
    assert_eq!(
        r.changes[0]
            .expression()
            .expect("numeric form contains an expression change")
            .value(),
        3.125
    );
    let mut c = creates::Creates::default();
    c.sketch = form;
    let e = &mut c.sketch.fillets;
    assert!(e.radius.as_ref().expect("draft").applied.is_none());
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, e, false);
    }
    click(&ctx, e, "Confirm draft number");
    assert!(e.take_apply_request().is_none());
    click(&ctx, e, "Save radius copy…");
    assert_eq!(
        e.take_radius_request().expect("clean copy").changes[0]
            .expression()
            .expect("expression")
            .value(),
        3.125
    );
    let mut dialogs = crate::dialogs::Dialogs::default();
    let mut input = crate::ViewportInput::new();
    assert_eq!(
        dialogs.receive(
            crate::dialogs::Action::Edit,
            crate::dialogs::Outcome::Cancelled,
            &mut input,
            s.private_directory()
        ),
        None,
    );
    assert!(e.editing_radius());
    assert_eq!(e.radius.as_ref().expect("draft").typed, "3.12500");
    assert_eq!(std::fs::read(&path).expect("same source"), original);
    enter(&ctx, e, "New radius (mm):", "2.375000");
    click(&ctx, e, "Apply radius");
    assert!(e.take_apply_request().is_none());
    assert!(painted(&frame(&ctx, e, false), "nothing to apply"));
    // CLI copy confirmation is still meaningful for the same numeric radius.
    click(&ctx, e, "Confirm draft number");
    click(&ctx, e, "Save radius copy…");
    assert_eq!(
        e.take_radius_request().expect("no-op copy").changes[0]
            .expression()
            .expect("expression")
            .value(),
        2.375
    );
    e.dismiss();
    assert!(e.begin(&path, &reading, chosen.body));
    assert!(!ready(&c, &s), "Add has no session Apply");
    assert!(!painted(
        &frame(&ctx, &mut c.sketch.fillets, false),
        "Apply radius"
    ));
}

#[test]
fn radius_busy_guard_proves_changed_idle_request_and_excludes_other_work() {
    let (_root, path, reading) = fixture(1);
    let mut s = opened(&path);
    let (form, _) = typed_radius(&path, &reading, &s, selected(&reading, 0).feature, "3.125");
    let mut c = creates::Creates::default();
    c.sketch = form;
    let ctx = egui::Context::default();
    for _ in 0..3 {
        frame(&ctx, &mut c.sketch.fillets, false);
    }
    for mode in 0..5 {
        let mut loads = Loads::default();
        let mut ex = exports::Exports::default();
        let mut ed = edits::Edits::default();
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
            1 => {
                generation = s.begin_apply(|_, _, _| std::thread::spawn(|| {}));
            }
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
            3 => {
                crate::edits::tests::start_copy(&mut ed, &path, &reading);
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
        let available = can_apply_fillet_radius(&c, &loads, &ex, &ed, &s);
        assert!(!available, "busy mode {mode}");
        c.sketch.fillets.set_session(true, available, s.dirty());
        click(&ctx, &mut c.sketch.fillets, "Apply radius");
        assert!(c.sketch.fillets.take_apply_request().is_none());
        if let Some(g) = generation {
            s.cancel();
            s.finish_apply(g, Err(CadError::Cancelled));
        }
        loads.stop_all();
        ex.stop_all();
    }
    c = creates::Creates::default();
    assert!(
        c.sketch
            .begin_test_drawing(&path, &reading, selected(&reading, 0).profile)
    );
    assert!(!ready(&c, &s), "another editor");
    c.sketch.dismiss();
    assert!(
        c.sketch
            .fillets
            .begin_radius(&path, &reading, selected(&reading, 0).feature)
    );
    assert!(!ready(&c, &sessions::Sessions::default()), "no session");
}

#[test]
fn radius_dirty_discovery_refusal_retains_text_and_acceptance_closes_form() {
    let (_root, path, reading) = fixture(1);
    let original = std::fs::read(&path).expect("source");
    let mut s = opened(&path);
    let chosen = selected(&reading, 0);
    let (tx, rx) = std::sync::mpsc::channel();
    let g = s
        .begin_apply(|t, _, _| {
            std::thread::spawn(move || {
                tx.send(t.run(|src, _, dst| {
                    std::fs::copy(src, dst).expect("copy");
                    let mut d = Document::open(dst)?;
                    let o = d.object(chosen.base_feature)?.expect("base");
                    d.write(|w| {
                        w.put_object(o.id, o.parent, o.ordinal, Some("Dirty base"), &o.payload)
                    })?;
                    d.close()
                }))
                .expect("deliver");
            })
        })
        .expect("step");
    assert!(matches!(
        s.finish_apply(g, rx.recv().expect("answer")),
        sessions::Edited::Show(_)
    ));
    s.bind(sessions::Bind::Staged).expect("bind");
    s.finish_scene(g, Ok(()));
    assert!(s.dirty());
    let current = s.export_path().expect("current");
    let reading = crate::sketch_facts::read(&current).expect("reading");
    let mut c = creates::Creates::default();
    tell(&mut c, &s);
    let ctx = egui::Context::default();
    let choice_frame = |c: &mut creates::Creates, events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(988., 768.),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                c.sketch
                    .fillets
                    .choices(ui, false, Some(&current), Some(&reading))
            },
        );
        output.textures_delta.clear();
        output
    };
    let mut out = choice_frame(&mut c, Vec::new());
    for _ in 0..3 {
        out = choice_frame(&mut c, Vec::new());
    }
    let at = find(
        &out,
        &format!("Edit Fillet radius same – {}", chosen.feature),
    )
    .expect("dirty Edit");
    for pressed in [true, false] {
        choice_frame(
            &mut c,
            vec![
                egui::Event::PointerMoved(at),
                egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ],
        );
    }
    assert!(c.sketch.fillets.editing_radius());
    tell(&mut c, &s);
    let e = &mut c.sketch.fillets;
    for _ in 0..3 {
        frame(&ctx, e, false);
    }
    for text in ["banana", "0", "inf"] {
        enter(&ctx, e, "New radius (mm):", text);
        click(&ctx, e, "Apply radius");
        assert!(e.take_apply_request().is_none());
        assert_eq!(e.radius.as_ref().expect("draft").typed, text);
    }
    enter(&ctx, e, "New radius (mm):", "3.125");
    click(&ctx, e, "Confirm draft number");
    click(&ctx, e, "Save radius copy…");
    assert!(e.take_radius_request().is_none());
    assert!(painted(&frame(&ctx, e, false), "unsaved changes"));
    click(&ctx, e, "Apply radius");
    let request = e
        .take_apply_request()
        .expect("dirty document permits Apply");
    assert_eq!(request.expected, reading.version);
    assert_eq!(request.changes[0].object(), chosen.feature);
    assert_eq!(
        request.changes[0].expression().expect("radius").value(),
        3.125
    );
    e.set_outcome("Could not apply the change: shared Line UUID bound".into());
    assert!(painted(&frame(&ctx, e, false), "shared Line UUID bound"));
    assert_eq!(e.radius.as_ref().expect("draft").typed, "3.125");
    assert_eq!(std::fs::read(&path).expect("source"), original);
    c.sketch.finish_session_change();
    assert!(!c.sketch.active());
    assert_eq!(c.sketch.fillets.session(), (true, true, true));
}
