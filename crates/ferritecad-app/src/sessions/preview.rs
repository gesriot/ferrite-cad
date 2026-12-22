// SPDX-License-Identifier: MIT
//! The displayed tab may borrow the evaluator's one candidate while idle.
//! Only Apply can move it into the existing publication protocol.

use super::*;
use ferritecad_document::{DocumentVersion, EditChange};
use std::time::{Duration, Instant};

const DELAY: Duration = Duration::from_millis(200);

#[derive(Debug, PartialEq)]
pub(crate) struct Request {
    pub expected: DocumentVersion,
    pub changes: Vec<EditChange>,
}

pub(super) struct Trial {
    input: Request,
    address: Address,
    phase: Phase,
}

enum Phase {
    Waiting(Instant),
    Computing(CancelToken),
    Ready(Box<ProducedStep>),
    Failed(String),
}

impl Sessions {
    pub(crate) fn preview_note(&self) -> &str {
        match self.trial.as_ref().map(|trial| &trial.phase) {
            None | Some(Phase::Waiting(_)) => "",
            Some(Phase::Computing(_)) => "Calculating preview…",
            Some(Phase::Ready(_)) => "Preview shown. Turn off Preview to pick geometry.",
            Some(Phase::Failed(reason)) => reason,
        }
    }

    pub(crate) fn shown_preview(&self) -> Option<&Request> {
        self.trial
            .as_ref()
            .filter(|trial| matches!(trial.phase, Phase::Ready(_)))
            .map(|trial| &trial.input)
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
        if self.trial.as_ref().is_none_or(|trial| trial.input != input) {
            self.cancel_preview();
            self.issued += 1;
            self.trial = Some(Trial {
                input,
                address: self.address(self.issued),
                phase: Phase::Waiting(now + DELAY),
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
                // Keep the actionable cause in the form. The full Apply
                // report also lists each dependent object that could not build.
                let reason = ferritecad_eval::RebuildRefusal::from_error(&error)
                    .and_then(|refusal| refusal.report.failed.first())
                    .map_or_else(|| error.to_string(), |failure| failure.message.clone());
                trial.phase = Phase::Failed(format!("Preview failed: {reason}"));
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
