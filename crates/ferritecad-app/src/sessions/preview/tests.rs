// SPDX-License-Identifier: MIT
use super::*;
use crate::sessions::tests::tabs::{Drawn, Window, plate};
use crate::sketch_mode::tests::{
    widgets::{Ui, text},
    window::{apply, open, version},
};
use ferritecad_document::{Document, ExpressionSlot};
use ferritecad_jobs::EditRequest;
use ferritecad_viewport::RenderSnapshot;
use std::sync::mpsc;

pub(crate) fn receive(s: &mut Sessions, input: Request) -> (Address, Result<ProducedStep>) {
    let now = Instant::now();
    let deadline = s
        .preview(Some(input), now, |_, _| panic!("debounce"))
        .expect("timer");
    assert_eq!(deadline, now + DELAY);
    let trial = s.trial.as_ref().expect("draft");
    let input = Request {
        expected: trial.input.expected,
        changes: trial.input.changes.clone(),
    };
    let (tx, rx) = mpsc::channel();
    s.preview(Some(input), deadline, move |id, result| {
        tx.send((id, result)).expect("receiver")
    });
    rx.recv_timeout(Duration::from_secs(60)).expect("owner")
}

pub(crate) fn compute(w: &mut Window, ui: &mut Ui) -> Option<RenderSnapshot> {
    ui.settle(w);
    let input = ui.preview.take().expect("valid changed form");
    let (id, result) = receive(&mut w.sessions, input);
    w.sessions
        .finish_preview(id, result, |scene| Ok(scene.snapshot.clone()))
}

/// Uses the same widgets and owner as Apply, including a real Cancel click.
pub(crate) fn cancel_changed(w: &mut Window, ui: &mut Ui) {
    cancel_using(w, ui, "Cancel");
}
pub(crate) fn cancel_using(w: &mut Window, ui: &mut Ui, cancel: &str) {
    let source = w.sessions.export_source().expect("accepted");
    let path = w.sessions.logical_path().expect("file").to_owned();
    let bytes = std::fs::read(&path).expect("file");
    let private = std::fs::read(source.path()).expect("accepted copy");
    let original = w.picture(source.path()).expect("cold").snapshot;
    let history = (
        w.sessions.dirty(),
        w.sessions.can_undo(),
        w.sessions.can_redo(),
    );
    let candidate = compute(w, ui).unwrap_or_else(|| panic!("{:?}", w.sessions.preview_feedback()));
    assert_ne!(candidate, original);
    assert!(w.sessions.shown_preview().is_some());
    assert_eq!(version(w), source.version());
    assert_eq!(
        (
            w.sessions.dirty(),
            w.sessions.can_undo(),
            w.sessions.can_redo()
        ),
        history
    );
    assert_eq!(std::fs::read(source.path()).expect("preview"), private);
    assert_eq!(std::fs::read(&path).expect("preview"), bytes);
    ui.press(w, cancel, true);
    ui.settle(w);
    assert!(ui.preview.is_none());
    w.sessions
        .preview(ui.preview.take(), Instant::now(), |_, _| panic!("cancel"));
    assert!(w.sessions.shown_preview().is_none());
    assert_eq!(version(w), source.version());
    assert_eq!(w.picture(source.path()).expect("cold").snapshot, original);
    assert_eq!(std::fs::read(source.path()).expect("cancel"), private);
    assert_eq!(std::fs::read(&path).expect("cancel"), bytes);
}

fn height(w: &Window, value: f64) -> Request {
    let feature = w
        .scene
        .edit_source
        .as_ref()
        .expect("source")
        .expression_slots
        .iter()
        .find(|s| s.slot == ExpressionSlot::ExtrudeDistance)
        .expect("extrusion")
        .object;
    Request {
        expected: version(w),
        changes: vec![
            EditChange::constant(feature, ExpressionSlot::ExtrudeDistance, value).expect("height"),
        ],
    }
}

pub(crate) fn prepared(w: &mut Window, value: f64) -> (Address, Result<ProducedStep>) {
    let input = height(w, value);
    receive(&mut w.sessions, input)
}

fn ready(w: &mut Window, value: f64) -> RenderSnapshot {
    let (address, answer) = prepared(w, value);
    w.sessions
        .finish_preview(address, answer, |s| Ok(s.snapshot.clone()))
        .expect("ready")
}

#[test]
fn preview_latest_input_wins_even_when_an_old_success_arrives_late() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("plate.fcad");
    plate(&path, 10.);
    let mut w = open(&path, Drawn::Mock);
    let input = height(&w, 1.);
    let (old, late) = receive(&mut w.sessions, input);
    assert!(late.is_ok());
    let Phase::Computing(cancel) = &w.sessions.trial.as_ref().expect("computing").phase else {
        panic!("first request")
    };
    let cancel = cancel.clone();
    let now = Instant::now();
    let next = height(&w, 12.);
    w.sessions
        .preview(Some(next), now, |_, _| panic!("12 dispatched"));
    assert!(cancel.is_cancelled());
    let token = w.sessions.trial.as_ref().expect("waiting").address;
    let final_input = height(&w, 120.);
    let (current, result) = receive(&mut w.sessions, final_input);
    assert_ne!(token, current);
    assert!(
        w.sessions
            .finish_preview::<()>(old, late, |_| panic!("stale upload"))
            .is_none()
    );
    let selected = w
        .sessions
        .finish_preview(current, result, |s| Ok(s.snapshot.clone()))
        .expect("latest");
    assert_eq!(selected.bounds().expect("plate").1[2], 120.);
    assert_eq!(w.sessions.shown_preview(), Some(&height(&w, 120.)));
    assert!(!w.sessions.dirty());
    assert!(!w.sessions.can_undo());
}

#[test]
fn preview_apply_reuses_the_candidate_and_matches_a_fresh_apply() {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return;
    }
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("plate.fcad");
    plate(&path, 10.);
    let mut w = open(&path, Drawn::Native);
    let mut plain = open(&path, Drawn::Native);
    let candidate = ready(&mut w, 12.);
    let trial = w.sessions.trial.as_ref().expect("trial").address;
    let input = height(&w, 12.);
    let request = EditRequest {
        source: path.clone(),
        destination: PathBuf::new(),
        expected: input.expected,
        changes: input.changes,
    };
    assert!(apply(&mut w, request.clone()));
    assert_eq!(w.sessions.issued, trial.generation);
    assert!(apply(&mut plain, request.clone()));
    let a = w.sessions.export_source().expect("previewed");
    let b = plain.sessions.export_source().expect("plain");
    let objects = |p: &Path| {
        Document::open_read_only(p)
            .expect("cold")
            .objects()
            .expect("objects")
    };
    assert_eq!(objects(a.path()), objects(b.path()));
    assert_eq!(w.picture(a.path()).expect("cold").snapshot, candidate);
    assert_eq!(plain.picture(b.path()).expect("cold").snapshot, candidate);
    let EditChange::SetExpression { object, .. } = request.changes[0] else {
        panic!("height")
    };
    for window in [&mut w, &mut plain] {
        crate::feature_parity::compare(window, &path, &request.changes, object, 6, 80. * 40. * 12.)
            .expect("cold CLI parity");
    }
    w.step(true);
    assert_eq!(version(&w), input.expected);
}

#[test]
fn preview_lifetime_follows_the_active_tab_and_never_records_recovery() -> Result<()> {
    use crate::tabs::QuitStep;
    use ferritecad_jobs::{RecoveryStore, SaveTarget};
    fn files(root: &Path) -> std::io::Result<std::collections::BTreeMap<PathBuf, Vec<u8>>> {
        let mut contents = std::collections::BTreeMap::new();
        for item in std::fs::read_dir(root)? {
            let path = item?.path();
            if path.is_dir() {
                contents.extend(files(&path)?);
            } else if path.file_name().is_some_and(|name| name != "lease") {
                // Windows enforces the recorder's exclusive lock on its lease.
                // Only the manifest and the private document are recovery data.
                contents.insert(path.clone(), std::fs::read(path)?);
            }
        }
        Ok(contents)
    }
    let dir = tempfile::tempdir()?;
    let first = dir.path().join("first.fcad");
    let second = dir.path().join("second.fcad");
    plate(&first, 10.);
    plate(&second, 20.);
    let root = tempfile::tempdir()?;
    let store = RecoveryStore::open(root.path())?;
    let mut w = Window::new(Drawn::Mock, Some(&store));
    w.open(&first);
    let tab = w.sessions.tab();
    let initial = version(&w);
    w.apply(13.);
    let accepted = version(&w);
    let deadline = Instant::now() + Duration::from_secs(60);
    while !w.sessions.recovery_settled() {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    let crash = files(root.path())?;
    assert!(
        crash
            .values()
            .any(|bytes| bytes.starts_with(b"SQLite format 3"))
    );
    ready(&mut w, 16.);
    assert!(w.sessions.recovery_settled());
    assert_eq!(files(root.path())?, crash);
    assert!(w.save(SaveTarget::InPlace).published);
    assert!(w.sessions.trial.is_none());
    assert_eq!(version(&w), accepted);
    assert_eq!(
        w.picture(&first)?.edit_source.expect("file").version,
        accepted
    );
    ready(&mut w, 17.);
    w.step(true);
    assert!(w.sessions.trial.is_none());
    assert_eq!(version(&w), initial);
    w.step(false);
    w.open(&second);
    let other = w.sessions.tab();
    ready(&mut w, 22.);
    w.switch(tab);
    assert!(w.sessions.trial.is_none());
    assert_eq!(version(&w), accepted);
    w.switch(other);
    assert!(w.sessions.trial.is_none());
    ready(&mut w, 23.);
    assert_eq!(w.close(other)?, Some(tab));
    assert!(w.sessions.trial.is_none());
    w.switch(tab);
    ready(&mut w, 24.);
    w.tabs.begin_quit();
    assert_eq!(w.tabs.quit_step(&w.sessions, false), QuitStep::Exit);
    w.sessions.stop_all();
    assert!(w.sessions.trial.is_none());
    Ok(())
}

#[test]
fn preview_reports_a_calculation_only_after_one_is_scheduled() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("plate.fcad");
    plate(&path, 10.);
    let mut w = open(&path, Drawn::Mock);
    let shown = |w: &Window| {
        let input = height(w, 20.);
        let mut out = egui::Context::default().run_ui(Default::default(), |ui| {
            w.sessions.preview_feedback().draw(ui, &input, false);
        });
        out.textures_delta.clear();
        text(&out)
    };
    w.sessions.hold_stale_draft();
    let input = height(&w, 20.);
    let now = Instant::now();
    assert!(
        w.sessions
            .preview(Some(input), now, |_, _| panic!("stale"))
            .is_none()
    );
    assert!(shown(&w).is_empty());
    w.sessions.release_stale_draft();
    let input = height(&w, 20.);
    let deadline = w.sessions.preview(Some(input), now, |_, _| panic!("early"));
    assert!(deadline.is_some());
    assert_eq!(shown(&w), ["Calculating preview…"]);
    let ctx = egui::Context::default();
    w.sessions.status.clear();
    let (line, other) = w.sessions.activity_rows(&ctx, "plate.fcad");
    assert!(line.contains("plate.fcad") && line.contains("Calculating preview"));
    assert!(other.is_empty());
    w.sessions.cancel_preview();
    let (line, other) = w.sessions.activity_rows(&ctx, "plate.fcad");
    assert_eq!(line, "plate.fcad");
    assert!(other.is_empty());
}

#[test]
fn preview_upload_failure_leaves_the_accepted_scene_and_can_retry() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    plate(&path, 10.);
    let mut w = open(&path, Drawn::Mock);
    let accepted = version(&w);
    let mut picture = Some(ready(&mut w, 15.));
    let next = height(&w, 20.);
    let keep = |w: &Window, picture: &mut Option<RenderSnapshot>| {
        w.sessions
            .preview_feedback()
            .retain_picture(picture, Some(&next));
    };
    keep(&w, &mut picture);
    assert!(
        picture.is_some(),
        "typing must not flash the accepted model"
    );
    let now = Instant::now();
    let deadline = w
        .sessions
        .preview(Some(height(&w, 20.)), now, |_, _| panic!("early"))
        .expect("timer");
    keep(&w, &mut picture);
    assert!(picture.is_some(), "debounce");
    assert!(w.sessions.shown_preview().is_none());
    let (tx, rx) = mpsc::channel();
    w.sessions
        .preview(Some(height(&w, 20.)), deadline, move |id, result| {
            tx.send((id, result)).expect("receiver")
        });
    keep(&w, &mut picture);
    assert!(picture.is_some(), "computing");
    assert!(w.sessions.promote(next.expected, &next.changes).is_none());
    let (id, step) = rx.recv_timeout(Duration::from_secs(60)).expect("owner");
    assert!(
        w.sessions
            .finish_preview::<()>(id, step, |_| Err(CadError::input("upload refused")))
            .is_none()
    );
    keep(&w, &mut picture);
    assert!(
        picture.is_none(),
        "a refusal must clear the previous picture"
    );
    let Feedback::Failed(_, reason) = w.sessions.preview_feedback() else {
        panic!("missing refusal")
    };
    assert!(reason.text.contains("upload refused"));
    assert!(w.sessions.shown_preview().is_none());
    ready(&mut w, 21.);
    assert_eq!(version(&w), accepted);
    assert!(!w.sessions.dirty());
    Ok(())
}

#[test]
fn preview_cut_cancel() -> ferritecad_types::Result<()> {
    if !crate::feature_parity::native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("stock.fcad");
    plate(&path, 10.);
    let mut w = open(&path, Drawn::Native);
    let source = w.scene.edit_source.as_ref().expect("source");
    assert!(
        w.creates
            .sketch
            .cuts
            .begin(&path, source, source.cut_bodies[0].body)
    );
    let mut ui = Ui::new(&mut w);
    for (label, value) in [
        ("Centre X (mm):", "20"),
        ("Centre Y (mm):", "20"),
        ("Radius (mm):", "4"),
        ("Depth (mm):", "5"),
    ] {
        ui.type_beside(&mut w, label, value);
    }
    cancel_using(&mut w, &mut ui, "Cancel");
    Ok(())
}

#[test]
fn measurement_follows_the_displayed_preview_and_cancel() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    plate(&path, 10.);
    let mut w = open(&path, Drawn::Native);
    let picture = ready(&mut w, 16.);
    let scene = w.sessions.displayed_trial().expect("trial");
    let ferritecad_scene::SceneItem::Body(body) = scene.catalogue[0].item else {
        panic!("body")
    };
    let next = height(&w, 17.);
    let picks = (0..picture.face_count())
        .filter_map(|n| {
            let face = picture.face_of(0, n)?;
            let (lo, hi) = picture.bounds_of_face(face)?;
            if hi[2] - lo[2] > 1e-6 {
                return None;
            }
            let name = scene.faces.of(face, &picture).first()?;
            Some(ferritecad_scene::ElementRef::Native(
                ferritecad_eval::MeasureTarget {
                    body,
                    entity: Some((name.feature, name.kind, name.digest)),
                },
            ))
        })
        .collect::<Vec<_>>();
    assert_eq!(picks.len(), 2);
    let nav = w.tabs.model_navigation(w.sessions.tab());
    nav.picture = true;
    w.sessions.measure_pick(Some(picks[0]), false, nav);
    assert!(w.sessions.measure_pick(Some(picks[1]), true, nav));
    let ctx = egui::Context::default();
    for expected in ["16 mm", "10 mm"] {
        for _ in 0..2000 {
            w.sessions.measure_selection(&w.scene, &picture, nav, &ctx);
            if nav.dimension.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(nav.dimension.as_ref().expect("height").minimum, expected);
        if expected == "16 mm" {
            w.sessions.preview(
                Some(Request {
                    expected: next.expected,
                    changes: next.changes.clone(),
                }),
                Instant::now(),
                |_, _| panic!("debounce"),
            );
            w.sessions.measure_selection(&w.scene, &picture, nav, &ctx);
            assert!(nav.dimension.is_none());
            assert_eq!(nav.measurement_status.as_deref(), Some("Measuring…"));
        }
        w.sessions.cancel_preview();
    }
    Ok(())
}

#[test]
fn long_preview_keeps_the_picture_and_stops_reporting_on_cancel() {
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("plate.fcad");
    plate(&path, 10.);
    let mut w = open(&path, Drawn::Mock);
    let ctx = egui::Context::default();
    let accepted = w.sessions.status.clone();
    let mut picture = Some(ready(&mut w, 20.));
    let input = height(&w, 30.);
    let start = Instant::now() - Duration::from_secs(3);
    let due = w
        .sessions
        .preview(Some(input.clone()), start, |_, _| panic!("early"))
        .expect("timer");
    w.sessions
        .preview_feedback()
        .retain_picture(&mut picture, Some(&input));
    assert!(picture.is_some());
    let (tx, rx) = mpsc::channel();
    w.sessions
        .preview(Some(input.clone()), due, move |id, reply| {
            tx.send((id, reply)).expect("deliver")
        });
    w.sessions
        .preview_feedback()
        .retain_picture(&mut picture, Some(&input));
    assert_eq!(
        picture
            .as_ref()
            .and_then(|p| p.bounds())
            .expect("preview")
            .1[2],
        20.
    );
    let line = w.sessions.activity_line(&ctx);
    assert!(line.starts_with("Calculating preview… ") && line.ends_with(" s"));
    let Phase::Computing(cancel) = &w.sessions.trial.as_ref().expect("trial").phase else {
        panic!("computing")
    };
    let token = cancel.clone();
    w.sessions.cancel_preview();
    assert!(token.is_cancelled());
    assert_eq!(
        w.sessions.activity_line(&ctx),
        accepted.as_str(ferritecad_ui::Language::English)
    );
    let (id, reply) = rx.recv().expect("worker reply");
    assert!(
        w.sessions
            .finish_preview::<()>(id, reply, |_| panic!("late upload"))
            .is_none()
    );
    w.sessions
        .preview_feedback()
        .retain_picture(&mut picture, None);
    assert!(picture.is_none());
}
