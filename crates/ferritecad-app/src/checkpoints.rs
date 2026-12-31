// SPDX-License-Identifier: MIT
//! The window's side of named checkpoints (§30N): whether Create, Restore and
//! Delete may be pressed, and the words the panel shows. What a checkpoint is and
//! what each action makes belong to `ferritecad_jobs` (the steps) and
//! `ferritecad_document` (the catalog); the operation runs through `Sessions`.

use ferritecad_document::{
    CheckpointEntry, MAX_CHECKPOINT_BYTES, MAX_CHECKPOINT_NAME_CHARS, MAX_CHECKPOINTS,
};
use ferritecad_jobs::Snapshot;

/// Whether each kind of button may be pressed now, and if not why, in a sentence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Availability {
    pub(crate) create: Result<(), String>,
    /// Restore and Delete.
    pub(crate) act: Result<(), String>,
}

/// The one predicate the panel's buttons and the handlers both ask. `settled`:
/// nothing reads or replaces the document (no Open, New, export, Apply, Undo,
/// Save or Recover in flight); `form_open`: a form describes the picture.
pub(crate) fn availability(
    settled: bool,
    form_open: bool,
    current: Option<&Snapshot>,
    name: &str,
) -> Availability {
    availability_in(
        settled,
        form_open,
        current,
        name,
        ferritecad_ui::Language::English,
    )
}

pub(crate) fn availability_in(
    settled: bool,
    form_open: bool,
    current: Option<&Snapshot>,
    name: &str,
    lang: ferritecad_ui::Language,
) -> Availability {
    let shared = if current.is_none() {
        Err(crate::language::tr!(lang, "Open or create a document first.").to_owned())
    } else if !settled {
        Err(crate::language::tr!(lang, "Wait for the current operation to finish.").to_owned())
    } else if form_open {
        Err(crate::language::tr!(
            lang,
            "Close the open form first: a checkpoint keeps the accepted model, not a draft."
        )
        .to_owned())
    } else {
        Ok(())
    };
    let listed = current.map(|snapshot| {
        snapshot
            .checkpoints()
            .map_err(|error| format!("The checkpoint list cannot be read: {error}"))
    });
    let act = match (&shared, &listed) {
        (Err(reason), _) => Err(reason.clone()),
        (Ok(()), Some(Err(reason))) => Err(reason.clone()),
        _ => Ok(()),
    };
    let create = act.clone().and_then(|()| {
        ferritecad_document::checkpoint_name(name).map_err(|_| {
            crate::language::phrases::checkpoint_name_refusal(lang, MAX_CHECKPOINT_NAME_CHARS)
        })?;
        match listed {
            Some(Ok(entries)) if entries.len() >= MAX_CHECKPOINTS => Err(
                crate::language::phrases::checkpoint_limit_refusal(lang, MAX_CHECKPOINTS),
            ),
            _ => Ok(()),
        }
    });
    Availability { create, act }
}

/// One row's words: its name, when it was made, and whether it holds the model
/// on screen.
pub(crate) fn rows_in(
    snapshot: &Snapshot,
    lang: ferritecad_ui::Language,
) -> Vec<(String, crate::dates::Date, bool)> {
    let drawn = snapshot.drawn_model();
    snapshot
        .checkpoints()
        .unwrap_or_default()
        .iter()
        .map(|entry| {
            (
                entry.name.clone(),
                shown_time_in(entry, lang),
                entry.model == drawn,
            )
        })
        .collect()
}

/// How much of the limits this version uses, in one line.
pub(crate) fn usage_in(snapshot: &Snapshot, lang: ferritecad_ui::Language) -> String {
    let entries = snapshot.checkpoints().unwrap_or_default();
    let bytes: u64 = entries.iter().map(|entry| entry.bytes).sum();
    let mib = |bytes: u64| bytes as f64 / (1024.0 * 1024.0);
    crate::language::phrases::checkpoint_usage(
        lang,
        entries.len(),
        MAX_CHECKPOINTS,
        mib(bytes),
        mib(MAX_CHECKPOINT_BYTES),
    )
}

pub(crate) fn shown_time(entry: &CheckpointEntry) -> crate::dates::Date {
    shown_time_in(entry, ferritecad_ui::Language::English)
}

pub(crate) fn shown_time_in(
    entry: &CheckpointEntry,
    lang: ferritecad_ui::Language,
) -> crate::dates::Date {
    crate::dates::Date::checkpoint_in(&entry.created_at, crate::dates::now(), lang)
}
