// SPDX-License-Identifier: MIT
//! §30E: actual angle widgets using the window's production availability predicate.
use super::*;
use crate::sketch_facts::Source as ExtrudeEditSource;
use crate::{Loads, creates, edits, exports, numeric, sessions};

pub(crate) const RADIAL: [[f64; 2]; 4] = [[2.75, -3.25], [7.5, -3.25], [7.5, 9.5], [2.75, 9.5]];

struct Window {
    _root: tempfile::TempDir,
    sessions: sessions::Sessions,
    creates: creates::Creates,
    loads: Loads,
    exports: exports::Exports,
    edits: edits::Edits,
}
impl Window {
    fn open(path: &Path) -> Self {
        let root = tempfile::tempdir().expect("root");
        let mut sessions = sessions::Sessions::default();
        sessions.adopt(
            crate::sessions::test_open::open_in(
                root.path(),
                path,
                ferritecad_jobs::HistoryLimits::default(),
            )
            .expect("session"),
        );
        Self {
            _root: root,
            sessions,
            creates: Default::default(),
            loads: Default::default(),
            exports: Default::default(),
            edits: Default::default(),
        }
    }
    fn ready(&self) -> bool {
        self.creates.sketch.sweeps.active()
            && numeric::can_apply(
                &self.creates,
                &self.loads,
                &self.exports,
                &self.edits,
                &self.sessions,
            )
    }
    fn tell(&mut self) {
        self.creates.sketch.sweeps.set_apply(self.ready());
    }
    fn form(&mut self) -> &mut Editor {
        &mut self.creates.sketch
    }
}
pub(super) fn fixture() -> (tempfile::TempDir, PathBuf, ExtrudeEditSource) {
    let root = tempfile::tempdir().expect("root");
    let path = root.path().join("sector.fcad");
    crate::feature_tests::write_sector(&path, &RADIAL, 137.5);
    let reading = crate::sketch_facts::read(&path).expect("reading");
    (root, path, reading)
}
pub(crate) fn begin(
    form: &mut Editor,
    path: &Path,
    reading: &ExtrudeEditSource,
    id: ferritecad_types::ObjectId,
) -> bool {
    if form.active() {
        return false;
    }
    let picture = crate::sessions::tests::tabs::mock_scene(path);
    let scene = crate::prepare_load(&crate::ViewportInput::new(), path, picture, |_, _| Ok(()))
        .expect("accepted picture");
    let source = scene.edit_source.as_ref().expect("reading");
    assert_eq!(reading.version, source.version);
    let row = source
        .model_tree
        .rows
        .iter()
        .find(|row| row.id.0 == id)
        .expect("row");
    form.sweeps
        .begin_edit(path, source, &scene.sketches, row.id)
}

fn feature(reading: &ExtrudeEditSource) -> ferritecad_types::ObjectId {
    ferritecad_fixtures::expression_slot(reading, ferritecad_document::ExpressionSlot::RevolveAngle)
        .object
}

fn type_angle(ctx: &egui::Context, e: &mut Editor, value: &str) {
    let from = crate::sweeps::tests::angle_text(&e.sweeps).to_owned();
    replace_one_in_form(ctx, e, &from, value);
}

pub(crate) fn radians(request: &EditRequest) -> f64 {
    let [change] = request.changes.as_slice() else {
        panic!("one angle edit")
    };
    if let ferritecad_document::EditChange::SetRevolveExtent {
        extent: ferritecad_document::RevolveExtent::Partial { angle },
        ..
    } = change
    {
        angle.value()
    } else {
        change.expression().expect("angle expression").value()
    }
}
/// Used by native gates too: never substitute a manually enabled Apply flag.
pub(crate) fn typed_angle(
    path: &Path,
    reading: &ExtrudeEditSource,
    sessions: &sessions::Sessions,
    value: &str,
) -> (Editor, EditRequest) {
    let mut creates = creates::Creates::default();
    assert!(begin(&mut creates.sketch, path, reading, feature(reading)));
    let ready = creates.sketch.sweeps.active()
        && numeric::can_apply(
            &creates,
            &Loads::default(),
            &exports::Exports::default(),
            &edits::Edits::default(),
            sessions,
        );
    assert!(ready, "the form's own Apply must be available in idle");
    creates.sketch.sweeps.set_apply(ready);
    let ctx = egui::Context::default();
    type_angle(&ctx, &mut creates.sketch, value);
    press_with(&ctx, &mut creates.sketch, "Apply");
    let request = creates
        .sketch
        .sweeps
        .take_request()
        .expect("changed angle Apply asked");
    (creates.sketch, request)
}
#[test]
fn angle_apply_uses_current_fields_and_an_equivalent_value_is_inert() {
    let (_root, path, reading) = fixture();
    let mut w = Window::open(&path);
    assert!(!w.ready());
    assert!(begin(w.form(), &path, &reading, feature(&reading)));
    assert!(w.ready(), "own form blocks Apply");
    w.tell();
    let ctx = egui::Context::default();
    type_angle(&ctx, w.form(), "212.25");
    press_with(&ctx, w.form(), "Apply");
    let r = w.form().sweeps.take_request().expect("Apply");
    assert_eq!(radians(&r).to_degrees(), 212.25);
    assert_eq!(r.expected, reading.version);
    assert_eq!(
        r.changes[0].object(),
        ferritecad_fixtures::expression_slot(
            &reading,
            ferritecad_document::ExpressionSlot::RevolveAngle
        )
        .object
    );
    assert!(w.form().sweeps.active());
    type_angle(&ctx, w.form(), "137.500");
    assert!(painted(
        &frame(&ctx, w.form(), vec![]),
        "The form matches the saved Revolve: there is nothing to apply."
    ));
    press_with(&ctx, w.form(), "Apply");
    assert!(w.form().sweeps.take_request().is_none());
    type_angle(&ctx, w.form(), "198.125");
    press_with(&ctx, w.form(), "Apply");
    assert_eq!(
        radians(&w.form().sweeps.take_request().expect("current fields")).to_degrees(),
        198.125
    );
    assert!(
        w.creates.sketch.active(),
        "document Undo waits for the form"
    );
}
#[test]
fn angle_apply_busy_guards_first_prove_a_changed_request_is_available() {
    let (_root, path, reading) = fixture();
    let mut w = Window::open(&path);
    assert!(begin(w.form(), &path, &reading, feature(&reading)));
    w.tell();
    let ctx = egui::Context::default();
    type_angle(&ctx, w.form(), "212.25");
    press_with(&ctx, w.form(), "Apply");
    assert!(
        w.form().sweeps.take_request().is_some(),
        "idle changed request must work before testing guards"
    );
    w.loads
        .open(
            Some(&path),
            std::sync::Arc::new(crate::ProgressRelay::default()),
            |_, _| std::thread::spawn(|| {}),
        )
        .expect("load");
    assert!(!w.ready());
    w.tell();
    press_with(&ctx, w.form(), "Apply");
    assert!(w.form().sweeps.take_request().is_none());
    w.loads.stop_all();
    w.loads = Loads::default();
    assert!(w.ready());
    let busy_generation = w
        .sessions
        .begin_apply(|_, _, _| std::thread::spawn(|| {}))
        .expect("busy");
    assert!(!w.ready());
    w.tell();
    press_with(&ctx, w.form(), "Apply");
    assert!(w.form().sweeps.take_request().is_none());
    w.sessions.cancel();
    w.sessions
        .finish_apply(busy_generation, Err(CadError::Cancelled));
    assert!(w.ready());
    let mut input = crate::ViewportInput::default();
    exports::begin_export(
        &mut w.exports,
        &mut input,
        Some(&path),
        Some(path.with_extension("fbx")),
        |_, _, _, _| std::thread::spawn(|| {}),
    )
    .expect("export");
    assert!(!w.ready());
    w.tell();
    press_with(&ctx, w.form(), "Apply");
    assert!(w.form().sweeps.take_request().is_none());
    w.exports.stop_all();
    w.exports = exports::Exports::default();
    assert!(w.ready());
    w.exports.ask_stl(
        &path,
        vec![ferritecad_jobs::StlBody {
            id: ferritecad_types::ObjectId::new(),
            name: Some("Body".into()),
        }],
        &mut input,
    );
    assert!(!w.ready());
    w.exports = exports::Exports::default();
    std::fs::write(path.with_extension("fbx"), b"occupied").expect("occupied");
    exports::begin_export(
        &mut w.exports,
        &mut input,
        Some(&path),
        Some(path.with_extension("fbx")),
        |_, _, _, _| panic!("must wait for replacement"),
    );
    assert!(!w.ready(), "export replacement pending");
    w.exports = exports::Exports::default();
    assert!(w.ready());
    let plate = path.with_file_name("height-plate.fcad");
    ferritecad_jobs::create_document(
        ferritecad_jobs::CreateDocumentRequest::new(
            &plate,
            ferritecad_jobs::NewDocument::SamplePlate(Default::default()),
            "test",
        ),
        &ferritecad_kernel::OperationContext::default(),
    )
    .expect("plate");
    let plate_reading = crate::sketch_facts::read(&plate).expect("plate");
    edits::tests::start_copy(&mut w.edits, &plate, &plate_reading);
    assert!(!w.ready());
    w.edits.stop_all();
    w.form().dismiss();
    assert!(creates::open_form(&mut w.creates, &mut input));
    assert!(begin(w.form(), &path, &reading, feature(&reading)));
    assert!(!w.ready(), "another New form");
}
#[test]
fn angle_apply_requires_its_own_form_and_session_and_accepts_full_turn() {
    let (_root, path, reading) = fixture();
    let mut w = Window::open(&path);
    assert!(!w.ready());
    let sketch = crate::sketch_mode::tests::curve_edits::sketch_id(&reading);
    assert!(w.form().begin_test_drawing(&path, &reading, sketch));
    assert!(!w.ready());
    w.form().dismiss();
    assert!(begin(w.form(), &path, &reading, feature(&reading)));
    w.sessions = sessions::Sessions::default();
    assert!(!w.ready());
    w.form().dismiss();
    assert!(!w.ready());
    assert!(!begin(w.form(), &path, &reading, sketch));
    let mut d = ferritecad_document::Document::open(&path).expect("open");
    let id = ferritecad_fixtures::expression_slot(
        &reading,
        ferritecad_document::ExpressionSlot::RevolveAngle,
    )
    .object;
    let o = d.object(id).expect("object").expect("Revolve");
    let ferritecad_document::ObjectPayload::Revolve(mut r) = o.payload else {
        panic!("Revolve")
    };
    r.extent = ferritecad_document::RevolveExtent::FullTurn;
    d.write(|wr| {
        wr.put_object(
            id,
            o.parent,
            o.ordinal,
            o.name.as_deref(),
            &ferritecad_document::ObjectPayload::Revolve(r),
        )
    })
    .expect("full turn");
    d.close().expect("close");
    let full = crate::sketch_facts::read(&path).expect("full");
    assert!(
        begin(w.form(), &path, &full, id),
        "full turn opens the sweep editor"
    );
}
#[test]
fn angle_range_refusal_status_and_accepted_scene_dismissal_are_visible() {
    let (_root, path, reading) = fixture();
    let mut w = Window::open(&path);
    assert!(begin(w.form(), &path, &reading, feature(&reading)));
    w.tell();
    let ctx = egui::Context::default();
    let nonpositive = "invalid input: the revolve angle is not positive: a partial revolve turns \
                       right-handed about +Y, and a mirrored sweep is not supported";
    for (value, reason) in [
        (
            "360",
            "invalid input: the revolve angle is a full turn, which has no end faces: \
                 state a full turn instead of a partial angle",
        ),
        ("0", nonpositive),
        ("-90", nonpositive),
        (
            "359.991",
            "invalid input: the revolve angle is within the minimum sector of a full \
                     turn: a partial revolve stops short of that, and a full turn is stated as \
                     one",
        ),
        (
            "0.009",
            "invalid input: the revolve angle is below the minimum: the sector would \
                   be too thin to keep every face",
        ),
        (
            "NaN",
            "invalid input: model values must be finite, found NaN",
        ),
        ("abc", r#"invalid input: Not a number: "abc""#),
    ] {
        type_angle(&ctx, w.form(), value);
        press_with(&ctx, w.form(), "Apply");
        let labels = crate::sketch_mode::tests::widgets::text(&frame(&ctx, w.form(), vec![]));
        assert!(
            labels.iter().any(|text| text == reason),
            "{value}: {labels:?}"
        );
        assert_eq!(crate::sweeps::tests::angle_text(&w.form().sweeps), value);
        assert!(w.form().sweeps.take_request().is_none());
    }
    let status = "Could not apply the change: the document changed after this form was opened";
    let mut out = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1000., 900.),
            )),
            ..Default::default()
        },
        |ui| w.form().draw(ui, false, status.into()),
    );
    out.textures_delta.clear();
    assert!(painted(&out, status));
    let at = text_at(&out, status);
    let clip = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with("Edit Revolve") => {
                Some(s.clip_rect)
            }
            _ => None,
        })
        .expect("window");
    assert!(clip.contains(at), "status outside the form");
    w.form().finish_session_change();
    assert!(!w.form().active());
    assert!(begin(w.form(), &path, &reading, feature(&reading)));
    w.tell();
    type_angle(&ctx, w.form(), "212.25");
    press_with(&ctx, w.form(), "Apply");
    assert!(
        w.form().sweeps.take_request().is_some(),
        "the owner updates availability after dismissal"
    );
}

#[test]
fn saved_angle_can_be_edited_in_a_dirty_document() {
    let (_root, path, reading) = fixture();
    let mut w = Window::open(&path);
    // Kernel-free accepted model change, through the real session step. The
    // widget gate needs actual dirty state, not a manually set can_apply flag.
    let (tx, rx) = std::sync::mpsc::channel();
    let id = ferritecad_fixtures::expression_slot(
        &reading,
        ferritecad_document::ExpressionSlot::RevolveAngle,
    )
    .object;
    let g = w
        .sessions
        .begin_apply(|ticket, _, _| {
            std::thread::spawn(move || {
                tx.send(ticket.run(|src, _, dst| {
                    std::fs::copy(src, dst).expect("private copy");
                    let mut d = ferritecad_document::Document::open(dst)?;
                    let o = d.object(id)?.expect("Revolve");
                    d.write(|writer| {
                        writer.put_object(id, o.parent, o.ordinal, Some("Changed name"), &o.payload)
                    })?;
                    d.close()
                }))
                .expect("deliver");
            })
        })
        .expect("step");
    assert!(matches!(
        w.sessions.finish_apply(g, rx.recv().expect("result")),
        sessions::Edited::Show(_)
    ));
    w.sessions.bind(sessions::Bind::Staged).expect("bind");
    w.sessions.finish_scene(g, Ok(()));
    assert!(w.sessions.dirty());
    let current = w.sessions.export_path().expect("current");
    let reading = crate::sketch_facts::read(&current).expect("reading");
    w.tell();
    let ctx = egui::Context::default();
    assert!(begin(w.form(), &current, &reading, id));
    assert!(
        w.ready(),
        "dirty document permits editing the saved feature"
    );
    w.tell();
    type_angle(&ctx, w.form(), "212.25");
    press_with(&ctx, w.form(), "Apply");
    assert!(w.form().sweeps.take_request().is_some());
}

pub(crate) fn draft_state(e: &Editor) -> String {
    crate::sweeps::tests::angle_text(&e.sweeps).to_owned()
}
