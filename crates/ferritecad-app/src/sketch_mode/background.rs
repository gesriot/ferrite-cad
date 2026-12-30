// SPDX-License-Identifier: MIT
//! One worker per open editor, started on demand. Every request has its own
//! reply channel. Replacing or dropping the receiver retires that request.
use super::Draft;
use ferritecad_document::{EditChange, Sketch};
use ferritecad_kernel::CancelToken;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

type Job = Box<dyn FnOnce() + Send>;

#[derive(Default, Debug)]
pub(super) struct Background {
    sender: Option<Sender<Job>>,
    pending: Option<Pending>,
}

#[derive(Debug)]
struct Pending {
    cancel: CancelToken,
    answer: Receiver<Answer>,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

enum Answer {
    Edit(Box<Draft>),
    Finish(Result<Vec<EditChange>, String>),
}

pub(super) fn expensive(curves: usize, rules: usize) -> bool {
    rules > 0 && curves + rules >= 24
}

impl Draft {
    pub(super) fn busy(&self) -> bool {
        self.background.pending.is_some()
    }

    pub(super) fn interrupt(&mut self) -> bool {
        self.background.pending.take().is_some()
    }

    // Keep simple constructions inline. Count the candidate as well as the
    // original, since adding a pattern can be the first expensive operation.
    pub(super) fn defer(&self, curves: usize, rules: usize) -> bool {
        self.worker_cancel.is_none() && expensive(curves, rules)
    }

    pub(super) fn large(&self) -> bool {
        self.defer(self.state.curves.len(), self.state.constraints.len())
    }

    // Deliberately omit both history stacks and the owning channels.
    pub(super) fn snapshot(&self, cancel: CancelToken) -> Self {
        Self {
            exact_drag: self.exact_drag,
            worker_cancel: Some(cancel),
            background: Background::default(),
            state: self.state.clone(),
            original: self.original.clone(),
            opened_curves: self.opened_curves.clone(),
            planes: self.planes.clone(),
            plane: self.plane,
            offset: self.offset.clone(),
            sketch: self.sketch,
            name: self.name.clone(),
            parameter_names: self.parameter_names.clone(),
            units: self.units,
            inputs: self.inputs.clone(),
            construction: self.construction,
            tool: self.tool,
            pending: self.pending.clone(),
            pin_first: self.pin_first,
            message: String::new(),
            rejected: None,
            proposals: Vec::new(),
            preview_selected: None,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    fn submit(&mut self, run: impl FnOnce(Self) -> Answer + Send + 'static) {
        self.interrupt();
        self.clear_message();
        let cancel = CancelToken::new();
        let copy = self.snapshot(cancel.clone());
        let token = cancel.clone();
        let (reply, answer) = mpsc::channel();
        let job = Box::new(move || {
            if !cancel.is_cancelled() {
                let result = run(copy);
                if !cancel.is_cancelled() {
                    let _ = reply.send(result);
                }
            }
        });
        if self.background.sender.is_none() {
            let (sender, receive) = mpsc::channel::<Job>();
            if std::thread::Builder::new()
                .name("sketch solve".into())
                .spawn(move || {
                    for run in receive {
                        run();
                    }
                })
                .is_err()
            {
                self.message = "Could not start the sketch solver.".into();
                return;
            }
            self.background.sender = Some(sender);
        }
        let job: Job = job;
        if self
            .background
            .sender
            .as_ref()
            .is_some_and(|sender| sender.send(job).is_ok())
        {
            self.background.pending = Some(Pending {
                cancel: token,
                answer,
            });
        } else {
            self.background.sender = None;
            self.message = "The sketch solver stopped.".into();
        }
    }

    pub(super) fn edit_later(&mut self, edit: impl FnOnce(&mut Draft) + Send + 'static) {
        self.submit(move |mut copy| {
            edit(&mut copy);
            Answer::Edit(Box::new(copy))
        });
    }

    pub(super) fn diagnose_later(&mut self, stored: Sketch) {
        self.edit_later(move |copy| match copy.solve(&stored) {
            Ok(result) => copy.state.report = result.map(|(_, report)| report),
            Err(error) => {
                copy.message = copy.units.error(&error);
                copy.state.conflict = super::issues::Diagnosis::from_error(&error, &copy.message);
            }
        });
    }

    pub(super) fn finish_later(&mut self) {
        self.submit(|copy| Answer::Finish(copy.changes()));
    }

    pub(super) fn poll(&mut self) -> Option<Vec<EditChange>> {
        let pending = self.background.pending.as_ref()?;
        let result = pending.answer.try_recv();
        if matches!(result, Err(TryRecvError::Empty)) {
            return None;
        }
        self.background.pending = None;
        match result {
            Ok(Answer::Edit(done)) => {
                if !done.undo.is_empty() {
                    self.undo
                        .push(std::mem::replace(&mut self.state, done.state));
                    self.redo.clear();
                    self.pending = done.pending;
                } else {
                    self.state.report = done.state.report;
                    self.state.conflict = done.state.conflict;
                }
                self.message = done.message;
                self.proposals = done.proposals;
                self.rejected = done.rejected;
                self.preview_selected = done.preview_selected;
            }
            Ok(Answer::Finish(Ok(changes))) => return Some(changes),
            Ok(Answer::Finish(Err(message))) => self.message = message,
            Err(_) => {
                self.background.sender = None;
                self.message = "The sketch solver stopped.".into();
            }
        }
        None
    }
}
