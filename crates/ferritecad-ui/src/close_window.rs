// SPDX-License-Identifier: MIT
//! Unified window-close modal dialog.

use crate::i18n::{Language, ui_tr};

/// User choice returned by [`close_window_modal`].
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum CloseWindowAction {
    #[default]
    None,
    SaveAll,
    DiscardAll,
    Close,
    CloseWhenFinished,
    StopAndClose,
    CloseWithoutWaiting,
    Cancel,
}

/// Content shown inside the single window-close modal.
#[derive(Debug, Clone, Copy)]
pub enum CloseWindowPhase<'a> {
    /// A model, document-creation, or export operation is currently running.
    Operation { description: &'a str, waiting: bool },
    /// A Save or Save As is running.
    Saving {
        description: &'a str,
        allow_close_without_waiting: bool,
    },
    /// Unsaved documents, edited open forms, or an error holding exit.
    Review {
        documents: &'a [String],
        forms: &'a [String],
        error: Option<&'a str>,
    },
}

/// Parameters for [`close_window_modal`].
#[derive(Debug, Clone, Copy)]
pub struct CloseWindowModal<'a> {
    pub phase: CloseWindowPhase<'a>,
}

/// Render the window-close modal when present and return the chosen action.
pub fn close_window_modal(
    ctx: &egui::Context,
    modal: Option<CloseWindowModal<'_>>,
) -> CloseWindowAction {
    let Some(modal) = modal else {
        return CloseWindowAction::None;
    };
    let lang = Language::of(ctx);
    let mut action = CloseWindowAction::None;

    let response = egui::Modal::new(egui::Id::new("close-window-modal")).show(ctx, |ui| {
        ui.set_width((ctx.content_rect().width() - 64.0).clamp(280.0, 480.0));
        ui.heading(ui_tr!(lang, "Close FerriteCAD"));
        ui.add_space(6.0);

        match modal.phase {
            CloseWindowPhase::Operation {
                description,
                waiting,
            } => {
                ui.add(egui::Label::new(description).wrap());
                if waiting {
                    ui.add_space(4.0);
                    ui.small(ui_tr!(lang, "Waiting for the operation to finish…"));
                }
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    if !waiting && ui.button(ui_tr!(lang, "Close when finished")).clicked() {
                        action = CloseWindowAction::CloseWhenFinished;
                    }
                    if ui.button(ui_tr!(lang, "Stop and close")).clicked() {
                        action = CloseWindowAction::StopAndClose;
                    }
                    if ui.button(ui_tr!(lang, "Cancel")).clicked() {
                        action = CloseWindowAction::Cancel;
                    }
                });
            }
            CloseWindowPhase::Saving {
                description,
                allow_close_without_waiting,
            } => {
                ui.add(egui::Label::new(description).wrap());
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    if allow_close_without_waiting
                        && ui.button(ui_tr!(lang, "Close without waiting")).clicked()
                    {
                        action = CloseWindowAction::CloseWithoutWaiting;
                    }
                    if ui.button(ui_tr!(lang, "Cancel")).clicked() {
                        action = CloseWindowAction::Cancel;
                    }
                });
            }
            CloseWindowPhase::Review {
                documents,
                forms,
                error,
            } => {
                egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 180.0).clamp(80.0, 340.0))
                    .id_salt("close-window-review")
                    .show(ui, |ui| {
                        if let Some(message) = error {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(message).color(ui.visuals().error_fg_color),
                                )
                                .wrap(),
                            );
                            ui.add_space(6.0);
                        }
                        if !documents.is_empty() {
                            let prompt = if documents.len() == 1 {
                                ui_tr!(lang, "This document has unsaved changes:")
                            } else {
                                ui_tr!(lang, "These documents have unsaved changes:")
                            };
                            ui.add(egui::Label::new(prompt).wrap());
                            ui.add_space(4.0);
                            for doc in documents {
                                ui.add(egui::Label::new(format!("• {doc}")).wrap());
                            }
                            if !forms.is_empty() {
                                ui.add_space(6.0);
                            }
                        }
                        if !forms.is_empty() {
                            for line in forms {
                                ui.add(egui::Label::new(line).wrap());
                            }
                        }
                    });
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    if !documents.is_empty() {
                        let (save_label, discard_label) = if documents.len() == 1 {
                            (ui_tr!(lang, "Save"), ui_tr!(lang, "Discard"))
                        } else {
                            (ui_tr!(lang, "Save all"), ui_tr!(lang, "Discard all"))
                        };
                        if ui.button(save_label).clicked() {
                            action = CloseWindowAction::SaveAll;
                        }
                        if ui.button(discard_label).clicked() {
                            action = CloseWindowAction::DiscardAll;
                        }
                        if ui.button(ui_tr!(lang, "Cancel")).clicked() {
                            action = CloseWindowAction::Cancel;
                        }
                    } else {
                        if ui.button(ui_tr!(lang, "Close")).clicked() {
                            action = CloseWindowAction::Close;
                        }
                        if ui.button(ui_tr!(lang, "Cancel")).clicked() {
                            action = CloseWindowAction::Cancel;
                        }
                    }
                });
            }
        }
    });

    if action == CloseWindowAction::None && response.should_close() {
        action = CloseWindowAction::Cancel;
    }
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(output: &egui::FullOutput) -> Vec<String> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    fn centre(output: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
        output
            .shapes
            .iter()
            .find_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) if text.galley.text() == label => {
                    Some(text.visual_bounding_rect().center())
                }
                _ => None,
            })
    }

    fn render(
        ctx: &egui::Context,
        modal: Option<CloseWindowModal<'_>>,
        events: Vec<egui::Event>,
    ) -> (egui::FullOutput, CloseWindowAction) {
        let mut action = CloseWindowAction::None;
        let output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                events,
                ..Default::default()
            },
            |ui| {
                action = close_window_modal(ui.ctx(), modal);
            },
        );
        (output, action)
    }

    fn click(ctx: &egui::Context, modal: CloseWindowModal<'_>, label: &str) -> CloseWindowAction {
        // Let the modal measure itself and settle at its centred position.
        render(ctx, Some(modal), Vec::new());
        render(ctx, Some(modal), Vec::new());
        let (out, _) = render(ctx, Some(modal), Vec::new());
        let pos = centre(&out, label)
            .unwrap_or_else(|| panic!("button {label:?} not found in {:?}", texts(&out)));
        let (_, action) = render(
            ctx,
            Some(modal),
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        action
    }

    #[test]
    fn single_and_multi_unsaved_buttons_and_russian_labels() {
        let ctx = egui::Context::default();
        let one = vec!["part.fcad".to_owned()];
        let two = vec!["a.fcad".to_owned(), "b.fcad".to_owned()];
        let forms = vec!["The Fillet form will close without applying.".to_owned()];

        let single_modal = CloseWindowModal {
            phase: CloseWindowPhase::Review {
                documents: &one,
                forms: &forms,
                error: None,
            },
        };
        assert_eq!(
            click(&ctx, single_modal, "Save"),
            CloseWindowAction::SaveAll
        );
        assert_eq!(
            click(&ctx, single_modal, "Discard"),
            CloseWindowAction::DiscardAll
        );
        assert_eq!(
            click(&ctx, single_modal, "Cancel"),
            CloseWindowAction::Cancel
        );

        let multi_modal = CloseWindowModal {
            phase: CloseWindowPhase::Review {
                documents: &two,
                forms: &[],
                error: Some("Could not save a.fcad"),
            },
        };
        assert_eq!(
            click(&ctx, multi_modal, "Save all"),
            CloseWindowAction::SaveAll
        );
        assert_eq!(
            click(&ctx, multi_modal, "Discard all"),
            CloseWindowAction::DiscardAll
        );

        Language::set(&ctx, Language::Russian);
        let (out, _) = render(&ctx, Some(multi_modal), Vec::new());
        let shown = texts(&out);
        assert!(shown.iter().any(|t| t == "Закрыть FerriteCAD"));
        assert!(shown.iter().any(|t| t == "Сохранить все"));
        assert!(shown.iter().any(|t| t == "Не сохранять все"));
        assert!(shown.iter().any(|t| t == "Отмена"));
        assert_eq!(
            click(&ctx, multi_modal, "Сохранить все"),
            CloseWindowAction::SaveAll
        );
    }

    #[test]
    fn forms_only_operation_and_saving_phases_expose_expected_actions() {
        let ctx = egui::Context::default();
        let forms = vec!["The Fillet form will close without applying.".to_owned()];
        let forms_only = CloseWindowModal {
            phase: CloseWindowPhase::Review {
                documents: &[],
                forms: &forms,
                error: None,
            },
        };
        assert_eq!(click(&ctx, forms_only, "Close"), CloseWindowAction::Close);

        let op_modal = CloseWindowModal {
            phase: CloseWindowPhase::Operation {
                description: "Operation «Apply» is running.",
                waiting: false,
            },
        };
        assert_eq!(
            click(&ctx, op_modal, "Close when finished"),
            CloseWindowAction::CloseWhenFinished
        );
        assert_eq!(
            click(&ctx, op_modal, "Stop and close"),
            CloseWindowAction::StopAndClose
        );

        let saving_fast = CloseWindowModal {
            phase: CloseWindowPhase::Saving {
                description: "Saving… closing when done.",
                allow_close_without_waiting: false,
            },
        };
        let (out, _) = render(&ctx, Some(saving_fast), Vec::new());
        assert!(!texts(&out).iter().any(|t| t == "Close without waiting"));
        assert_eq!(
            click(&ctx, saving_fast, "Cancel"),
            CloseWindowAction::Cancel
        );

        let saving_slow = CloseWindowModal {
            phase: CloseWindowPhase::Saving {
                description: "Saving… closing when done.",
                allow_close_without_waiting: true,
            },
        };
        assert_eq!(
            click(&ctx, saving_slow, "Close without waiting"),
            CloseWindowAction::CloseWithoutWaiting
        );
    }
}
