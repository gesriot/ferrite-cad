// SPDX-License-Identifier: MIT
//! One disclosure for every form that shows the result of a document edit.
use super::Sessions;
use crate::language::{Language, Localized, text, tr};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Outcome<T> {
    pub(crate) text: T,
    pub(crate) details: Option<T>,
}

impl Sessions {
    pub(crate) fn outcome(&self, lang: Language) -> Outcome<&str> {
        Outcome {
            text: self.status.as_str(lang),
            details: self
                .refusal
                .as_ref()
                .filter(|r| r.text == self.status.as_str(Language::English))
                .and_then(|r| r.details.as_deref()),
        }
    }
}

impl Outcome<String> {
    pub(super) fn failure(
        kind: super::Kind,
        error: &ferritecad_types::CadError,
        session: Option<&ferritecad_jobs::DocumentSession>,
    ) -> (Localized, Option<String>) {
        use super::{CheckpointKind, Kind};
        use ferritecad_eval::RebuildRefusal;
        let detail = crate::language::messages::error(Language::Russian, error);
        let text = match kind {
            _ if error.kind() == ferritecad_types::ErrorKind::Cancellation => {
                text!("Cancelled; nothing was changed.").into()
            }
            Kind::Checkpoint(CheckpointKind::Create) => Localized::pair(
                format!("The checkpoint was not created: {error}"),
                format!("Не удалось создать контрольную точку: {detail}"),
            ),
            Kind::Checkpoint(CheckpointKind::Restore) => Localized::pair(
                format!("The checkpoint was not restored: {error}"),
                format!("Не удалось восстановить контрольную точку: {detail}"),
            ),
            Kind::Checkpoint(CheckpointKind::Delete) => Localized::pair(
                format!("The checkpoint was not deleted: {error}"),
                format!("Не удалось удалить контрольную точку: {detail}"),
            ),
            _ => {
                let refusal = RebuildRefusal::window(
                    error,
                    session.map(|s| s.current().units()).unwrap_or_default(),
                );
                Localized::pair(
                    format!("Could not apply the change: {refusal}"),
                    format!(
                        "Не удалось применить изменение: {}",
                        crate::language::messages::diagnostic(Language::Russian, &refusal)
                    ),
                )
            }
        };
        (text, RebuildRefusal::details(error))
    }
}

impl Outcome<Localized> {
    pub(crate) fn shown(&self, lang: Language) -> Outcome<&str> {
        Outcome {
            text: self.text.as_str(lang),
            details: self.details.as_deref(),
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
            let lang = Language::from_ui(ui);
            egui::CollapsingHeader::new(tr!(lang, "Identifiers"))
                .id_salt(("edit refusal", details.as_ref()))
                .show(ui, |ui| {
                    let details = egui::RichText::new(crate::language::messages::identifiers(
                        lang,
                        details.as_ref(),
                    ))
                    .monospace();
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
