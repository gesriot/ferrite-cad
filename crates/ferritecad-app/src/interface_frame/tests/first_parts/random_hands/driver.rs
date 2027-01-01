// SPDX-License-Identifier: MIT
//! Feed the same window a second action before delivering an edit reply.
use super::*;
use crate::tabs::{CloseStep, Opening, TabId};
use ferritecad_jobs::{ProducedStep, SaveTarget};
use ferritecad_ui::TabChoice;
use sessions::Bind;

pub(super) struct Driver {
    pub lesson: Lesson,
    pub size: (u32, u32),
    pub checks: invariants::Checks,
    pending: Option<(
        sessions::Address,
        mpsc::Receiver<ferritecad_types::Result<ProducedStep>>,
    )>,
    last_save: Option<PathBuf>,
    saves: usize,
    pub edits: usize,
    pub confirmation: Option<commands::Confirmation>,
    pub clicks: Vec<String>,
}

impl Driver {
    pub fn new(lesson: Lesson) -> Self {
        lesson.frame.ctx.enable_accesskit();
        Self {
            lesson,
            size: SIZE,
            checks: Default::default(),
            pending: None,
            last_save: None,
            saves: 0,
            edits: 0,
            confirmation: None,
            clicks: Vec::new(),
        }
    }

    fn can_leave(&self) -> bool {
        let w = &self.lesson.frame.window;
        can_leave_tab(
            &w.creates,
            &Loads::default(),
            &self.lesson.exports,
            &w.sessions,
            &w.input,
        )
    }

    fn submit(&mut self, version: ferritecad_document::DocumentVersion, changes: Vec<EditChange>) {
        let w = &mut self.lesson.frame.window;
        if !numeric::can_apply(
            &w.creates,
            &Loads::default(),
            &self.lesson.exports,
            &w.sessions,
        ) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        if let Some(address) = w.sessions.apply(version, changes, move |_, v| {
            let _ = tx.send(v);
        }) {
            assert!(self.pending.replace((address, rx)).is_none());
        }
    }

    fn publish(&mut self, address: sessions::Address, path: PathBuf) {
        let f = &mut self.lesson.frame;
        let (tx, rx) = mpsc::channel();
        f.window.sessions.draw_staged(address, move |v| {
            let _ = tx.send(v);
        });
        let scene = rx
            .recv_timeout(limit())
            .expect("picture timeout")
            .expect("picture");
        f.snapshot = install(&mut f.window, &path, scene, Bind::Staged);
        assert!(f.window.sessions.finish_scene(address, Ok(())));
    }

    fn deliver(&mut self) {
        let Some((address, rx)) = self.pending.take() else {
            return;
        };
        let reply = rx.recv_timeout(limit()).expect("worker timeout");
        let expected = reply.as_ref().map(ProducedStep::version).ok();
        let s = &mut self.lesson.frame.window.sessions;
        let result = s.finish_apply(address, reply);
        let accepted = matches!(result, sessions::Edited::Show(_));
        match result {
            sessions::Edited::Show(path) => {
                self.publish(address, path);
                assert_eq!(
                    self.lesson
                        .frame
                        .window
                        .sessions
                        .export_source()
                        .map(|s| s.version()),
                    expected,
                    "accepted edit lost"
                );
                self.edits += 1;
            }
            sessions::Edited::NoChange | sessions::Edited::Failed => {}
            other => panic!("edit reply {other:?}"),
        }
        let lang = ferritecad_ui::Language::of(&self.lesson.frame.ctx);
        let w = &mut self.lesson.frame.window;
        w.creates.sketch.parameters.finished(
            address,
            accepted,
            w.scene.edit_source.as_ref(),
            w.sessions.outcome(lang),
        );
    }

    pub fn waiting(&self) -> bool {
        self.pending.is_some()
            || sketch_mode::tests::window::solving(&self.lesson.frame.window)
            || self.lesson.visible().iter().any(|(s, _)| {
                matches!(
                    *s,
                    "Building drawing…"
                        | "Построение чертежа…"
                        | "Reading STEP…"
                        | "Чтение STEP…"
                        | "Reading outline…"
                        | "Чтение контура…"
                        | "Checking gaps…"
                        | "Проверка разрывов…"
                        | "Joining curves…"
                        | "Соединение кривых…"
                )
            })
    }

    pub fn settle(&mut self) {
        let start = Instant::now();
        for _ in 0..2 {
            self.deliver();
            self.frame(vec![]);
        }
        while self.waiting() {
            assert!(start.elapsed() < limit(), "window timeout");
            self.deliver();
            std::thread::sleep(Duration::from_millis(2));
            self.frame(vec![]);
        }
    }

    pub fn history(&mut self, undo: bool) {
        let w = &mut self.lesson.frame.window;
        let editable = sketch_mode::input_editable(&w.creates, &w.sessions);
        if w.creates
            .sketch
            .viewport
            .take_history(&mut w.input, undo, editable)
        {
            return;
        }
        if !w.creates.busy()
            && let Some((address, path)) = w.sessions.begin_move(undo)
        {
            self.publish(address, path);
        }
    }

    pub fn switch(&mut self, tab: TabId) {
        if !self.can_leave() {
            return;
        }
        let f = &mut self.lesson.frame;
        let w = &mut f.window;
        let (tx, rx) = mpsc::channel();
        if let Ok(id) = w
            .tabs
            .begin_live_switch(&mut w.sessions, tab, None, move |_, v| {
                let _ = tx.send(v);
            })
        {
            let path = w.tabs.switch_path(id).expect("target");
            let scene = rx
                .recv_timeout(limit())
                .expect("switch timeout")
                .expect("tab");
            f.snapshot = install(w, &path, scene, Bind::Switch(id));
            w.tabs.end_switch(&mut w.sessions, id, &Ok(()));
            assert_eq!(w.sessions.tab(), tab);
        }
    }

    pub fn close(&mut self, tab: TabId) {
        if !self.can_leave() {
            return;
        }
        let w = &mut self.lesson.frame.window;
        match w
            .tabs
            .close_step(&w.sessions, tab, crate::form_open(&w.creates.sketch))
        {
            Some(CloseStep::Show) => {
                self.switch(tab);
                self.close(tab);
            }
            Some(CloseStep::Form) => {
                let id = crate::ask_form_close(
                    &mut w.tabs,
                    &w.sessions,
                    &mut w.creates,
                    &Loads::default(),
                    &self.lesson.exports,
                    &w.input,
                )
                .expect("form question");
                assert_eq!(
                    w.tabs.form_close_question(&w.sessions).expect("question").0,
                    id
                );
                assert!(
                    w.tabs
                        .cancel_form_close(&mut w.sessions, id, &mut w.creates.sketch)
                );
            }
            Some(CloseStep::Ask) => assert_eq!(
                w.sessions.replacing(Some(sessions::UnsavedChoice::Cancel)),
                sessions::Replace::Stay
            ),
            Some(CloseStep::Now) => {
                let active = w.sessions.tab() == tab;
                if let Some(next) = w.close(tab).expect("clean tab") {
                    self.switch(next);
                } else if active {
                    self.lesson.frame.snapshot = Arc::new(SnapshotBuilder::new().build());
                }
            }
            None => {}
        }
    }

    pub fn open(&mut self, saved: bool) {
        if !self.can_leave() {
            return;
        }
        let l = &mut self.lesson;
        let path = self
            .last_save
            .clone()
            .filter(|_| saved)
            .unwrap_or_else(|| l.files.path().join("plate.fcad"));
        if !path.exists() {
            crate::sessions::tests::tabs::plate(&path, 12.);
        }
        let w = &mut l.frame.window;
        match w.tabs.opening(&w.sessions, &path) {
            Opening::Load => {
                let (scene, session) =
                    sessions::open_for_view(w.private.path(), &path, &OperationContext::default())
                        .expect("open");
                let path = session.current().path().to_owned();
                l.frame.snapshot = install(w, &path, scene, Bind::Open(Box::new(session)));
            }
            Opening::Show(tab) => self.switch(tab),
            _ => {}
        }
    }

    pub fn save(&mut self, copy: bool) {
        let w = &mut self.lesson.frame.window;
        if !w.sessions.can_save_as() || w.creates.busy() {
            return;
        }
        let target = if copy || w.sessions.logical_path().is_none() {
            self.saves += 1;
            SaveTarget::As(
                self.lesson
                    .files
                    .path()
                    .join(format!("part-{}.fcad", self.saves)),
            )
        } else {
            SaveTarget::InPlace
        };
        assert!(
            w.save(target).published,
            "save failed {}",
            w.sessions.status
        );
        self.last_save = w.sessions.logical_path().map(Path::to_owned);
        self.checks.saved(w);
    }

    pub fn frame(&mut self, events: Vec<Event>) {
        let w = &mut self.lesson.frame.window;
        w.creates.sketch.viewport.take_hover(&mut w.input);
        let allowed = |guard: numeric::FormGuard| {
            guard(
                &w.creates,
                &Loads::default(),
                &self.lesson.exports,
                &w.sessions,
            )
        };
        let fillet = allowed(numeric::can_apply_fillet_radius);
        let add_fillet = allowed(numeric::can_add_fillet);
        let chamfer = allowed(numeric::can_apply_chamfer_distance);
        let add_chamfer = allowed(numeric::can_add_chamfer);
        let cut = allowed(numeric::can_apply_cut);
        let add = allowed(numeric::can_add_cut);
        let idle = w.sessions.has_session() && !w.sessions.busy() && !w.creates.busy();
        w.creates.sketch.cuts.set_session(idle, cut);
        w.creates.sketch.cuts.set_add(add);
        w.creates.sketch.fillets.set_session(idle, fillet);
        w.creates.sketch.fillets.set_add(add_fillet);
        w.creates.sketch.chamfers.set_session(idle, chamfer);
        w.creates.sketch.chamfers.set_add(add_chamfer);
        let answers = self
            .lesson
            .compose(events, self.size, self.confirmation.as_ref());
        for event in &self.lesson.output.platform_output.events {
            if let egui::output::OutputEvent::Clicked(info)
            | egui::output::OutputEvent::DoubleClicked(info)
            | egui::output::OutputEvent::TripleClicked(info) = event
                && let Some(label) = &info.label
            {
                self.clicks.push(label.clone());
            }
        }
        let mut c = answers.chosen;
        if let Some(delete) = c.confirm_delete {
            // Generated sessions back out of deleting dependents.
            assert!(!delete);
            self.confirmation.take().expect("confirmation");
        }
        let leave = self.can_leave();
        let f = &mut self.lesson.frame;
        let w = &mut f.window;
        if c.cancel_document {
            w.sessions.cancel();
        }
        if c.new_document && leave {
            open_new(
                &mut w.tabs,
                &mut w.sessions,
                &mut w.creates,
                &mut w.input,
                creates::open_form,
            );
        }
        if c.cancel_create {
            w.creates.cancel(&mut w.input);
        }
        let lang = ferritecad_ui::Language::of(&f.ctx);
        let content = c
            .example
            .map(|e| e.content())
            .or_else(|| creates::answer_form(&mut w.creates, &mut w.input, answers.asked, lang));
        if let Some(content) = content
            && w.tabs.room().is_ok()
        {
            let (_, candidate) = creates::tests::run_to_completion(
                &mut w.creates,
                &mut w.input,
                w.private.path(),
                content,
            );
            if let Some(creates::Candidate { scene, session }) = candidate {
                let path = session.current().path().to_owned();
                f.snapshot = install(w, &path, scene, Bind::Open(Box::new(session)));
                creates::finish_shown(&mut w.creates, &mut w.input, Ok(()));
            }
        }
        crate::end_new(&mut w.tabs, &mut w.sessions, &mut w.creates);
        if let Some(view) = c.view {
            w.input.handle(ViewportEvent::Look(view), false);
        }
        if c.frame_all {
            let _ = frame_scene(&w.scene.visibility, &f.snapshot, &mut w.input);
        }
        if let Some(action) = c.model
            && let Some(source) = &w.scene.edit_source
        {
            match commands::launch(
                action,
                source,
                &w.scene.sketches,
                &mut w.creates,
                &w.sessions,
                &w.tabs,
                &Loads::default(),
                &self.lesson.exports,
                &w.input,
                false,
                lang,
            )
            .and_then(|launch| {
                commands::Confirmation::check_delete(action, launch, &w.sessions, lang)
            }) {
                Ok(commands::Launch::Confirm(confirmation)) => {
                    w.sessions.status.clear();
                    self.confirmation = Some(confirmation);
                }
                Ok(commands::Launch::Opened(true)) => w.sessions.status.clear(),
                Ok(commands::Launch::Apply(v, changes)) => self.submit(v, changes),
                Err(message) => w.sessions.status = message.into(),
                _ => {}
            }
        }
        if let Some(request) = c.parameter.take() {
            let w = &mut self.lesson.frame.window;
            let available = commands::availability(
                &w.creates,
                &w.sessions,
                &w.tabs,
                &Loads::default(),
                &self.lesson.exports,
                &w.input,
                self.confirmation.is_some(),
                lang,
            );
            let (tx, rx) = mpsc::channel();
            if let Some(source) = &w.scene.edit_source
                && let Some(address) = w.creates.sketch.parameters.apply(
                    &mut w.sessions,
                    available,
                    source,
                    request,
                    lang,
                    move |_, v| {
                        let _ = tx.send(v);
                    },
                )
            {
                assert!(self.pending.replace((address, rx)).is_none());
            }
        }
        if c.open {
            self.open(false)
        }
        if c.save || c.save_as {
            self.save(c.save_as)
        }
        if c.undo_document || c.redo_document {
            self.history(c.undo_document)
        }
        let w = &mut self.lesson.frame.window;
        match c.tab {
            TabChoice::Show(key) => {
                if let Some(tab) = w.tabs.by_key(key) {
                    self.switch(tab)
                }
            }
            TabChoice::Close(key) => {
                if let Some(tab) = w.tabs.by_key(key) {
                    self.close(tab)
                }
            }
            TabChoice::Waiting => {}
        }
        let s = &mut self.lesson.frame.window.creates.sketch;
        if let Some(req) = s
            .take_model_request()
            .or_else(|| s.cuts.take_add_request())
            .or_else(|| s.cuts.take_apply_request())
            .or_else(|| s.chamfers.take_add_request())
            .or_else(|| s.chamfers.take_apply_request())
            .or_else(|| s.fillets.take_add_request())
            .or_else(|| s.fillets.take_apply_request())
            .or_else(|| s.keep_solids.take_request())
        {
            self.submit(req.expected, req.changes);
        }
    }
}
