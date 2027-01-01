// SPDX-License-Identifier: MIT
//! One collapsed entry per embedded file. Rows are placements, not shared definitions.
use super::*;
use crate::sketch_facts::Source;
use ferritecad_document::{ImportedStep, ObjectPayload};
use ferritecad_types::OccurrenceId;
use std::collections::BTreeSet;

#[derive(Debug, Default)]
pub(crate) struct Tree {
    version: Option<DocumentVersion>,
    imports: Vec<usize>,
    claimed: BTreeSet<(ObjectId, OccurrenceId)>,
    open: Option<ObjectId>,
    selected: Option<OccurrenceId>,
    search: String,
    reveal: bool,
    parts: Vec<Part>,
}

#[derive(Debug)]
struct Part {
    occurrence: OccurrenceId,
    name: String,
    lower: String,
    available: bool,
}

pub(super) fn findings(ui: &mut egui::Ui, step: &ImportedStep) {
    let lang = ferritecad_ui::Language::from_ui(ui);
    if !step.diagnostics_at_import.is_empty() {
        egui::CollapsingHeader::new(crate::language::phrases::reader_notes(
            lang,
            step.diagnostics_at_import.len(),
        ))
        .id_salt("Reader notes")
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("reading notes")
                .max_height(96.)
                .show(ui, |ui| {
                    for message in &step.diagnostics_at_import {
                        ui.label(crate::language::messages::reader_note(lang, message));
                    }
                });
        });
    }
}

impl Tree {
    fn sync(&mut self, source: &Source) {
        if self.version == Some(source.version) {
            return;
        }
        *self = Self {
            version: Some(source.version),
            ..Default::default()
        };
        for (index, row) in source.objects.iter().enumerate() {
            match &row.payload {
                ObjectPayload::ImportedStep(_) => self.imports.push(index),
                ObjectPayload::StepBody(p) => {
                    self.claimed.insert((p.import, p.occurrence));
                }
                _ => {}
            }
        }
    }
    pub(crate) fn pick(&mut self, source: &Source, occurrence: Option<OccurrenceId>) {
        self.sync(source);
        self.selected = None;
        let Some(occurrence) = occurrence else { return };
        for i in 0..self.imports.len() {
            let index = self.imports[i];
            let row = &source.objects[index];
            if let ObjectPayload::ImportedStep(s) = &row.payload
                && s.leaves().any(|p| p.occurrence == occurrence)
            {
                self.expand(row.id, s);
                self.selected = Some(occurrence);
                self.search.clear();
                self.reveal = true;
                return;
            }
        }
    }

    pub(super) fn available(&self) -> Option<(ObjectId, OccurrenceId)> {
        let occurrence = self.selected?;
        self.parts
            .iter()
            .any(|p| p.occurrence == occurrence && p.available)
            .then_some((self.open?, occurrence))
    }

    fn expand(&mut self, id: ObjectId, step: &ImportedStep) {
        if self.open == Some(id) {
            return;
        }
        self.open = Some(id);
        self.parts = step
            .leaves()
            .map(|leaf| {
                let name = step.part_name(leaf);
                Part {
                    occurrence: leaf.occurrence,
                    name: name.to_owned(),
                    lower: name.to_lowercase(),
                    available: !self.claimed.contains(&(id, leaf.occurrence)),
                }
            })
            .collect();
    }

    fn placements(&mut self, ui: &mut egui::Ui) -> Option<OccurrenceId> {
        let lang = ferritecad_ui::Language::from_ui(ui);
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .desired_width(f32::INFINITY)
                .hint_text(crate::language::tr!(lang, "Find part…")),
        );
        let filter = self.search.to_lowercase();
        let rows: Vec<_> = self
            .parts
            .iter()
            .enumerate()
            .filter(|(_, part)| part.lower.contains(&filter))
            .collect();
        let count = rows.iter().filter(|(_, part)| part.available).count();
        ui.small(crate::language::phrases::step_parts_summary(
            lang,
            rows.len(),
            count,
        ));
        let height = ui.spacing().interact_size.y;
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("occurrences")
            .max_height(7. * height + 6. * ui.spacing().item_spacing.y)
            .auto_shrink([false, true]);
        if std::mem::take(&mut self.reveal)
            && let Some(i) = rows
                .iter()
                .position(|(_, p)| Some(p.occurrence) == self.selected)
        {
            let stride = height + ui.spacing().item_spacing.y;
            scroll = scroll.vertical_scroll_offset((i.saturating_sub(2) as f32) * stride);
        }
        scroll.show_rows(ui, height, rows.len(), |ui, visible| {
            for &(i, part) in &rows[visible] {
                let body_tag = crate::language::tr!(lang, "Body");
                let label = if part.available {
                    format!("{}. {}", i + 1, part.name)
                } else {
                    format!("{}. {body_tag} · {}", i + 1, part.name)
                };
                let selected = self.selected == Some(part.occurrence);
                let button = egui::Button::selectable(selected, &label).truncate();
                // Justified in a left layout, so that long and short names line up.
                let response = ui
                    .allocate_ui_with_layout(
                        egui::vec2(ui.available_width(), height),
                        egui::Layout::top_down_justified(egui::Align::LEFT),
                        |ui| ui.add(button.min_size(egui::vec2(0., height))),
                    )
                    .inner;
                if response.on_hover_text(&label).clicked() {
                    self.selected = Some(part.occurrence);
                }
            }
        });
        let (i, part) = rows
            .into_iter()
            .find(|(_, p)| Some(p.occurrence) == self.selected)?;
        ui.label(format!("{}. {}", i + 1, part.name));
        part.available.then_some(part.occurrence)
    }

    fn actions(
        &self,
        ui: &mut egui::Ui,
        id: ObjectId,
        choice: Option<OccurrenceId>,
    ) -> Option<Form> {
        let lang = ferritecad_ui::Language::from_ui(ui);
        let mut form = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    choice.is_some(),
                    egui::Button::new(crate::language::tr!(lang, "Make body")),
                )
                .clicked()
                && let Some(occ) = choice
            {
                let mut f = Form::new(Operation::One, self.version);
                let mut reading = Reading::default();
                reading
                    .batch
                    .changes
                    .push(ferritecad_jobs::part_body(id, occ));
                f.reading = Some(reading);
                form = Some(f);
            }
            let any = self.parts.iter().any(|p| p.available);
            if ui
                .add_enabled(
                    any,
                    egui::Button::new(crate::language::tr!(lang, "Make all bodies")),
                )
                .on_hover_text(crate::language::tr!(
                    lang,
                    "Convert every usable part in this file, including parts outside the search."
                ))
                .clicked()
            {
                form = Some(Form::new(Operation::Convert(id), self.version));
            }
        });
        if ui
            .button(crate::language::tr!(lang, "Replace source…"))
            .clicked()
        {
            form = Some(Form::new(Operation::Replace(id), self.version));
        }
        form
    }

    fn draw(&mut self, ui: &mut egui::Ui, source: &Source, enabled: bool) -> Option<Form> {
        self.sync(source);
        let mut form = None;
        for i in 0..self.imports.len() {
            let index = self.imports[i];
            let row = &source.objects[index];
            let ObjectPayload::ImportedStep(s) = &row.payload else {
                continue;
            };
            let id = row.id;
            let name = source.object_name(id);
            let expanded = self.open == Some(id);
            let arrow = if expanded { "−" } else { "+" };
            let label = format!("{arrow} STEP · {name}");
            if ui
                .add(egui::Button::selectable(expanded, &label).truncate())
                .on_hover_text(name)
                .clicked()
            {
                if expanded {
                    self.open = None;
                } else {
                    self.expand(id, s);
                }
                self.selected = None;
                self.search.clear();
            }
            if self.open != Some(id) {
                continue;
            }
            form = ui
                .push_id(id, |ui| {
                    if let Some(file) = &s.source_name {
                        ui.label(file);
                    }
                    findings(ui, s);
                    let choice = self.placements(ui);
                    let answer = ui
                        .add_enabled_ui(enabled, |ui| self.actions(ui, id, choice))
                        .inner;
                    ui.separator();
                    answer
                })
                .inner;
        }
        form
    }
}

impl Editor {
    pub(crate) fn import(&mut self, version: Option<DocumentVersion>) {
        self.form = Some(Box::new(Form::new(Operation::Import, version)));
    }

    pub(crate) fn model(&mut self, ui: &mut egui::Ui, source: Option<&Source>, enabled: bool) {
        let lang = ferritecad_ui::Language::from_ui(ui);
        let mut button = egui::Button::new(crate::language::tr!(lang, "Import STEP…"));
        if source.is_none() {
            // The start page lists this under New and Open.
            button = button.min_size(egui::vec2(ui.available_width(), 32.));
        }
        if ui.add_enabled(enabled, button).clicked() {
            self.import(source.map(|s| s.version));
        }
        if let Some(source) = source
            && let Some(form) = self.tree.draw(ui, source, enabled)
        {
            self.form = Some(Box::new(form));
        }
    }
}
