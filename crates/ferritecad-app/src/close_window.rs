// SPDX-License-Identifier: MIT
//! Unified window-close planner and state machine.
//!
//! One pure function ([`plan_close`]) inspects the whole window state and
//! produces the single decision shown in [`ferritecad_ui::close_window_modal`].

pub(crate) mod shutdown;
pub(crate) use shutdown::{EXIT_WAIT_LIMIT, ShutdownOutcome, WorkerHandle};

use crate::language::{Language, phrases, tr};
use crate::tabs::TabId;
use ferritecad_jobs::SaveFailureKind;
use ferritecad_ui::{CloseWindowModal, CloseWindowPhase};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Grace period for sub-second operations and already-running saves before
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
            Self::NewDocument => tr!(lang, "New document"),
            Self::DrawingExport => tr!(lang, "Drawing"),
            Self::NewSheet => tr!(lang, "New drawing sheet"),
            Self::DrawingSheet => tr!(lang, "Drawing sheet"),
            Self::Rename => tr!(lang, "Rename"),
            Self::Material => tr!(lang, "Material"),
            Self::Sketch => tr!(lang, "Sketch"),
            Self::Parameters => tr!(lang, "Parameters"),
            Self::Extrude => tr!(lang, "Extrude"),
            Self::Revolve => tr!(lang, "Revolve"),
            Self::Sweep => tr!(lang, "Sweep"),
            Self::Loft => tr!(lang, "Loft"),
            Self::Helix => tr!(lang, "Helix"),
            Self::Cut => tr!(lang, "Cut"),
            Self::Fillet => tr!(lang, "Fillet"),
            Self::Chamfer => tr!(lang, "Chamfer"),
            Self::Hole => tr!(lang, "Hole"),
            Self::Rib => tr!(lang, "Rib"),
            Self::Boss => tr!(lang, "Boss"),
            Self::Box => tr!(lang, "Box"),
            Self::Cylinder => tr!(lang, "Cylinder"),
            Self::Sphere => tr!(lang, "Sphere"),
            Self::Cone => tr!(lang, "Cone"),
            Self::Torus => tr!(lang, "Torus"),
            Self::Shell => tr!(lang, "Shell"),
            Self::Draft => tr!(lang, "Draft"),
            Self::MoveFaces => tr!(lang, "Move faces"),
            Self::DeleteFaces => tr!(lang, "Delete faces"),
            Self::Thread => tr!(lang, "Thread"),
            Self::Lip => tr!(lang, "Lip"),
            Self::Groove => tr!(lang, "Groove"),
            Self::Snap => tr!(lang, "Snap"),
            Self::Catch => tr!(lang, "Catch"),
            Self::Joint => tr!(lang, "Joint"),
            Self::Sockets => tr!(lang, "Sockets"),
            Self::Grid => tr!(lang, "Grid"),
            Self::Move => tr!(lang, "Move"),
            Self::Copy => tr!(lang, "Copy"),
            Self::Scale => tr!(lang, "Scale"),
            Self::Split => tr!(lang, "Split"),
            Self::Combine => tr!(lang, "Combine"),
            Self::Plane => tr!(lang, "Plane"),
            Self::Axis => tr!(lang, "Axis"),
            Self::Point => tr!(lang, "Point"),
            Self::Pipe => tr!(lang, "Pipe"),
            Self::Pattern => tr!(lang, "Pattern"),
            Self::Mirror => tr!(lang, "Mirror"),
            Self::StepImport => tr!(lang, "Import STEP"),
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
    ExportFbx,
    ExportStl,
    ExportStep,
    ExportDrawing,
}

impl OperationKind {
    pub(crate) fn label(self, lang: Language) -> &'static str {
        match self {
            Self::Apply => tr!(lang, "Apply"),
            Self::Undo => tr!(lang, "Undo"),
            Self::Redo => tr!(lang, "Redo"),
            Self::CreateCheckpoint => tr!(lang, "Create checkpoint"),
            Self::RestoreCheckpoint => tr!(lang, "Restore checkpoint"),
            Self::DeleteCheckpoint => tr!(lang, "Delete checkpoint"),
            Self::CreateDocument => tr!(lang, "Create document"),
            Self::ExportFbx => tr!(lang, "Export FBX"),
            Self::ExportStl => tr!(lang, "Export STL"),
            Self::ExportStep => tr!(lang, "Export STEP"),
            Self::ExportDrawing => tr!(lang, "Export drawing"),
        }
    }
}

/// Subsystem owning a running operation so "Stop and close" can abandon it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OperationOwner {
    Session(TabId),
    Create,
    Export,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct RunningOperation {
    pub(crate) kind: OperationKind,
    pub(crate) owner: OperationOwner,
    pub(crate) started: Instant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RunningSave {
    pub(crate) tab: TabId,
    pub(crate) document: String,
    pub(crate) started: Instant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UnsavedDocument {
    pub(crate) tab: TabId,
    pub(crate) name: String,
    pub(crate) untitled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SaveProblem {
    pub(crate) document: String,
    pub(crate) kind: SaveFailureKind,
    pub(crate) detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CloseError {
    Save(SaveProblem),
    OperationFailed { kind: OperationKind, detail: String },
    LastTabsFailed(String),
}

impl CloseError {
    pub(crate) fn message(&self, lang: Language) -> String {
        match self {
            Self::Save(problem) => {
                let doc = phrases::display_tab_name(lang, &problem.document);
                phrases::close_save_failed(lang, &doc, problem.kind, &problem.detail)
            }
            Self::OperationFailed { kind, detail } => {
                phrases::close_operation_failed(lang, kind.label(lang), detail)
            }
            Self::LastTabsFailed(detail) => phrases::close_last_tabs_failed(lang, detail),
        }
    }
}

/// How the process should terminate once exit is decided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExitMode {
    /// Save or explicit Discard completed: retire recovery copies.
    Normal,
    /// User chose "Close without waiting" during a slow Save: keep recovery copies.
    WithoutWaiting,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SaveOrigin {
    /// Save was already in flight when the user requested close.
    AlreadyRunning,
    /// Save was started by Save / Save all inside the close modal.
    SaveAllFromModal,
}

/// Read-only snapshot of everything in the window relevant to closing.
#[derive(Debug, Clone, Default)]
pub(crate) struct CloseSnapshot {
    pub(crate) running_operation: Option<RunningOperation>,
    pub(crate) running_save: Option<RunningSave>,
    pub(crate) unsaved_documents: Vec<UnsavedDocument>,
    pub(crate) edited_forms: Vec<EditedForm>,
    pub(crate) tab_count: usize,
}

/// Mutable state of an in-progress close request.
#[derive(Debug, Clone)]
pub(crate) struct CloseState {
    pub(crate) requested_at: Instant,
    pub(crate) modal_shown: bool,
    pub(crate) waiting_for_operation: bool,
    pub(crate) save_origin: Option<SaveOrigin>,
    pub(crate) current_save_started: Option<Instant>,
    pub(crate) save_queue: VecDeque<UnsavedDocument>,
    pub(crate) save_total: usize,
    pub(crate) saves_completed: usize,
    pub(crate) active_save_tab: Option<TabId>,
    pub(crate) awaiting_save_as: Option<(TabId, String)>,
    pub(crate) forms_acknowledged: bool,
    pub(crate) discard_acknowledged: bool,
    pub(crate) forced_exit_without_waiting: bool,
    pub(crate) last_tabs_error_seen: bool,
    pub(crate) last_tabs_acknowledged: bool,
    pub(crate) error: Option<CloseError>,
}

impl CloseState {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            requested_at: now,
            modal_shown: false,
            waiting_for_operation: false,
            save_origin: None,
            current_save_started: None,
            save_queue: VecDeque::new(),
            save_total: 0,
            saves_completed: 0,
            active_save_tab: None,
            awaiting_save_as: None,
            forms_acknowledged: false,
            discard_acknowledged: false,
            forced_exit_without_waiting: false,
            last_tabs_error_seen: false,
            last_tabs_acknowledged: false,
            error: None,
        }
    }

    pub(crate) fn save_progress(&self) -> Option<(usize, usize)> {
        (self.save_origin == Some(SaveOrigin::SaveAllFromModal) && self.save_total > 1)
            .then_some(((self.saves_completed + 1).min(self.save_total), self.save_total))
    }
}

/// Pure output of [`plan_close`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ClosePlan {
    Exit(ExitMode),
    GraceWait {
        until: Instant,
    },
    Operation {
        kind: OperationKind,
        owner: OperationOwner,
        waiting: bool,
    },
    Saving {
        document: String,
        progress: Option<(usize, usize)>,
        allow_close_without_waiting: bool,
        slow_deadline: Option<Instant>,
    },
    Review {
        documents: Vec<String>,
        forms: Vec<EditedForm>,
        error: Option<CloseError>,
    },
}

/// Pure planner for the entire window-close flow.
pub(crate) fn plan_close(
    snapshot: &CloseSnapshot,
    state: &CloseState,
    now: Instant,
) -> ClosePlan {
    if state.forced_exit_without_waiting {
        return ClosePlan::Exit(ExitMode::WithoutWaiting);
    }

    // 1. Running Save / Save As takes precedence (never show a destructive prompt first).
    if let Some(save) = &snapshot.running_save {
        let from_modal = state.save_origin == Some(SaveOrigin::SaveAllFromModal);
        if !from_modal && !state.modal_shown {
            let grace_deadline = state.requested_at + SHORT_OPERATION_GRACE;
            if now < grace_deadline {
                return ClosePlan::GraceWait {
                    until: grace_deadline,
                };
            }
        }
        let wait_start = state.current_save_started.unwrap_or(state.requested_at);
        let slow_deadline = wait_start + SLOW_SAVE_THRESHOLD;
        let allow_close_without_waiting = now >= slow_deadline;
        return ClosePlan::Saving {
            document: save.document.clone(),
            progress: state.save_progress(),
            allow_close_without_waiting,
            slow_deadline: (!allow_close_without_waiting).then_some(slow_deadline),
        };
    }

    // 2. Waiting on a Save As chooser opened by Save all.
    if let Some((_, document)) = &state.awaiting_save_as {
        return ClosePlan::Saving {
            document: document.clone(),
            progress: state.save_progress(),
            allow_close_without_waiting: false,
            slow_deadline: None,
        };
    }

    // 3. Running operation (Apply, Undo, Redo, Checkpoint, Create, Export).
    if let Some(op) = snapshot.running_operation {
        if !state.modal_shown && !state.waiting_for_operation {
            let grace_deadline = state.requested_at + SHORT_OPERATION_GRACE;
            if now < grace_deadline {
                return ClosePlan::GraceWait {
                    until: grace_deadline,
                };
            }
        }
        return ClosePlan::Operation {
            kind: op.kind,
            owner: op.owner,
            waiting: state.waiting_for_operation,
        };
    }

    // 4. Unsaved documents, edited forms, and any error holding exit.
    let documents: Vec<String> = if state.discard_acknowledged {
        Vec::new()
    } else {
        snapshot
            .unsaved_documents
            .iter()
            .map(|doc| doc.name.clone())
            .collect()
    };
    let forms = if state.forms_acknowledged {
        Vec::new()
    } else {
        snapshot.edited_forms.clone()
    };

    if documents.is_empty() && forms.is_empty() && state.error.is_none() {
        return ClosePlan::Exit(ExitMode::Normal);
    }

    ClosePlan::Review {
        documents,
        forms,
        error: state.error.clone(),
    }
}

/// Owned localized strings ready to borrow into [`CloseWindowModal`].
pub(crate) enum RenderedCloseModal {
    Operation {
        description: String,
        waiting: bool,
    },
    Saving {
        description: String,
        allow_close_without_waiting: bool,
    },
    Review {
        documents: Vec<String>,
        forms: Vec<String>,
        error: Option<String>,
    },
}

impl RenderedCloseModal {
    pub(crate) fn from_plan(plan: &ClosePlan, tab_count: usize, lang: Language) -> Option<Self> {
        match plan {
            ClosePlan::Exit(_) | ClosePlan::GraceWait { .. } => None,
            ClosePlan::Operation { kind, waiting, .. } => Some(Self::Operation {
                description: phrases::close_operation_running(lang, kind.label(lang)),
                waiting: *waiting,
            }),
            ClosePlan::Saving {
                document,
                progress,
                allow_close_without_waiting,
                ..
            } => {
                let doc = phrases::display_tab_name(lang, document);
                Some(Self::Saving {
                    description: phrases::close_saving_status(lang, &doc, *progress),
                    allow_close_without_waiting: *allow_close_without_waiting,
                })
            }
            ClosePlan::Review {
                documents,
                forms,
                error,
            } => {
                let multi_tab = tab_count > 1;
                Some(Self::Review {
                    documents: documents
                        .iter()
                        .map(|name| phrases::display_tab_name(lang, name))
                        .collect(),
                    forms: forms
                        .iter()
                        .map(|form| form.line(lang, multi_tab))
                        .collect(),
                    error: error.as_ref().map(|e| e.message(lang)),
                })
            }
        }
    }

    pub(crate) fn as_modal(&self) -> CloseWindowModal<'_> {
        match self {
            Self::Operation {
                description,
                waiting,
            } => CloseWindowModal {
                phase: CloseWindowPhase::Operation {
                    description,
                    waiting: *waiting,
                },
            },
            Self::Saving {
                description,
                allow_close_without_waiting,
            } => CloseWindowModal {
                phase: CloseWindowPhase::Saving {
                    description,
                    allow_close_without_waiting: *allow_close_without_waiting,
                },
            },
            Self::Review {
                documents,
                forms,
                error,
            } => CloseWindowModal {
                phase: CloseWindowPhase::Review {
                    documents,
                    forms,
                    error: error.as_deref(),
                },
            },
        }
    }
}

/// Controller held by `App` for the active window-close flow.
#[derive(Debug, Default)]
pub(crate) struct CloseWindow {
    state: Option<CloseState>,
    next_wakeup: Option<Instant>,
    last_plan_visible: bool,
}

impl CloseWindow {
    pub(crate) fn is_active(&self) -> bool {
        self.state.is_some()
    }

    pub(crate) fn modal_visible(&self) -> bool {
        self.state.is_some() && self.last_plan_visible
    }

    pub(crate) fn next_wakeup(&self) -> Option<Instant> {
        self.next_wakeup
    }

    pub(crate) fn is_saving_from_modal(&self) -> bool {
        self.state
            .as_ref()
            .is_some_and(|s| s.save_origin == Some(SaveOrigin::SaveAllFromModal))
    }

    pub(crate) fn awaiting_save_as_tab(&self) -> Option<TabId> {
        self.state
            .as_ref()
            .and_then(|s| s.awaiting_save_as.as_ref().map(|(tab, _)| *tab))
    }

    /// Start closing if inactive. Returns `true` if newly started, `false` if
    /// already active (in which case a grace wait is promoted immediately so
    /// the modal is visible when the window is focused).
    pub(crate) fn begin(&mut self, now: Instant) -> bool {
        if let Some(state) = self.state.as_mut() {
            state.modal_shown = true;
            return false;
        }
        self.state = Some(CloseState::new(now));
        self.next_wakeup = None;
        self.last_plan_visible = false;
        true
    }

    /// Cancel closing without modifying any form, document, or running save.
    pub(crate) fn cancel(&mut self) {
        self.state = None;
        self.next_wakeup = None;
        self.last_plan_visible = false;
    }

    /// Evaluate the current plan if a close is active.
    pub(crate) fn evaluate(&mut self, snapshot: &CloseSnapshot, now: Instant) -> Option<ClosePlan> {
        let state = self.state.as_mut()?;
        if snapshot.running_save.is_some() && state.save_origin.is_none() {
            state.save_origin = Some(SaveOrigin::AlreadyRunning);
            if state.current_save_started.is_none() {
                state.current_save_started = Some(state.requested_at);
            }
        }
        let plan = plan_close(snapshot, state, now);
        match &plan {
            ClosePlan::GraceWait { until } => {
                self.next_wakeup = Some(*until);
                self.last_plan_visible = false;
            }
            ClosePlan::Saving { slow_deadline, .. } => {
                state.modal_shown = true;
                self.next_wakeup = *slow_deadline;
                self.last_plan_visible = true;
            }
            ClosePlan::Operation { .. } | ClosePlan::Review { .. } => {
                state.modal_shown = true;
                self.next_wakeup = None;
                self.last_plan_visible = true;
            }
            ClosePlan::Exit(_) => {
                self.next_wakeup = None;
                self.last_plan_visible = false;
            }
        }
        Some(plan)
    }

    pub(crate) fn set_waiting_for_operation(&mut self) {
        if let Some(state) = self.state.as_mut() {
            state.waiting_for_operation = true;
            state.modal_shown = true;
        }
    }

    pub(crate) fn clear_after_abandon_operation(&mut self) {
        if let Some(state) = self.state.as_mut() {
            state.waiting_for_operation = false;
            state.error = None;
            state.modal_shown = true;
        }
    }

    pub(crate) fn begin_save_all(&mut self, unsaved: &[UnsavedDocument], now: Instant) {
        if let Some(state) = self.state.as_mut() {
            state.save_queue = unsaved.iter().cloned().collect();
            state.save_total = unsaved.len();
            state.saves_completed = 0;
            state.save_origin = Some(SaveOrigin::SaveAllFromModal);
            state.current_save_started = Some(now);
            state.active_save_tab = None;
            state.awaiting_save_as = None;
            state.forms_acknowledged = true;
            state.error = None;
            state.modal_shown = true;
        }
    }

    pub(crate) fn next_queued_save(&mut self) -> Option<UnsavedDocument> {
        let state = self.state.as_mut()?;
        if state.active_save_tab.is_some() || state.awaiting_save_as.is_some() {
            return None;
        }
        state.save_queue.pop_front()
    }

    pub(crate) fn mark_awaiting_save_as(&mut self, tab: TabId, document: String) {
        if let Some(state) = self.state.as_mut() {
            state.awaiting_save_as = Some((tab, document));
            state.modal_shown = true;
        }
    }

    pub(crate) fn mark_save_started(&mut self, tab: TabId, now: Instant) {
        if let Some(state) = self.state.as_mut() {
            state.awaiting_save_as = None;
            state.active_save_tab = Some(tab);
            state.current_save_started = Some(now);
            state.modal_shown = true;
        }
    }

    pub(crate) fn on_save_as_cancelled(&mut self) {
        self.cancel();
    }

    pub(crate) fn on_save_as_refused(&mut self, document: String, reason: String) {
        self.fail_save(SaveProblem {
            document,
            kind: SaveFailureKind::Failed,
            detail: reason,
        });
    }

    pub(crate) fn on_save_finished(
        &mut self,
        tab: TabId,
        document: String,
        outcome: Result<(), (SaveFailureKind, String)>,
    ) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        if state.active_save_tab == Some(tab) {
            state.active_save_tab = None;
        }
        match outcome {
            Ok(()) => {
                state.current_save_started = None;
                if state.save_origin == Some(SaveOrigin::SaveAllFromModal) {
                    state.saves_completed += 1;
                    if state.save_queue.is_empty() {
                        state.save_origin = None;
                    }
                } else {
                    state.save_origin = None;
                }
            }
            Err((kind, detail)) => {
                self.fail_save(SaveProblem {
                    document,
                    kind,
                    detail,
                });
            }
        }
    }

    fn fail_save(&mut self, problem: SaveProblem) {
        if let Some(state) = self.state.as_mut() {
            state.save_queue.clear();
            state.active_save_tab = None;
            state.awaiting_save_as = None;
            state.save_origin = None;
            state.current_save_started = None;
            state.forms_acknowledged = false;
            state.discard_acknowledged = false;
            state.error = Some(CloseError::Save(problem));
            state.modal_shown = true;
        }
    }

    pub(crate) fn on_operation_finished(&mut self, kind: OperationKind, failed: Option<String>) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        state.waiting_for_operation = false;
        if let Some(detail) = failed {
            state.error = Some(CloseError::OperationFailed { kind, detail });
            state.modal_shown = true;
        }
    }

    pub(crate) fn acknowledge_discard_or_close(&mut self) {
        if let Some(state) = self.state.as_mut() {
            if matches!(state.error, Some(CloseError::LastTabsFailed(_))) {
                state.last_tabs_acknowledged = true;
            }
            state.forms_acknowledged = true;
            state.discard_acknowledged = true;
            state.error = None;
        }
    }

    pub(crate) fn request_close_without_waiting(&mut self) {
        if let Some(state) = self.state.as_mut() {
            state.forced_exit_without_waiting = true;
        }
    }

    /// Record a failure writing the open-tabs file on exit.
    ///
    /// Returns `true` if exit should stay open and show the error in the close
    /// modal (first normal failure); returns `false` if exit should proceed
    /// anyway (second attempt or "Close without waiting").
    pub(crate) fn hold_for_last_tabs_error(&mut self, mode: ExitMode, detail: String) -> bool {
        if mode == ExitMode::WithoutWaiting {
            return false;
        }
        let state = self
            .state
            .get_or_insert_with(|| CloseState::new(Instant::now()));
        if state.last_tabs_acknowledged || state.last_tabs_error_seen {
            return false;
        }
        state.last_tabs_error_seen = true;
        state.forms_acknowledged = true;
        state.discard_acknowledged = true;
        state.error = Some(CloseError::LastTabsFailed(detail));
        state.modal_shown = true;
        self.last_plan_visible = true;
        true
    }

    #[cfg(test)]
    pub(crate) fn set_requested_at_for_test(&mut self, at: Instant) {
        if let Some(state) = self.state.as_mut() {
            state.requested_at = at;
            if state.current_save_started.is_some() {
                state.current_save_started = Some(at);
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn error(&self) -> Option<&CloseError> {
        self.state.as_ref().and_then(|s| s.error.as_ref())
    }
}
