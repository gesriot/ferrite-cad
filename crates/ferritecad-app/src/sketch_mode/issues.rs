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
    pub(super) fn from_error(error: &CadError) -> Option<Self> {
        Some(Self {
            facts: SketchConflict::of(error)?.clone(),
            message: error.to_string(),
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
        self.proposal = None;
        self.preview_selected = false;
        self.message.clear();
    }

    pub(super) fn refused(&mut self, error: CadError) {
        self.clear_message();
        self.message = error.to_string();
        if let Some(conflict) = Diagnosis::from_error(&error) {
            // Add attempts exactly one new constraint. Show its marker without
            // inserting that ID into selection, history or the Finish request.
            self.proposal = conflict
                .facts
                .constraints()
                .iter()
                .find(|c| !self.state.constraints.iter().any(|r| r.id == c.id()))
                .map(|c| SketchConstraint {
                    id: c.id(),
                    rule: c.rule().clone(),
                });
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
        let mut clicked = None;
        if let Some(conflict) = self.conflict() {
            ui.colored_label(CONFLICT, "These constraints disagree:");
            for c in conflict.facts.constraints() {
                let proposal = self.proposal.as_ref().is_some_and(|p| p.id == c.id());
                let label = if proposal {
                    format!("{} (not added)", c.label())
                } else {
                    c.label().to_owned()
                };
                if ui
                    .link(egui::RichText::new(label).color(CONFLICT))
                    .clicked()
                {
                    clicked = Some(c.id());
                }
            }
        } else if !self.redundant().is_empty() {
            // Removing an unrelated curve can renumber operands without a new solve.
            let labels = self.labels();
            for &id in self.redundant() {
                let label = format!("Redundant: {}", labels.constraint(id));
                if ui
                    .link(egui::RichText::new(label).color(REDUNDANT))
                    .clicked()
                {
                    clicked = Some(id);
                }
            }
        }
        if let Some(id) = clicked {
            self.select(Some(Selection::Constraint(id)), false);
        }
    }
}
