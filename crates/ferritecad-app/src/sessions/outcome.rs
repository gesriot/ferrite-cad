// SPDX-License-Identifier: MIT
//! One disclosure for every form that shows the result of a document edit.
use super::Sessions;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Outcome<T> {
    pub(crate) text: T,
    pub(crate) details: Option<T>,
}

impl Sessions {
    pub(crate) fn outcome(&self) -> Outcome<&str> {
        Outcome {
            text: &self.status,
            details: self
                .refusal
                .as_ref()
                .filter(|r| r.text == self.status)
                .and_then(|r| r.details.as_deref()),
        }
    }
}

impl Outcome<String> {
    pub(super) fn failure(
        kind: super::Kind,
        error: &ferritecad_types::CadError,
        session: Option<&ferritecad_jobs::DocumentSession>,
    ) -> Self {
        use super::{CheckpointKind, Kind};
        use ferritecad_eval::RebuildRefusal;
        let text = match kind {
            _ if error.kind() == ferritecad_types::ErrorKind::Cancellation => {
                "Cancelled; nothing was changed.".to_owned()
            }
            Kind::Checkpoint(CheckpointKind::Create) => {
                format!("The checkpoint was not created: {error}")
            }
            Kind::Checkpoint(CheckpointKind::Restore) => {
                format!("The checkpoint was not restored: {error}")
            }
            Kind::Checkpoint(CheckpointKind::Delete) => {
                format!("The checkpoint was not deleted: {error}")
            }
            _ => format!(
                "Could not apply the change: {}",
                RebuildRefusal::window(
                    error,
                    session.map(|s| s.current().units()).unwrap_or_default()
                )
            ),
        };
        Self {
            text,
            details: RebuildRefusal::details(error),
        }
    }
}

impl Outcome<&str> {
    pub(crate) fn saved(self) -> Outcome<String> {
        Outcome {
            text: self.text.to_owned(),
            details: self.details.map(str::to_owned),
        }
    }
}

impl<T: AsRef<str>> Outcome<T> {
    pub(crate) fn draw(&self, ui: &mut egui::Ui, prefix: &str) {
        let text = self.text.as_ref();
        if prefix.is_empty() || self.details.is_some() {
            ui.label(text);
        } else {
            ui.label(format!("{prefix}{text}"));
        }
        self.disclosure(ui);
    }

    pub(crate) fn disclosure(&self, ui: &mut egui::Ui) {
        if let Some(details) = &self.details {
            egui::CollapsingHeader::new("Identifiers")
                .id_salt(("edit refusal", details.as_ref()))
                .show(ui, |ui| {
                    let details = egui::RichText::new(details.as_ref()).monospace();
                    ui.add(egui::Label::new(details).wrap().selectable(true));
                });
        }
    }
}

#[cfg(test)]
impl<'a> From<&'a str> for Outcome<&'a str> {
    fn from(text: &'a str) -> Self {
        Self {
            text,
            details: None,
        }
    }
}
