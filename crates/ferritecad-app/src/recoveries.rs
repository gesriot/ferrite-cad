// SPDX-License-Identifier: MIT
//! The window's side of crash recovery (§30M): what the start-up list offers,
//! which Recover is in flight, and the sentences a person reads. Which records
//! exist, whether one may be recovered and what recovering it makes are
//! `ferritecad_jobs::recovery`'s answers; nothing here reads a record.

use std::thread::JoinHandle;

use ferritecad_jobs::{RecordId, RecoveryEntry, RecoveryListing, RecoveryStore, RecoverySummary};
use ferritecad_kernel::CancelToken;
use ferritecad_types::Result;

/// Which Recover an answer belongs to.
pub(crate) type RecoverGeneration = u64;

#[derive(Default)]
pub(crate) struct Recoveries {
    store: Option<RecoveryStore>,
    /// Why there are no crash copies at all, when there are none to be had.
    unavailable: Option<crate::language::Localized>,
    offers: Vec<RecoverySummary>,
    refused: Vec<crate::language::Localized>,
    /// Later was pressed: the list stays out of the way for this run.
    hidden: bool,
    issued: RecoverGeneration,
    /// The Recover whose answer may still reach the screen.
    current: Option<(RecoverGeneration, RecordId)>,
    /// What stops that Recover's worker, which may be waiting for a reader of the
    /// record (§30S): Cancel and the window's end cancel it, and it gives its answer
    /// at once instead of at the end of its bound.
    cancel: CancelToken,
    workers: Vec<JoinHandle<()>>,
    /// What the last Recover or Delete did.
    outcome: Option<crate::language::Localized>,
}

impl Recoveries {
    pub(crate) fn new(store: Result<RecoveryStore>) -> Self {
        match store {
            Ok(store) => Self {
                store: Some(store),
                ..Self::default()
            },
            Err(error) => {
                let text = error.to_string();
                Self {
                    unavailable: Some(crate::language::Localized::from_phrase(|lang| {
                        crate::language::phrases::recovery_unavailable(lang, &text)
                    })),
                    ..Self::default()
                }
            }
        }
    }

    pub(crate) fn store(&self) -> Option<&RecoveryStore> {
        self.store.as_ref()
    }

    /// What the folder holds now. Shown once at start and after a Delete, unless
    /// Later hid the list.
    pub(crate) fn listed(&mut self, listing: Result<RecoveryListing>) {
        self.offers.clear();
        self.refused.clear();
        match listing {
            Ok(listing) => {
                for entry in listing.entries {
                    match entry {
                        RecoveryEntry::Recoverable(summary) => {
                            self.offers.push(summary);
                        }
                        RecoveryEntry::Refused(refusal) => {
                            let kind = refusal.kind.as_str().to_owned();
                            let err = refusal.error.to_string();
                            self.refused
                                .push(crate::language::Localized::from_phrase(|lang| {
                                    crate::language::phrases::recovery_refused(lang, &kind, &err)
                                }));
                        }
                    }
                }
            }
            Err(error) => {
                let text = error.to_string();
                self.refused
                    .push(crate::language::Localized::from_phrase(|lang| {
                        crate::language::phrases::recovery_folder_error(lang, &text)
                    }));
            }
        }
    }

    pub(crate) fn later(&mut self) {
        self.hidden = true;
    }

    pub(crate) fn record_at(&self, index: usize) -> Option<&RecoverySummary> {
        self.offers.get(index)
    }

    pub(crate) fn running(&self) -> bool {
        self.current.is_some()
    }

    /// The words this frame shows. The list is empty while hidden.
    pub(crate) fn offers(
        &self,
        lang: ferritecad_ui::Language,
    ) -> Vec<ferritecad_ui::RecoveryOffer<'_>> {
        if self.hidden {
            return Vec::new();
        }
        self.offers
            .iter()
            .map(|summary| {
                let date =
                    crate::dates::Date::new(summary.written_unix_ms, crate::dates::now(), lang);
                let contents =
                    crate::language::phrases::translate_contents(lang, &summary.contents);
                ferritecad_ui::RecoveryOffer {
                    name: &summary.name,
                    written: format!("{} · {contents}", date.short),
                    exact: date.exact,
                }
            })
            .collect()
    }

    pub(crate) fn refused(&self, lang: ferritecad_ui::Language) -> Vec<String> {
        if self.hidden {
            Vec::new()
        } else {
            self.refused
                .iter()
                .map(|r| r.as_str(lang).to_owned())
                .collect()
        }
    }

    pub(crate) fn outcome(&self, lang: ferritecad_ui::Language) -> Option<&str> {
        self.outcome
            .as_ref()
            .or(self.unavailable.as_ref())
            .map(|text| text.as_str(lang))
    }

    /// Starts a Recover. `spawn` is handed the generation to label its answer with
    /// and the token that stops its waiting.
    pub(crate) fn begin(
        &mut self,
        record: RecordId,
        spawn: impl FnOnce(RecoverGeneration, CancelToken) -> JoinHandle<()>,
    ) -> Option<RecoverGeneration> {
        if self.running() || self.store.is_none() {
            return None;
        }
        self.reap();
        self.issued += 1;
        let generation = self.issued;
        self.cancel = CancelToken::new();
        self.workers.push(spawn(generation, self.cancel.clone()));
        self.current = Some((generation, record));
        self.outcome = Some(crate::language::text!("Recovering…").into());
        Some(generation)
    }

    /// Cancel: the Recover in flight stops waiting. Its answer still arrives and is
    /// refused as a cancelled one; nothing is opened and the copy is kept.
    pub(crate) fn cancel(&self) {
        self.cancel.cancel();
    }

    /// Whether this answer is the one the window waits for.
    pub(crate) fn accepts(&self, generation: RecoverGeneration) -> bool {
        self.current
            .is_some_and(|(current, _)| current == generation)
    }

    /// The Recover is over. On success the copy is the open document now and
    /// leaves the list; on failure it stays there and so does the document.
    pub(crate) fn finish(
        &mut self,
        generation: RecoverGeneration,
        shown: std::result::Result<(), String>,
    ) {
        let Some((_, record)) = self.current.take_if(|(current, _)| *current == generation) else {
            return;
        };
        self.reap();
        match shown {
            Ok(()) => {
                if let Some(index) = self.offers.iter().position(|offer| offer.record == record) {
                    let summary = self.offers.remove(index);
                    let name = summary.name;
                    self.outcome = Some(crate::language::Localized::from_phrase(|lang| {
                        crate::language::phrases::recovered_document(lang, &name)
                    }));
                }
            }
            Err(message) => {
                self.outcome = Some(crate::language::Localized::from_phrase(|lang| {
                    crate::language::phrases::recovery_failed(lang, &message)
                }));
            }
        }
    }

    /// A Delete or a listing is over.
    pub(crate) fn deleted(&mut self, outcome: impl Into<crate::language::Localized>) {
        self.outcome = Some(outcome.into());
    }

    fn reap(&mut self) {
        let (done, running): (Vec<_>, Vec<_>) = std::mem::take(&mut self.workers)
            .into_iter()
            .partition(JoinHandle::is_finished);
        self.workers = running;
        for worker in done {
            let _ = worker.join();
        }
    }

    /// Joins every worker. Their answers change nothing any more.
    pub(crate) fn stop_all(&mut self) {
        self.cancel.cancel();
        self.current = None;
        for worker in self.workers.drain(..) {
            let _ = worker.join();
        }
    }
}
