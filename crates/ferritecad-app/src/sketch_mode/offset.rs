// SPDX-License-Identifier: MIT
//! The drawing owns the chain. Only the pick and a disposable preview
//! live here, outside draft history.
use super::Draft;
use ferritecad_document::{OffsetChain, OffsetSide, Point2, SketchGeometry};
use ferritecad_types::{StableEntityId, Tolerance};
use std::collections::BTreeSet;

#[derive(Debug)]
pub(super) struct Tool {
    distance: String,
    keep_distance: bool,
    pub selected: BTreeSet<StableEntityId>,
    chain: Option<OffsetChain>,
    preview: Option<(OffsetSide, Result<Vec<SketchGeometry>, String>)>,
}

impl Default for Tool {
    fn default() -> Self {
        Self {
            selected: BTreeSet::new(),
            distance: "1".into(),
            keep_distance: false,
            chain: None,
            preview: None,
        }
    }
}

fn next_parameter(draft: &Draft) -> String {
    (1..)
        .map(|i| format!("Offset{i}"))
        .find(|name| {
            !draft.parameter_names.contains(name) && !draft.state.lengths.contains_key(name)
        })
        .expect("available parameter name")
}

impl Tool {
    pub fn reset(&mut self) {
        self.selected.clear();
        self.chain = None;
        self.clear_preview();
    }

    pub fn clear_preview(&mut self) {
        self.preview = None;
    }

    pub fn preview(&self) -> &[SketchGeometry] {
        match &self.preview {
            Some((_, Ok(curves))) => curves,
            _ => &[],
        }
    }

    pub fn panel(&mut self, ui: &mut egui::Ui, draft: &mut Draft) -> bool {
        use crate::language::{phrases, tr};
        let lang = ferritecad_ui::Language::from_ui(ui);
        ui.horizontal(|ui| {
            ui.label(format!(
                "{} ({})",
                tr!(lang, "Distance"),
                draft.units.length_unit()
            ));
            if ui
                .add(ferritecad_ui::number(
                    egui::TextEdit::singleline(&mut self.distance).desired_width(80.),
                ))
                .changed()
            {
                self.clear_preview();
                draft.clear_message();
            }
        });
        ui.horizontal(|ui| {
            if ui
                .checkbox(&mut self.keep_distance, tr!(lang, "Keep distance"))
                .changed()
            {
                draft.clear_message();
            }
            if !self.keep_distance {
                ui.small(tr!(lang, "Numbers only"));
            }
            if self.keep_distance {
                if self.chain.is_some() {
                    ui.label(phrases::creates_parameter(lang, &next_parameter(draft)));
                } else {
                    ui.label(tr!(lang, "Edit in Parameters"));
                }
            }
        });
        if self.chain.is_some() {
            ui.label(tr!(lang, "Pick a side. Esc clears the chain."));
        } else {
            ui.label(tr!(lang, "Pick a line, arc or circle."));
        }
        self.chain.is_some()
    }

    pub fn picking(&self) -> bool {
        self.chain.is_none()
    }

    pub fn point(
        &mut self,
        draft: &mut Draft,
        pick: Option<StableEntityId>,
        point: Point2,
        click: bool,
    ) -> Result<(), String> {
        let lang = draft.lang;
        let Some(chain) = &self.chain else {
            if click {
                let anchor =
                    pick.ok_or_else(|| crate::language::tr!(lang, "Pick a line, arc or circle."))?;
                let chain = OffsetChain::connected(
                    &draft.state.curves,
                    anchor,
                    Tolerance::default().linear(),
                )
                .map_err(|e| e.to_string())?;
                self.selected = chain.curves().collect();
                draft.clear_message();
                self.chain = Some(chain);
            }
            return Ok(());
        };
        let Some(side) = chain.side_at(point) else {
            self.clear_preview();
            return Err(crate::language::tr!(lang, "Move to one side of the chain.").into());
        };
        let expression = self
            .keep_distance
            .then(|| {
                draft
                    .inputs
                    .value(&self.distance, draft.units.length_unit(), None)
            })
            .transpose()
            .map_err(|e| e.to_string())?;
        let amount = match &expression {
            Some(e) => e.value(),
            None => crate::quantity::number(&self.distance, draft.units.length_unit())
                .map_err(|e| e.to_string())?,
        };
        // Moving on the same side needs neither a new intersection search
        // nor a solve. Changing the field or chain clears this cache.
        if self.preview.as_ref().is_none_or(|(old, _)| *old != side) {
            draft.clear_message();
            self.preview = Some((side, chain.preview(amount, side).map_err(|e| e.to_string())));
        }
        if let Some((_, Err(reason))) = &self.preview {
            return Err(reason.clone());
        }
        if click {
            let name = self.keep_distance.then(|| next_parameter(draft));
            let change = chain.change(draft.sketch, amount, side, name);
            draft.apply_with_length(change, expression)?;
            self.reset();
        }
        Ok(())
    }
}
