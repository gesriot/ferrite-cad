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
    pub(crate) fn plain(text: String) -> Self {
        Self {
            text,
            details: None,
        }
    }

    pub(super) fn refusal(text: &str, details: String) -> Self {
        Self {
            text: text.to_owned(),
            details: Some(details),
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
            egui::CollapsingHeader::new("Details")
                .id_salt(("edit refusal", details.as_ref()))
                .show(ui, |ui| {
                    ui.add(egui::Label::new(details.as_ref()).wrap().selectable(true));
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
