// SPDX-License-Identifier: MIT
//! Unified window-close planner and state machine.
//!
//! One pure function ([`plan_close`]) inspects the whole window state and
//! produces the single decision shown in [`ferritecad_ui::close_window_modal`].

pub(crate) mod shutdown;
pub(crate) use shutdown::{WorkerHandle, Workers};

use crate::language::{Language, phrases, tr};
use crate::tabs::TabId;
use crate::{
    App, AppEvent,
    creates::Creates,
    exports::{self, Exports, drawing},
    sessions::{self, CheckpointKind, Kind, Sessions},
    tabs::Tabs,
};
use ferritecad_jobs::SaveFailureKind;
use ferritecad_jobs::SaveTarget;
use ferritecad_ui::CloseWindowAction as Action;
use ferritecad_ui::{CloseWindowModal, CloseWindowPhase};
use std::time::{Duration, Instant};
use winit::event_loop::ActiveEventLoop;

/// Grace period for sub-second operations before
/// showing the close modal, avoiding modal flicker on fast work.
pub(crate) const SHORT_OPERATION_GRACE: Duration = Duration::from_millis(200);

/// Duration after which a running save offers "Close without waiting".
pub(crate) const SLOW_SAVE_THRESHOLD: Duration = Duration::from_secs(3);

/// Every form or dialog whose user-entered values are reported before closing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FormKind {
    NewDocument,
    DrawingExport,
    NewSheet,
    DrawingSheet,
    Rename,
    Material,
    Sketch,
    Parameters,
    Extrude,
    Revolve,
    Sweep,
    Loft,
    Helix,
    Cut,
    Fillet,
    Chamfer,
    Hole,
    Rib,
    Boss,
    Box,
    Cylinder,
    Sphere,
    Cone,
    Torus,
    Shell,
    Draft,
    MoveFaces,
    DeleteFaces,
    Thread,
    Lip,
    Groove,
    Snap,
    Catch,
    Joint,
    Sockets,
    Grid,
    Move,
    Copy,
    Scale,
    Split,
    Combine,
    Plane,
    Axis,
    Point,
    Pipe,
    Pattern,
    Mirror,
    StepImport,
}

impl FormKind {
    pub(crate) fn label(self, lang: Language) -> &'static str {
        match self {
            Self::NewDocument => tr!(lang, ui "New document"),
            Self::DrawingExport => tr!(lang, "Drawing"),
            Self::NewSheet => tr!(lang, ui "New drawing sheet"),
            Self::DrawingSheet => tr!(lang, ui "Drawing sheet"),
            Self::Rename => tr!(lang, ui "Rename"),
            Self::Material => tr!(lang, "Material"),
            Self::Sketch => tr!(lang, "Sketch"),
            Self::Parameters => tr!(lang, ui "Parameters"),
            Self::Extrude => tr!(lang, ui "Extrude"),
            Self::Revolve => tr!(lang, ui "Revolve"),
            Self::Sweep => tr!(lang, ui "Sweep"),
            Self::Loft => tr!(lang, ui "Loft"),
            Self::Helix => tr!(lang, ui "Helix"),
            Self::Cut => tr!(lang, ui "Cut"),
            Self::Fillet => tr!(lang, "Fillet"),
            Self::Chamfer => tr!(lang, "Chamfer"),
            Self::Hole => tr!(lang, ui "Hole"),
            Self::Rib => tr!(lang, ui "Rib"),
            Self::Boss => tr!(lang, ui "Boss"),
            Self::Box => tr!(lang, ui "Box"),
            Self::Cylinder => tr!(lang, ui "Cylinder"),
            Self::Sphere => tr!(lang, ui "Sphere"),
            Self::Cone => tr!(lang, ui "Cone"),
            Self::Torus => tr!(lang, ui "Torus"),
            Self::Shell => tr!(lang, ui "Shell"),
            Self::Draft => tr!(lang, ui "Draft"),
            Self::MoveFaces => tr!(lang, ui "Move faces"),
            Self::DeleteFaces => tr!(lang, ui "Delete faces"),
            Self::Thread => tr!(lang, ui "Thread"),
            Self::Lip => tr!(lang, ui "Lip"),
            Self::Groove => tr!(lang, ui "Groove"),
            Self::Snap => tr!(lang, ui "Snap"),
            Self::Catch => tr!(lang, ui "Catch"),
            Self::Joint => tr!(lang, ui "Joint"),
            Self::Sockets => tr!(lang, ui "Sockets"),
            Self::Grid => tr!(lang, ui "Grid"),
            Self::Move => tr!(lang, ui "Move"),
            Self::Copy => tr!(lang, ui "Copy"),
            Self::Scale => tr!(lang, ui "Scale"),
            Self::Split => tr!(lang, ui "Split"),
            Self::Combine => tr!(lang, ui "Combine"),
            Self::Plane => tr!(lang, ui "Plane"),
            Self::Axis => tr!(lang, ui "Axis"),
            Self::Point => tr!(lang, "Point"),
            Self::Pipe => tr!(lang, ui "Pipe"),
            Self::Pattern => tr!(lang, ui "Pattern"),
            Self::Mirror => tr!(lang, "Mirror"),
            Self::StepImport => tr!(lang, ui "Import STEP"),
        }
    }
}

/// An open form with user-entered values that would be lost on close.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct EditedForm {
    pub(crate) kind: FormKind,
    /// Owning tab display name (`None` for window-level New or Drawing…).
    pub(crate) document: Option<String>,
}

impl EditedForm {
    pub(crate) fn line(&self, lang: Language, multi_tab: bool) -> String {
        let doc = if multi_tab {
            self.document
                .as_deref()
                .map(|name| phrases::display_tab_name(lang, name))
        } else {
            None
        };
        let doc_ref = doc.as_deref();
        match self.kind {
            FormKind::NewDocument => phrases::close_new_document_will_close(lang),
            FormKind::DrawingExport => phrases::close_drawing_window_will_close(lang),
            FormKind::NewSheet => phrases::close_new_sheet_will_close(lang, doc_ref),
            FormKind::DrawingSheet => phrases::close_drawing_sheet_will_close(lang, doc_ref),
            other => phrases::close_form_will_close(lang, other.label(lang), doc_ref),
        }
    }
}

/// Foreground operation currently running when the user closes the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OperationKind {
    Apply,
    Undo,
    Redo,
    CreateCheckpoint,
    RestoreCheckpoint,
    DeleteCheckpoint,
    CreateDocument,
    Export,
}

impl OperationKind {
    pub(crate) fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Apply => tr!(lang, ui "Apply"),
            Self::Undo => tr!(lang, "Undo"),
            Self::Redo => tr!(lang, "Redo"),
            Self::CreateCheckpoint => tr!(lang, ui "Create checkpoint"),
            Self::RestoreCheckpoint => tr!(lang, ui "Restore checkpoint"),
            Self::DeleteCheckpoint => tr!(lang, ui "Delete checkpoint"),
            Self::CreateDocument => tr!(lang, ui "Create document"),
            Self::Export => tr!(lang, ui "Export"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExitMode {
    Decided,
    WithoutWaiting,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Plan {
    Exit(ExitMode),
    Grace(Instant),
    Operation {
        description: String,
        waiting: bool,
    },
    Saving {
        description: String,
        offer_at: Option<Instant>,
    },
    SaveNext(TabId),
    Path,
    Review {
        documents: Vec<String>,
        forms: Vec<String>,
        error: Option<String>,
    },
}

impl Plan {
    pub(crate) fn modal(&self) -> Option<CloseWindowModal<'_>> {
        let phase = match self {
            Self::Review {
                documents,
                forms,
                error,
            } => CloseWindowPhase::Review {
                documents,
                forms,
                error: error.as_deref(),
            },
            Self::Operation {
                description,
                waiting,
            } => CloseWindowPhase::Operation {
                description,
                waiting: *waiting,
            },
            Self::Saving {
                description,
                offer_at,
            } => CloseWindowPhase::Saving {
                description,
                allow_close_without_waiting: offer_at.is_none(),
            },
            _ => return None,
        };
        Some(CloseWindowModal { phase })
    }
}

#[derive(Debug)]
pub(crate) struct Close {
    requested: Instant,
    waiting: bool,
    saving: Option<usize>,
    pub(crate) path: Option<TabId>,
    exit: Option<ExitMode>,
    error: Option<String>,
}

impl Close {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            requested: now,
            waiting: false,
            saving: None,
            path: None,
            exit: None,
            error: None,
        }
    }

    pub(crate) fn failed(&mut self, reason: String) {
        self.error = Some(reason);
        self.saving = None;
        self.path = None;
        self.exit = None;
    }
}

fn operation(kind: Kind) -> Option<OperationKind> {
    Some(match kind {
        Kind::Apply => OperationKind::Apply,
        Kind::Undo => OperationKind::Undo,
        Kind::Redo => OperationKind::Redo,
        Kind::Checkpoint(CheckpointKind::Create) => OperationKind::CreateCheckpoint,
        Kind::Checkpoint(CheckpointKind::Restore) => OperationKind::RestoreCheckpoint,
        Kind::Checkpoint(CheckpointKind::Delete) => OperationKind::DeleteCheckpoint,
        Kind::Save | Kind::SaveAs => return None,
    })
}

/// Re-read accepted versions after every completion. In particular the
/// first dirty tab is the next save only *after* the previous one succeeded.
pub(crate) fn plan_close(
    tabs: &Tabs,
    active: &Sessions,
    creates: &Creates,
    exports: &Exports,
    drawing: Option<&drawing::Form>,
    lang: Language,
    now: Instant,
) -> Option<Plan> {
    let close = tabs.close.as_ref()?;
    if let Some(mode) = close.exit {
        return Some(Plan::Exit(mode));
    }
    if close.path.is_some() {
        return Some(Plan::Path);
    }
    let mut work = active.current_work().and_then(|(kind, _)| operation(kind));
    if creates.creating() {
        work = Some(OperationKind::CreateDocument);
    } else if exports.started().is_some() {
        work = Some(OperationKind::Export);
    }
    if let Some(work) = work {
        let deadline = close.requested + SHORT_OPERATION_GRACE;
        return Some(if now < deadline && !close.waiting {
            Plan::Grace(deadline)
        } else {
            Plan::Operation {
                description: phrases::close_operation_running(lang, work.label(lang)),
                waiting: close.waiting,
            }
        });
    }
    let mut documents = Vec::new();
    let mut next = None;
    let mut save = None;
    let mut forms = Vec::new();
    let multi = tabs.count() > 1;
    let mut add = |kind, name: Option<String>| {
        forms.push(
            EditedForm {
                kind,
                document: name,
            }
            .line(lang, multi),
        );
    };
    for &id in tabs.order() {
        let Some(tab) = tabs.session(active, id) else {
            continue;
        };
        let name = tab.name().unwrap_or_default();
        let shown = phrases::display_tab_name(lang, &name).into_owned();
        if let Some((Kind::Save | Kind::SaveAs, started)) = tab.current_work() {
            save = Some((shown.clone(), started));
        }
        if tab.dirty() {
            next.get_or_insert(id);
            documents.push(shown);
        }
        let saved = tab.export_source().is_some_and(|s| s.has_drawing());
        for kind in tabs.parked_inputs(id, saved) {
            add(kind, Some(name.clone()));
        }
    }
    if let Some((name, started)) = save {
        let deadline = started + SLOW_SAVE_THRESHOLD;
        let progress = close
            .saving
            .map(|total| (total.saturating_sub(documents.len()) + 1, total));
        return Some(Plan::Saving {
            description: phrases::close_saving_status(lang, &name, progress),
            offer_at: (now < deadline).then_some(deadline),
        });
    }
    if close.saving.is_some() {
        return Some(next.map_or(Plan::Exit(ExitMode::Decided), Plan::SaveNext));
    }
    if creates.new_form_edited() {
        add(FormKind::NewDocument, None);
    }
    if drawing.is_some_and(drawing::Form::has_input) {
        add(FormKind::DrawingExport, None);
    }
    let saved = active.export_source().is_some_and(|s| s.has_drawing());
    for kind in creates.sketch.edited_forms(saved) {
        add(kind, active.name());
    }
    Some(
        if documents.is_empty() && forms.is_empty() && close.error.is_none() {
            Plan::Exit(ExitMode::Decided)
        } else {
            Plan::Review {
                documents,
                forms,
                error: close.error.clone(),
            }
        },
    )
}

impl Tabs {
    pub(crate) fn begin_close(
        &mut self,
        active: &mut Sessions,
        creates: &mut Creates,
        input: &mut ferritecad_ui::ViewportInput,
    ) -> bool {
        if self.quitting() {
            return false;
        }
        if let Some(id) = self.form_close_id() {
            self.cancel_form_close(active, id, &mut creates.sketch);
        }
        self.cancel_switch();
        active.release_for_quit();
        creates.dismiss_open_over_new();
        creates.sketch.cancel_gestures();
        input.handle(ferritecad_ui::ViewportEvent::GestureCancelled, false);
        self.close = Some(Close::new(Instant::now()));
        true
    }

    pub(crate) fn answer_close(&mut self, action: Action, plan: &Plan) {
        let Some(close) = &mut self.close else { return };
        match (action, plan) {
            (Action::Cancel, _) => self.close = None,
            (Action::CloseWhenFinished, Plan::Operation { .. }) => close.waiting = true,
            (Action::CloseWithoutWaiting, Plan::Saving { offer_at: None, .. }) => {
                close.exit = Some(ExitMode::WithoutWaiting);
            }
            (Action::SaveAll, Plan::Review { documents, .. }) if !documents.is_empty() => {
                close.error = None;
                close.saving = Some(documents.len());
            }
            (Action::Close | Action::DiscardAll, Plan::Review { .. }) => {
                close.exit = Some(ExitMode::Decided);
            }
            _ => {}
        }
    }

    pub(crate) fn end_window_quit(
        &mut self,
        active: &mut Sessions,
        restores: &mut crate::restores::Restores,
        mode: ExitMode,
        lang: Language,
    ) -> bool {
        if self.close.is_none() {
            return false;
        }
        if let Some(folder) = restores.folder()
            && let Err(error) = folder.publish(&self.saved_set(active))
        {
            if mode == ExitMode::Decided && restores.publication_failed() {
                self.close
                    .as_mut()
                    .expect("closing")
                    .failed(phrases::close_last_tabs_failed(lang, &error.to_string()));
                return false;
            }
            crate::journal::report(format_args!(
                "ferritecad: the list of open files was not kept: {error}"
            ));
        }
        if mode == ExitMode::Decided {
            self.decide_exit(active);
        }
        self.close = None;
        true
    }

    pub(crate) fn saved(
        &mut self,
        active: &mut Sessions,
        address: sessions::Address,
        result: Result<ferritecad_jobs::Saved, ferritecad_jobs::SaveFailure>,
        lang: Language,
    ) -> Option<sessions::SaveReport> {
        let tab = self.session_mut(active, address.tab)?;
        let failure = result.as_ref().err().map(|e| (e.kind, e.error.to_string()));
        let report = tab.finish_save(address, result)?;
        if let Some((kind, detail)) = failure {
            self.save_error(active, address.tab, lang, kind, &detail);
        }
        Some(report)
    }

    pub(crate) fn save_error(
        &mut self,
        active: &Sessions,
        id: TabId,
        lang: Language,
        kind: SaveFailureKind,
        detail: &str,
    ) {
        let name = self
            .session(active, id)
            .and_then(Sessions::name)
            .unwrap_or_default();
        if let Some(close) = &mut self.close {
            close.failed(phrases::close_save_failed(
                lang,
                &phrases::display_tab_name(lang, &name),
                kind,
                detail,
            ));
        }
    }
}

/// Translate before routing input to Drawing or a manual path. AppKit sends
/// the same event for Command-Q and the Dock menu.
pub(crate) fn window_request(event: &winit::event::WindowEvent) -> Option<AppEvent> {
    matches!(event, winit::event::WindowEvent::CloseRequested).then_some(AppEvent::QuitRequested)
}

pub(crate) fn dismiss_transient(
    dialogs: &mut crate::dialogs::Dialogs,
    restores: &mut crate::restores::Restores,
    loads: &mut crate::Loads,
    recoveries: &mut crate::recoveries::Recoveries,
    exports: &mut Exports,
) {
    *dialogs = Default::default();
    restores.cancel();
    loads.cancel_current();
    recoveries.abandon();
    exports.dismiss_settings();
}

pub(crate) fn stop_operation(
    active: &mut Sessions,
    creates: &mut Creates,
    exports: &mut Exports,
    input: &mut ferritecad_ui::ViewportInput,
) -> Option<sessions::Address> {
    if creates.creating() {
        creates.abandon_for_close(input);
    } else if exports.started().is_some() {
        exports::leave_document(exports, input);
    } else if active
        .current_work()
        .is_some_and(|(kind, _)| operation(kind).is_some())
    {
        return active.abandon();
    }
    None
}

impl App {
    fn close_language(&self) -> Language {
        self.live
            .as_ref()
            .map_or(Language::English, |live| Language::of(&live.egui))
    }

    pub(crate) fn request_quit(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(live) = &self.live {
            live.window.set_minimized(false);
            live.window.focus_window();
        }
        if self
            .tabs
            .begin_close(&mut self.sessions, &mut self.creates, &mut self.input)
        {
            self.model_confirmation = None;
            self.model_menu = None;
            dismiss_transient(
                &mut self.dialogs,
                &mut self.restores,
                &mut self.loads,
                &mut self.recoveries,
                &mut self.exports,
            );
        }
        self.advance_close(event_loop);
        self.request_frame_now(event_loop);
    }

    pub(crate) fn advance_close(&mut self, event_loop: &ActiveEventLoop) -> Option<Plan> {
        if event_loop.exiting() {
            return None;
        }
        let lang = self.close_language();
        loop {
            let plan = plan_close(
                &self.tabs,
                &self.sessions,
                &self.creates,
                &self.exports,
                self.drawing.as_ref(),
                lang,
                Instant::now(),
            )?;
            match plan {
                Plan::SaveNext(id) => {
                    let session = self.tabs.session(&self.sessions, id)?;
                    if session.untitled() {
                        self.tabs.close.as_mut()?.path = Some(id);
                        if !self.choose_save_as_path(None) {
                            self.abort_save_path();
                        }
                    } else if !self.start_save_for(id, SaveTarget::InPlace, None) {
                        self.abort_save_path();
                    }
                }
                Plan::Exit(mode) => {
                    if let Some(live) = &mut self.live {
                        live.normal_bounds.observe(&live.window);
                        live.window.set_visible(false);
                    }
                    if self
                        .tabs
                        .end_window_quit(&mut self.sessions, &mut self.restores, mode, lang)
                    {
                        event_loop.exit();
                        return None;
                    }
                    if let Some(live) = &self.live {
                        live.window.set_visible(true);
                    }
                }
                _ => return Some(plan),
            }
        }
    }

    pub(crate) fn close_frame(
        &mut self,
        event_loop: &ActiveEventLoop,
        plan: &Plan,
        action: Action,
    ) {
        if action != Action::None {
            self.answer_close(event_loop, action, plan);
        } else {
            match plan {
                Plan::Path => {
                    self.path_frame();
                    if self.input.take_redraw() {
                        self.request_frame_now(event_loop);
                    }
                }
                Plan::Grace(at)
                | Plan::Saving {
                    offer_at: Some(at), ..
                } => self.request_frame_at(event_loop, *at),
                _ => {}
            }
        }
    }

    pub(crate) fn answer_close(
        &mut self,
        event_loop: &ActiveEventLoop,
        action: Action,
        plan: &Plan,
    ) {
        if action == Action::StopAndClose && matches!(plan, Plan::Operation { .. }) {
            if let Some(address) = stop_operation(
                &mut self.sessions,
                &mut self.creates,
                &mut self.exports,
                &mut self.input,
            ) {
                self.finish_parameters(address, false);
                self.checkpoint_naming = None;
            }
        } else {
            self.tabs.answer_close(action, plan);
        }
        self.advance_close(event_loop);
        self.request_frame_now(event_loop);
    }

    pub(crate) fn abort_save_path(&mut self) {
        let Some(id) = self.tabs.close.as_ref().and_then(|close| close.path) else {
            return;
        };
        // A fallback offered for a hidden Save As must never run on the shown tab.
        let dialogs = std::mem::take(&mut self.dialogs);
        if let Some(reason) = dialogs.failure() {
            self.save_refused(id, reason.to_owned());
        } else {
            self.tabs.save_error(
                &self.sessions,
                id,
                self.close_language(),
                SaveFailureKind::Cancelled,
                "",
            );
        }
    }

    fn save_refused(&mut self, id: TabId, reason: String) {
        if self.tabs.quitting() {
            self.tabs.save_error(
                &self.sessions,
                id,
                self.close_language(),
                SaveFailureKind::Failed,
                &reason,
            );
        } else {
            self.sessions.status = reason;
        }
        self.input.request_redraw();
    }

    pub(crate) fn save_tab(&self) -> TabId {
        self.tabs
            .close
            .as_ref()
            .and_then(|close| close.path)
            .unwrap_or(self.sessions.tab())
    }

    pub(crate) fn start_save_for(
        &mut self,
        id: TabId,
        target: SaveTarget,
        after: Option<sessions::Continuation>,
    ) -> bool {
        if let SaveTarget::As(path) | SaveTarget::Replace(path) = &target {
            if let Some(reason) = self.tabs.save_as_refusal_for(&self.sessions, id, path) {
                self.save_refused(id, reason);
                return false;
            }
            if self.tabs.order().iter().any(|&tab| {
                self.tabs
                    .session(&self.sessions, tab)
                    .and_then(Sessions::private_directory)
                    .is_some_and(|dir| ferritecad_jobs::is_inside(dir, path))
            }) {
                self.save_refused(
                    id,
                    tr!(
                        self.close_language(),
                        ui "Choose a folder outside the temporary working directory."
                    )
                    .to_owned(),
                );
                return false;
            }
        }
        let proxy = self.proxy.clone();
        let started = self
            .tabs
            .session_mut(&mut self.sessions, id)
            .and_then(|session| {
                session.begin_save(target, after, |plan, generation, cancel| {
                    sessions::spawn_save(plan, cancel.clone(), move |result| {
                        let _ = proxy.send_event(AppEvent::Saved {
                            generation,
                            result: Box::new(result),
                        });
                    })
                })
            });
        if started.is_some() {
            if let Some(close) = &mut self.tabs.close {
                close.path = None;
            }
        } else {
            self.save_refused(
                id,
                tr!(self.close_language(), ui "Could not start saving.").to_owned(),
            );
        }
        self.input.request_redraw();
        started.is_some()
    }

    pub(crate) fn finish_window_save(
        &mut self,
        address: sessions::Address,
        result: Result<ferritecad_jobs::Saved, ferritecad_jobs::SaveFailure>,
    ) {
        let lang = self.close_language();
        if let Some(report) = self.tabs.saved(&mut self.sessions, address, result, lang) {
            if report.published {
                self.recent.remember(
                    self.tabs
                        .session(&self.sessions, address.tab)
                        .and_then(Sessions::logical_path),
                );
                self.refresh_title();
            }
            if let Some(next) = report.continuation {
                self.continue_with(next);
            } else if let Some(id) = self.tabs.form_close_id() {
                self.return_close_form(id);
            }
        }
    }
}
