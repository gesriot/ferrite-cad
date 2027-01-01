// SPDX-License-Identifier: MIT
use super::*;
use crate::restores::Restores;

impl Window {
    pub(crate) fn begin_quit(&mut self) -> bool {
        self.tabs
            .begin_close(&mut self.sessions, &mut self.creates, &mut self.input)
    }

    pub(crate) fn plan(&self) -> Plan {
        plan_close(
            &self.tabs,
            &self.sessions,
            &self.creates,
            &crate::exports::Exports::default(),
            None,
            Language::English,
            Instant::now(),
        )
        .expect("close requested")
    }

    pub(super) fn choose(&mut self, action: Action) {
        self.tabs.answer_close(action, &self.plan());
    }

    pub(crate) fn stop_quit(&mut self) {
        self.choose(Action::Cancel);
        assert!(!self.tabs.quitting());
    }

    pub(super) fn decide_quit(&mut self) {
        self.choose(Action::DiscardAll);
    }

    pub(super) fn end_quit(&mut self, restores: &mut Restores) -> bool {
        if !self.tabs.quitting() {
            return false;
        }
        let Plan::Exit(mode) = self.plan() else {
            return false;
        };
        self.tabs
            .end_window_quit(&mut self.sessions, restores, mode, Language::English)
    }

    pub(super) fn write_tab(&mut self, id: TabId, target: SaveTarget) -> SaveReport {
        let (tx, rx) = mpsc::channel();
        let address = self
            .tabs
            .session_mut(&mut self.sessions, id)
            .expect("tab")
            .begin_save(target, None, |plan, _, cancel| {
                spawn_save(plan, cancel.clone(), move |v| tx.send(v).expect("save"))
            })
            .expect("a save starts");
        assert!(matches!(self.plan(), Plan::Saving { .. }));
        self.tabs
            .saved(&mut self.sessions, address, wait(&rx), Language::English)
            .expect("answer")
    }

    pub(super) fn save_all(&mut self) {
        self.choose(Action::SaveAll);
        while let Plan::SaveNext(id) = self.plan() {
            assert!(self.write_tab(id, SaveTarget::InPlace).published);
        }
        assert_eq!(self.plan(), Plan::Exit(ExitMode::Decided));
    }
}

use crate::close_window::{self, SHORT_OPERATION_GRACE, SLOW_SAVE_THRESHOLD};
use crate::exports::Exports;
use ferritecad_jobs::NewDocument;
use winit::event::WindowEvent;

fn window() -> (tempfile::TempDir, Window) {
    let root = tempfile::tempdir().expect("documents");
    let file = root.path().join("part.fcad");
    plate(&file, 12.);
    let mut w = Window::new(Drawn::Mock, None);
    w.open(&file);
    (root, w)
}

fn later(w: &Window, exports: &Exports) -> Plan {
    plan_close(
        &w.tabs,
        &w.sessions,
        &w.creates,
        exports,
        None,
        Language::English,
        Instant::now() + SHORT_OPERATION_GRACE,
    )
    .expect("close")
}

fn stop(w: &mut Window, exports: &mut Exports) {
    close_window::stop_operation(&mut w.sessions, &mut w.creates, exports, &mut w.input);
}

#[test]
fn window_and_native_quit_share_the_operation_document_and_form_matrix() {
    assert!(close_window::window_request(&WindowEvent::Focused(false)).is_none());
    // AppKit emits the same QuitRequested for Command-Q and Dock Quit.
    for event in [
        close_window::window_request(&WindowEvent::CloseRequested).expect("window close"),
        crate::AppEvent::QuitRequested,
    ] {
        assert!(matches!(event, crate::AppEvent::QuitRequested));
        for dirty in [false, true] {
            for edited in [false, true] {
                let (_root, mut w) = window();
                if dirty {
                    w.apply(17.);
                }
                w.open_extrude_form();
                if edited {
                    w.type_distance(w.feature(), "13x");
                }
                for kind in [
                    Kind::Apply,
                    Kind::Undo,
                    Kind::Redo,
                    Kind::Checkpoint(CheckpointKind::Create),
                    Kind::Checkpoint(CheckpointKind::Restore),
                    Kind::Checkpoint(CheckpointKind::Delete),
                    Kind::Save,
                    Kind::SaveAs,
                ] {
                    let token = CancelToken::new();
                    w.sessions.install_apply(99, token.clone(), None);
                    w.sessions.operation.as_mut().expect("work").kind = kind;
                    assert!(w.begin_quit());
                    assert!(
                        !w.begin_quit(),
                        "repeat must leave the original request in place"
                    );
                    let mut exports = Exports::default();
                    let plan = later(&w, &exports);
                    assert!(
                        plan.modal().is_some(),
                        "a status line alone cannot answer Quit"
                    );
                    if matches!(kind, Kind::Save | Kind::SaveAs) {
                        assert!(matches!(
                            plan,
                            Plan::Saving {
                                offer_at: Some(_),
                                ..
                            }
                        ));
                        w.stop_quit();
                        assert!(!token.is_cancelled());
                        assert!(w.sessions.busy());
                        w.sessions.abandon();
                        assert!(w.begin_quit());
                    } else {
                        assert!(matches!(plan, Plan::Operation { waiting: false, .. }));
                        w.tabs.answer_close(Action::CloseWhenFinished, &plan);
                        assert!(matches!(
                            later(&w, &exports),
                            Plan::Operation { waiting: true, .. }
                        ));
                        stop(&mut w, &mut exports);
                        assert!(token.is_cancelled());
                    }
                    match w.plan() {
                        Plan::Exit(ExitMode::Decided) => assert!(!dirty && !edited),
                        Plan::Review {
                            documents, forms, ..
                        } => {
                            assert!(dirty || edited);
                            assert_eq!(documents.len(), usize::from(dirty));
                            assert_eq!(forms.len(), usize::from(edited));
                        }
                        other => panic!("{other:?}"),
                    }
                    w.stop_quit();
                    assert!(w.creates.sketch.active());
                }
            }
        }
    }
}

#[test]
fn untouched_new_drawing_and_sheet_are_quiet_and_edited_values_are_reported() {
    let (root, mut w) = window();
    assert!(w.begin_new());
    assert!(w.begin_quit());
    assert!(matches!(w.plan(), Plan::Exit(_)));
    w.stop_quit();
    w.answer_new(ferritecad_ui::NewChoice::Cancel);
    let mut drawing = crate::exports::drawing::Form::for_test();
    assert!(w.begin_quit());
    let plan = |form: &crate::exports::drawing::Form| {
        plan_close(
            &w.tabs,
            &w.sessions,
            &w.creates,
            &Exports::default(),
            Some(form),
            Language::Russian,
            Instant::now(),
        )
    };
    assert!(matches!(plan(&drawing), Some(Plan::Exit(_))));
    drawing.set_scale_for_test("3:1");
    assert!(matches!(plan(&drawing),Some(Plan::Review {forms,..}) if forms[0].contains("Чертёж")));
    w.stop_quit();
    w.creates.sketch.sheet.create(Default::default());
    assert!(w.begin_quit());
    assert!(matches!(w.plan(), Plan::Exit(_)));
    w.creates.sketch.sheet.set_title_for_test("Frame");
    assert!(matches!(w.plan(), Plan::Review {forms,..} if forms[0].contains("new drawing sheet")));
    w.creates.sketch.sheet.set_title_for_test("");
    assert!(matches!(w.plan(), Plan::Exit(_)));
    w.creates.sketch.sheet.set_title_for_test("Another");
    w.stop_quit();
    let other = root.path().join("other.fcad");
    plate(&other, 12.);
    w.open(&other);
    assert!(w.begin_quit());
    assert!(matches!(w.plan(), Plan::Review {forms,..} if forms[0].contains("part.fcad")));
}

#[test]
fn wait_for_apply_replans_after_acceptance_and_fast_work_has_no_question() {
    for wait_first in [false, true] {
        let (_root, mut w) = window();
        let (send, receive) = mpsc::channel();
        let change = ferritecad_document::EditChange::constant(
            w.feature(),
            ferritecad_document::ExpressionSlot::ExtrudeDistance,
            23.,
        )
        .expect("edit");
        let address = w
            .sessions
            .apply(
                w.sessions.export_source().expect("open").version(),
                vec![change],
                move |_, result| send.send(result).expect("edit"),
            )
            .expect("apply");
        assert!(w.begin_quit());
        assert!(matches!(w.plan(), Plan::Grace(_)));
        if wait_first {
            let plan = later(&w, &Exports::default());
            w.tabs.answer_close(Action::CloseWhenFinished, &plan);
        }
        let Edited::Show(path) = w.sessions.finish_apply(address, wait(&receive)) else {
            panic!("show")
        };
        w.show_staged(address, path);
        assert!(matches!(w.plan(), Plan::Review {documents, ..} if documents == ["part.fcad"]));
    }
}

#[test]
fn save_all_after_stop_writes_the_accepted_snapshot_while_the_worker_is_still_blocked() {
    let (root, mut w) = window();
    w.apply(17.);
    let (send, receive) = mpsc::channel::<()>();
    let address = w
        .sessions
        .begin_apply(|_, _, _| {
            std::thread::spawn(move || {
                receive
                    .recv_timeout(Duration::from_secs(10))
                    .expect("unblocked after save");
            })
        })
        .expect("apply");
    assert!(w.begin_quit());
    stop(&mut w, &mut Exports::default());
    w.save_all();
    assert_eq!(height_of(&root.path().join("part.fcad")), 17.);
    send.send(()).expect("worker still alive");
    assert_eq!(
        w.sessions.finish_apply(address, Err(CadError::Cancelled)),
        Edited::Ignore
    );
}

#[test]
fn second_save_conflict_stays_open_preserves_files_and_stops_the_queue() {
    let (root, mut w) = window();
    let a = w.sessions.tab();
    w.apply(17.);
    let b_path = root.path().join("second.fcad");
    let c_path = root.path().join("third.fcad");
    plate(&b_path, 11.);
    plate(&c_path, 10.);
    w.open(&b_path);
    let b = w.sessions.tab();
    w.apply(18.);
    w.open(&c_path);
    let c = w.sessions.tab();
    w.apply(19.);
    w.open_extrude_form();
    w.type_distance(w.feature(), " 20x ");
    let replaced = root.path().join("replacement.fcad");
    plate(&replaced, 29.);
    std::fs::copy(&replaced, &b_path).expect("another save");
    let before = std::fs::read(&b_path).expect("external file");
    assert!(w.begin_quit());
    w.choose(Action::SaveAll);
    assert_eq!(w.plan(), Plan::SaveNext(a));
    assert!(w.write_tab(a, SaveTarget::InPlace).published);
    assert_eq!(w.plan(), Plan::SaveNext(b));
    assert!(!w.write_tab(b, SaveTarget::InPlace).published);
    assert!(
        matches!(w.plan(),Plan::Review {error:Some(reason),documents,forms} if reason.contains("changed on disk") && documents == ["second.fcad","third.fcad"] && forms.len()==1)
    );
    assert_eq!(w.sessions.tab(), c);
    assert_eq!(w.tabs.order(), [a, b, c]);
    assert_eq!(height_of(&root.path().join("part.fcad")), 17.);
    assert!(!w.hidden(a).dirty());
    assert_eq!(std::fs::read(b_path).expect("preserved"), before);
    assert_eq!(height_of(&c_path), 10.);
    assert_eq!(height_of(&w.hidden(b).export_path().expect("B")), 18.);
    assert_eq!(height_of(&w.sessions.export_path().expect("C")), 19.);
    w.stop_quit();
    assert!(w.creates.sketch.active());
}

#[test]
fn slow_save_keeps_recovery_but_discard_retires_it_before_process_exit() {
    for keep in [true, false] {
        let root = tempfile::tempdir().expect("root");
        let store = RecoveryStore::open(&root.path().join("copies")).expect("store");
        let mut w = Window::new(Drawn::Mock, Some(&store));
        w.create(NewDocument::Empty).expect("new");
        assert!(matches!(
            settled(&w.sessions),
            Some(RecoveryStatus::Written { .. })
        ));
        if keep {
            w.sessions
                .begin_save(
                    SaveTarget::As(root.path().join("new.fcad")),
                    None,
                    |_, _, _| std::thread::spawn(|| {}),
                )
                .expect("save");
        }
        assert!(w.begin_quit());
        if keep {
            let plan = w.plan();
            w.tabs.answer_close(Action::CloseWithoutWaiting, &plan);
            assert!(matches!(
                w.plan(),
                Plan::Saving {
                    offer_at: Some(_),
                    ..
                }
            ));
            let slow = plan_close(
                &w.tabs,
                &w.sessions,
                &w.creates,
                &Exports::default(),
                None,
                Language::English,
                Instant::now() + SLOW_SAVE_THRESHOLD,
            )
            .expect("saving");
            w.tabs.answer_close(Action::CloseWithoutWaiting, &slow);
            assert_eq!(w.plan(), Plan::Exit(ExitMode::WithoutWaiting));
        } else {
            w.decide_quit();
        }
        assert!(w.end_quit(&mut Restores::default()));
        let mut workers = close_window::Workers::new();
        w.sessions.shutdown(&mut workers);
        w.tabs.shutdown(&mut workers);
        assert!(close_window::shutdown::wait_bounded(
            &workers,
            Instant::now() + Duration::from_secs(2)
        ));
        assert_eq!(
            store.list().expect("restart").recoverable().count(),
            usize::from(keep)
        );
    }
}

#[test]
fn create_and_export_can_be_abandoned_with_dirty_tabs_and_edited_forms() {
    for dirty in [true, false] {
        for edited in [true, false] {
            let (root, mut w) = window();
            if dirty {
                w.apply(22.);
            }
            assert!(w.begin_new());
            if edited {
                w.creates.form().expect("new").height = "23".into();
            }
            let held = crate::creates::tests::hold_creation(
                &mut w.creates,
                &mut w.input,
                w.private.path(),
                NewDocument::Empty,
                true,
            );
            held.at_barrier();
            let mut exports = Exports::default();
            assert!(w.begin_quit());
            assert!(
                matches!(later(&w,&exports),Plan::Operation { description,.. } if description.contains("Create document"))
            );
            stop(&mut w, &mut exports);
            let (generation, result) = held.finish();
            assert!(
                crate::creates::finish_create(&mut w.creates, &mut w.input, generation, result)
                    .is_none()
            );
            let expected = w.plan();
            assert_eq!(matches!(expected, Plan::Review { .. }), dirty || edited);
            w.stop_quit();
            let path = root.path().join("part.fcad");
            let generation = crate::exports::begin_export(
                &mut exports,
                &mut w.input,
                Some(&path),
                Some(root.path().join("out.fbx")),
                |_, _, _, _| std::thread::spawn(|| {}),
            )
            .expect("export");
            assert!(w.begin_quit());
            assert!(
                matches!(later(&w,&exports),Plan::Operation { description,.. } if description.contains("Export"))
            );
            stop(&mut w, &mut exports);
            assert!(!crate::exports::finish_export(
                &mut exports,
                &mut w.input,
                generation,
                Err(CadError::Cancelled)
            ));
            assert_eq!(later(&w, &exports), expected);
            exports.stop_all();
            w.creates.stop_all();
        }
    }
}

#[test]
fn open_restore_recovery_switch_drag_stl_and_replace_do_not_hold_close() {
    let (root, mut w) = window();
    let first = w.sessions.tab();
    let other = root.path().join("other.fcad");
    plate(&other, 10.);
    w.open(&other);
    let (generation, rx) = w.begin_switch(first, None);
    let mut loads = crate::Loads::default();
    let load = Window::begin_load(&mut loads, &other);
    let mut restores = Restores::default();
    restores.listed(Ok(Some(crate::last_tabs::LastTabs {
        paths: vec![other.clone()],
        active: Some(0),
    })));
    assert!(restores.begin());
    let store = RecoveryStore::open(&root.path().join("records")).expect("store");
    let record = store.create_record().expect("record");
    let mut recoveries = crate::recoveries::Recoveries::new(Ok(store));
    let recovery = recoveries
        .begin(record.id(), |_, _| std::thread::spawn(|| {}))
        .expect("recover");
    let mut exports = Exports::default();
    let body = ferritecad_jobs::StlBody {
        id: ObjectId::new(),
        name: None,
    };
    assert!(exports.ask_stl(&other, vec![body], &mut w.input));
    w.input.handle(
        ferritecad_ui::ViewportEvent::PointerMoved { x: 10., y: 10. },
        false,
    );
    w.input.handle(
        ferritecad_ui::ViewportEvent::PointerPressed(ferritecad_ui::PointerButton::Primary),
        false,
    );
    assert!(w.begin_quit());
    close_window::dismiss_transient(
        &mut Default::default(),
        &mut restores,
        &mut loads,
        &mut recoveries,
        &mut exports,
    );
    assert!(!recoveries.accepts(recovery));
    assert!(!restores.running() && !loads.accepts(load) && !exports.configuring_stl());
    assert!(!w.sessions.busy());
    assert!(w.deliver_switch(generation, wait(&rx), Ok(())).is_none());
    assert!(matches!(w.plan(), Plan::Exit(_)));
    w.stop_quit();
    let destination = root.path().join("out.fbx");
    std::fs::write(&destination, b"old").expect("destination");
    crate::exports::begin_export(
        &mut exports,
        &mut w.input,
        Some(&other),
        Some(destination.clone()),
        |_, _, _, _| panic!("no write"),
    );
    assert!(exports.pending().is_some());
    close_window::dismiss_transient(
        &mut Default::default(),
        &mut restores,
        &mut loads,
        &mut recoveries,
        &mut exports,
    );
    assert!(exports.pending().is_none());
    assert_eq!(std::fs::read(destination).expect("file"), b"old");
    loads.stop_all();
    recoveries.stop_all();
}

#[test]
fn each_untitled_tab_gets_its_own_save_as_and_cancelling_keeps_the_first_file() {
    let root = tempfile::tempdir().expect("directory");
    let mut w = Window::new(Drawn::Mock, None);
    w.create(NewDocument::Empty).expect("first");
    let first = w.sessions.tab();
    w.create(NewDocument::Empty).expect("second");
    let second = w.sessions.tab();
    assert!(w.begin_quit());
    w.choose(Action::SaveAll);
    assert_eq!(w.plan(), Plan::SaveNext(first));
    let a = root.path().join("first.fcad");
    assert!(w.write_tab(first, SaveTarget::As(a.clone())).published);
    assert_eq!(w.plan(), Plan::SaveNext(second));
    w.tabs.save_error(
        &w.sessions,
        second,
        Language::English,
        ferritecad_jobs::SaveFailureKind::Cancelled,
        "",
    );
    assert!(
        matches!(w.plan(), Plan::Review { documents, error: Some(reason), .. }
        if documents.len() == 1 && reason.contains(&documents[0]) && reason.contains("cancelled"))
    );
    w.stop_quit();
    assert!(a.is_file() && !w.hidden(first).dirty());
    assert!(w.sessions.dirty());
    assert!(w.begin_quit());
    w.choose(Action::SaveAll);
    assert_eq!(w.plan(), Plan::SaveNext(second));
    let b = root.path().join("second.fcad");
    assert!(w.write_tab(second, SaveTarget::As(b.clone())).published);
    assert!(b.is_file());
    assert_eq!(w.plan(), Plan::Exit(ExitMode::Decided));
}

#[test]
fn cancelling_close_during_a_hidden_save_keeps_the_worker_and_routes_its_reply() {
    let (root, mut w) = window();
    w.apply(16.);
    let first = w.sessions.tab();
    let second = root.path().join("shown.fcad");
    plate(&second, 10.);
    w.open(&second);
    let shown = w.sessions.tab();
    assert!(w.begin_quit());
    w.choose(Action::SaveAll);
    assert_eq!(w.plan(), Plan::SaveNext(first));
    let (tx, rx) = mpsc::channel();
    let address = w
        .tabs
        .session_mut(&mut w.sessions, first)
        .expect("hidden")
        .begin_save(SaveTarget::InPlace, None, |plan, _, cancel| {
            spawn_save(plan, cancel.clone(), move |v| tx.send(v).expect("save"))
        })
        .expect("started");
    w.stop_quit();
    assert!(w.tabs.saving_hidden_tab());
    assert!(w.tabs.close(&mut w.sessions, first).is_err());
    assert!(
        w.tabs
            .saved(&mut w.sessions, address, wait(&rx), Language::English)
            .expect("reply")
            .published
    );
    assert!(!w.tabs.saving_hidden_tab() && !w.hidden(first).dirty());
    assert_eq!(w.sessions.tab(), shown);
    assert_eq!(height_of(&root.path().join("part.fcad")), 16.);
    assert!(!w.tabs.quitting());
}
