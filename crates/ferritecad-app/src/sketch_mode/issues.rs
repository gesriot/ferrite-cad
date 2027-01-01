// SPDX-License-Identifier: MIT
//! The solver names constraints by identity. A refused change may name a rule
//! that was never inserted, or a proposed value different from the stored one.
use super::{draft::Draft, rules::Selection};
use ferritecad_document::{SketchConstraint, SketchConstraintRule};
use ferritecad_eval::SketchConflict;
use ferritecad_types::{CadError, StableEntityId};
use std::collections::BTreeSet;

pub(super) const CONFLICT: egui::Color32 = egui::Color32::from_rgb(255, 108, 100);
pub(super) const REDUNDANT: egui::Color32 = egui::Color32::from_rgb(255, 199, 74);

// Keep the words that belong to these links. The draft may later report
// a different problem while its stored drawing is still unsolved.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Diagnosis {
    facts: SketchConflict,
    message: String,
}

impl Diagnosis {
    pub(super) fn from_error(error: &CadError, message: &str) -> Option<Self> {
        Some(Self {
            facts: SketchConflict::of(error)?.clone(),
            message: message.to_owned(),
        })
    }
}

#[derive(Default)]
pub(super) struct Marks {
    rules: BTreeSet<StableEntityId>,
    curves: BTreeSet<StableEntityId>,
    conflict: bool,
}

impl Marks {
    fn add(&mut self, id: StableEntityId, rule: &SketchConstraintRule) {
        self.rules.insert(id);
        self.curves.extend(rule.curves());
        self.curves
            .extend(rule.points().into_iter().map(|point| point.curve));
    }

    pub fn curve(&self, id: StableEntityId) -> Option<egui::Color32> {
        self.curves.contains(&id).then(|| self.colour())
    }

    pub fn rule(&self, id: StableEntityId) -> Option<egui::Color32> {
        self.rules.contains(&id).then(|| self.colour())
    }

    fn colour(&self) -> egui::Color32 {
        if self.conflict { CONFLICT } else { REDUNDANT }
    }
}

impl Draft {
    pub(super) fn clear_message(&mut self) {
        self.rejected = None;
        self.proposals.clear();
        self.preview_selected = None;
        self.message.clear();
    }

    pub(super) fn is_proposal(&self, id: StableEntityId) -> bool {
        self.proposals.iter().any(|p| p.id == id)
    }

    pub(super) fn refused(&mut self, error: CadError) {
        let message = self.units.error(&error);
        self.refused_with_message(error, message);
    }

    pub(super) fn refused_with_message(&mut self, error: CadError, message: String) {
        self.clear_message();
        self.message = message;
        if let Some(conflict) = Diagnosis::from_error(&error, &self.message) {
            // Distance can propose both Parallel and a dimension. Preview each
            // rejected rule without putting its ID in the drawing or its history.
            self.proposals = conflict
                .facts
                .constraints()
                .iter()
                .filter(|c| !self.state.constraints.iter().any(|r| r.id == c.id()))
                .map(|c| SketchConstraint {
                    id: c.id(),
                    rule: c.rule().clone(),
                })
                .collect();
            self.rejected = Some(conflict);
        }
    }

    fn conflict(&self) -> Option<&Diagnosis> {
        self.rejected.as_ref().or(self.state.conflict.as_ref())
    }

    // The links replace only the diagnostic they represent. A different
    // refusal (invalid input, for instance) must still be visible.
    pub(super) fn other_message(&self) -> Option<&str> {
        if let Some(conflict) = self.conflict()
            && self.message == conflict.message
        {
            return None;
        }
        Some(&self.message)
    }

    fn redundant(&self) -> &[StableEntityId] {
        self.state.report.as_ref().map_or(&[], |r| r.redundant())
    }

    pub(super) fn marks(&self) -> Marks {
        let mut marks = Marks::default();
        if let Some(conflict) = self.conflict() {
            marks.conflict = true;
            for c in conflict.facts.constraints() {
                marks.add(c.id(), c.rule());
            }
        } else if !self.redundant().is_empty() {
            for rule in &self.state.constraints {
                if self.redundant().contains(&rule.id) {
                    marks.add(rule.id, &rule.rule);
                }
            }
        }
        marks
    }

    pub(super) fn issues(&mut self, ui: &mut egui::Ui) {
        use crate::language::{phrases, tr};
        let lang = ferritecad_ui::Language::from_ui(ui);
        let mut clicked = None;
        if let Some(conflict) = self.conflict() {
            ui.colored_label(
                ui.visuals().error_fg_color,
                tr!(lang, "These constraints disagree:"),
            );
            for c in conflict.facts.constraints() {
                let label = crate::language::messages::sketch(lang, c.label());
                let label = if self.is_proposal(c.id()) {
                    phrases::not_added_constraint(lang, &label)
                } else {
                    label
                };
                if ui
                    .link(egui::RichText::new(label).color(ui.visuals().error_fg_color))
                    .clicked()
                {
                    clicked = Some(c.id());
                }
            }
        } else if !self.redundant().is_empty() {
            // Removing an unrelated curve can renumber operands without a new solve.
            let labels = self.labels();
            for &id in self.redundant() {
                let label = phrases::redundant_constraint(
                    lang,
                    &crate::language::messages::sketch(lang, labels.constraint(id)),
                );
                if ui
                    .link(egui::RichText::new(label).color(ui.visuals().warn_fg_color))
                    .clicked()
                {
                    clicked = Some(id);
                }
            }
        }
        if let Some(rule) = self
            .proposals
            .iter()
            .filter(|c| !c.rule.is_reference())
            .find_map(|c| c.rule.as_reference().ok())
            && ui.button(tr!(lang, "Add as reference")).clicked()
        {
            self.add_rule(rule, super::rules::Button::Distance);
        }
        if let Some(id) = clicked {
            self.select(Some(Selection::Constraint(id)), false);
        }
    }
}
