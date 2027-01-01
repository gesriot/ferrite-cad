// SPDX-License-Identifier: MIT
//! The displayed tab may borrow the evaluator's one candidate while idle.
//! Only Apply can move it into the existing publication protocol.

use super::*;
use ferritecad_document::{DocumentVersion, EditChange};
use std::time::{Duration, Instant};

pub(crate) mod interim;

const DELAY: Duration = Duration::from_millis(32);

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Request {
    pub expected: DocumentVersion,
    pub changes: Vec<EditChange>,
}

pub(super) struct Trial {
    started: Instant,
    input: Arc<Request>,
    address: Address,
    phase: Phase,
    offered: bool,
}

enum Phase {
    Waiting(Instant),
    Computing(CancelToken),
    Ready(Box<ProducedStep>),
    Failed(Arc<Outcome<crate::language::Localized>>),
}

/// The form and viewport use the same state for the entire frame. Only
/// the request and its message can outlive a trial here, never the step.
#[derive(Clone, Debug, Default)]
pub(crate) enum Feedback {
    #[default]
    Idle,
    Pending,
    Ready(Arc<Request>),
    Failed(Arc<Request>, Arc<Outcome<crate::language::Localized>>),
}

impl Feedback {
    pub(crate) fn draw(&self, ui: &mut egui::Ui, input: &Request, directional: bool) {
        let lang = ferritecad_ui::Language::from_ui(ui);
        match self {
            Self::Ready(old) if **old == *input => {
                ui.label(crate::language::tr!(lang, "Preview shown."));
            }
            Self::Failed(old, reason) if **old == *input => {
                let hint = directional
                    .then(|| crate::operation::direction_refusal(lang, &reason.text))
                    .flatten();
                if let Some(hint) = hint {
                    ui.label(hint);
                } else {
                    ui.label(reason.text.as_str(lang));
                }
                reason.shown(lang).disclosure(ui);
            }
            // Nothing was started, for example because the form is out of date.
            Self::Idle => {}
            _ => {
                ui.label(crate::language::tr!(lang, "Calculating preview…"));
            }
        }
    }

    /// Keep the last upload through debounce and calculation. An invalid,
    /// disabled or closed form supplies no input, even on the first frame.
    pub(crate) fn retain_picture<P>(&self, picture: &mut Option<P>, input: Option<&Request>) {
        if input.is_none() || !matches!(self, Self::Ready(_) | Self::Pending) {
            *picture = None;
        }
    }
}

impl Sessions {
    /// Borrow only the uploaded data. Queue discard on the same FIFO before
    /// the next preview or Apply can acquire the evaluator.
    pub(crate) fn input_scene(
        &mut self,
        expected: DocumentVersion,
        changes: Vec<EditChange>,
        cancel: CancelToken,
        deliver: impl FnOnce(Address, Result<LoadedScene>) + Send + 'static,
    ) -> Option<Address> {
        let port = self.owner.as_ref()?.port.clone();
        self.cancel_preview();
        self.issued += 1;
        let address = self.address(self.issued);
        port.edit(
            address,
            self.session.as_mut()?.begin_step(),
            expected,
            changes,
            cancel,
            move |reply| {
                deliver(
                    address,
                    reply.and_then(|mut step| {
                        step.take_scene()
                            .ok_or_else(|| CadError::input("No preceding model was built."))
                    }),
                );
            },
        );
        port.discard(address);
        Some(address)
    }

    pub(crate) fn displayed_trial(&self) -> Option<&LoadedScene> {
        match &self.trial.as_ref()?.phase {
            Phase::Ready(step) => step.scene(),
            _ => None,
        }
    }

    /// Display a running time without replacing the saved outcome of the last command.
    pub(crate) fn activity_line(&self, ctx: &egui::Context) -> std::borrow::Cow<'_, str> {
        let lang = ferritecad_ui::Language::of(ctx);
        if let Some(op) = &self.operation {
            let status = self.status.as_str(lang);
            return crate::elapsed_line(ctx, status, op.started);
        }
        if let Some(trial) = &self.trial
            && matches!(trial.phase, Phase::Computing(_) | Phase::Waiting(_))
        {
            return crate::elapsed_line(
                ctx,
                crate::language::tr!(lang, "Calculating preview…"),
                trial.started,
            );
        }
        self.status.as_str(lang).into()
    }

    /// Keep the viewport height stable when a drag starts and finishes.
    /// Reuse an existing outcome row or put the timer beside the file name.
    pub(crate) fn activity_rows<'a>(
        &'a self,
        ctx: &egui::Context,
        line: &'a str,
    ) -> (std::borrow::Cow<'a, str>, std::borrow::Cow<'a, str>) {
        let document = self.activity_line(ctx);
        if self.status.is_empty()
            && self.operation.is_none()
            && matches!(self.preview_feedback(), Feedback::Pending)
        {
            (format!("{line}   {document}").into(), "".into())
        } else {
            (line.into(), document)
        }
    }

    pub(crate) fn preview_feedback(&self) -> Feedback {
        let Some(trial) = &self.trial else {
            return Feedback::Idle;
        };
        match &trial.phase {
            Phase::Waiting(_) | Phase::Computing(_) => Feedback::Pending,
            Phase::Ready(_) => Feedback::Ready(trial.input.clone()),
            Phase::Failed(reason) => Feedback::Failed(trial.input.clone(), reason.clone()),
        }
    }

    #[cfg(test)]
    pub(crate) fn shown_preview(&self) -> Option<&Request> {
        self.trial
            .as_ref()
            .filter(|trial| matches!(trial.phase, Phase::Ready(_)))
            .map(|trial| trial.input.as_ref())
    }

    /// Called after editing the widgets. Return the next deadline even on
    /// unrelated redraws: another event can replace a scheduled wake-up.
    pub(crate) fn preview(
        &mut self,
        input: Option<Request>,
        now: Instant,
        deliver: impl FnOnce(Address, Result<ProducedStep>) + Send + 'static,
    ) -> Option<Instant> {
        let Some(input) = input.filter(|input| {
            !self.busy()
                && !self.stale_draft
                && !input.changes.is_empty()
                && self
                    .export_source()
                    .is_some_and(|current| current.version() == input.expected)
        }) else {
            self.cancel_preview();
            return None;
        };
        let port = self.owner.as_ref()?.port.clone();
        if self
            .trial
            .as_ref()
            .is_none_or(|trial| *trial.input != input)
        {
            self.cancel_preview();
            self.issued += 1;
            self.trial = Some(Trial {
                started: now,
                input: Arc::new(input),
                address: self.address(self.issued),
                phase: Phase::Waiting(now + DELAY),
                offered: false,
            });
        }
        let trial = self.trial.as_mut()?;
        let Phase::Waiting(deadline) = trial.phase else {
            return None;
        };
        if now < deadline {
            return Some(deadline);
        }
        let address = trial.address;
        let cancel = CancelToken::new();
        trial.phase = Phase::Computing(cancel.clone());
        port.edit(
            address,
            self.session.as_mut()?.begin_step(),
            trial.input.expected,
            trial.input.changes.clone(),
            cancel,
            move |answer| deliver(address, answer),
        );
        None
    }

    /// At most one provisional upload per valid input. Leave the scheduled
    /// exact edit intact even when the first picture could be drawn locally.
    pub(crate) fn take_interim(&mut self) -> Option<&Request> {
        let trial = self.trial.as_mut()?;
        if trial.offered || !matches!(trial.phase, Phase::Waiting(_)) {
            return None;
        }
        trial.offered = true;
        Some(&trial.input)
    }

    /// Stale deliveries never reach the uploader. Upload failure releases the
    /// evaluator just like Cancel and leaves the accepted picture untouched.
    pub(crate) fn finish_preview<P>(
        &mut self,
        address: Address,
        result: Result<ProducedStep>,
        upload: impl FnOnce(&LoadedScene) -> Result<P>,
    ) -> Option<P> {
        let trial = self
            .trial
            .as_mut()
            .filter(|t| t.address == address && matches!(t.phase, Phase::Computing(_)))?;
        match result.and_then(|step| {
            let picture = upload(
                step.scene()
                    .ok_or_else(|| CadError::input("No preview scene was produced."))?,
            )?;
            Ok((step, picture))
        }) {
            Ok((step, picture)) => {
                trial.phase = Phase::Ready(Box::new(step));
                Some(picture)
            }
            Err(error) => {
                let (translated, details) =
                    Outcome::failure(Kind::Apply, &error, self.session.as_ref());
                trial.phase = Phase::Failed(Arc::new(Outcome {
                    text: translated,
                    details: details.map(crate::language::Localized::Raw),
                }));
                if let Some(owner) = &self.owner {
                    owner.port.discard(address);
                }
                None
            }
        }
    }

    pub(crate) fn cancel_preview(&mut self) {
        let Some(trial) = self.trial.take() else {
            return;
        };
        match trial.phase {
            Phase::Computing(cancel) => cancel.cancel(),
            Phase::Ready(_) => {}
            Phase::Waiting(_) | Phase::Failed(_) => return,
        }
        if let Some(owner) = &self.owner {
            owner.port.discard(trial.address);
        }
    }

    pub(super) fn promote(
        &mut self,
        expected: DocumentVersion,
        changes: &[EditChange],
    ) -> Option<(Address, ProducedStep)> {
        let trial = self.trial.as_ref()?;
        if trial.input.expected != expected
            || trial.input.changes != changes
            || !matches!(trial.phase, Phase::Ready(_))
        {
            return None;
        }
        let Trial {
            address,
            phase: Phase::Ready(step),
            ..
        } = self.trial.take()?
        else {
            return None;
        };
        self.install_apply(address.generation, CancelToken::new(), None);
        Some((address, *step))
    }
}

#[cfg(test)]
#[allow(clippy::panic)]
pub(crate) mod tests;
