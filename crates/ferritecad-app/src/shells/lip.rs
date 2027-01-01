// SPDX-License-Identifier: MIT
use super::*;
use crate::feature_field::Field;
use ferritecad_document::LipDimensions;

#[derive(Debug)]
pub(super) struct Form {
    pub selection: Selection,
    groove: ObjectId,
    fitted: bool,
    pub height: Field,
    thickness: Field,
    clearance: Field,
    draft: Field,
    fillet: Field,
}

impl Form {
    pub fn new(source: &Source, id: Option<ObjectId>) -> Box<Self> {
        let inputs = source.inputs();
        let field = |slot, value| Field::new(&inputs, source, id, slot, value);
        Box::new(Self {
            selection: Selection::new(source),
            groove: ObjectId::new(),
            fitted: false,
            height: field(ExpressionSlot::LipHeight, 1.5),
            thickness: field(ExpressionSlot::LipThickness, 1.),
            clearance: field(ExpressionSlot::LipClearance, 0.2),
            draft: field(ExpressionSlot::LipDraft, 0.),
            fillet: field(ExpressionSlot::LipFillet, 0.),
        })
    }

    pub fn fit(&mut self, stock: &fitting::Stock, face: fitting::Face) {
        self.selection.suggest(stock, face, false);
        if !self.fitted
            && let Some(width) = stock.band_width(face)
        {
            self.fitted = true;
            // The strip estimate uses tessellated arcs. Round the suggestion
            // to avoid displaying chord error as a design dimension.
            let scale = ((width / 3.).min(1.) * 100.).round().max(1.) / 100.;
            self.thickness.text = crate::quantity::shown(scale, self.thickness.unit);
            self.clearance.text = crate::quantity::shown(0.2 * scale, self.clearance.unit);
            let depth = self
                .selection
                .lid
                .as_ref()
                .and_then(|(_, p)| stock.faces.get(&p.reference.meaning))
                .and_then(|&lid| stock.thickness(lid, stock.centre(lid)))
                .unwrap_or(5.);
            self.height.text =
                crate::quantity::shown((1.5 * scale).min(depth * 0.5), self.height.unit);
        }
    }

    pub fn pair(
        &self,
        wall: &EdgeTarget,
        id: ObjectId,
        faces: Vec<EntityReference>,
        lang: ferritecad_ui::Language,
    ) -> Result<Vec<EditChange>> {
        use crate::language::{phrases::object_prefix, tr};
        let (lid, pick) = self.selection.lid.as_ref().ok_or_else(|| {
            CadError::input(tr!(lang, "Choose a face on a second body for the groove."))
        })?;
        let dimensions = Box::new(LipDimensions {
            height: self.height.expression()?,
            thickness: self.thickness.expression()?,
            clearance: self.clearance.expression()?,
            draft: self.draft.expression()?,
            fillet: self.fillet.expression()?,
        });
        let mut changes = wall.addition_for(
            id,
            FeatureAddition::Lip { faces, dimensions },
            object_prefix(lang, "Lip"),
        )?;
        changes.extend(lid.addition_for(
            self.groove,
            FeatureAddition::Groove {
                faces: vec![pick.reference],
                lip: id,
            },
            object_prefix(lang, "Groove"),
        )?);
        Ok(changes)
    }
    pub fn edit(&self, id: ObjectId, changes: &mut Vec<EditChange>) -> Result<()> {
        for field in [
            &self.height,
            &self.thickness,
            &self.clearance,
            &self.draft,
            &self.fillet,
        ] {
            if let Some(old) = &field.saved {
                let new = field.expression()?;
                if &new != old {
                    changes.push(crate::quantity::change(id, field.slot, old, new));
                }
            }
        }
        Ok(())
    }
    pub fn unchanged(&self) -> bool {
        [
            &self.height,
            &self.thickness,
            &self.clearance,
            &self.draft,
            &self.fillet,
        ]
        .iter()
        .all(|f| {
            f.saved
                .as_ref()
                .is_some_and(|old| f.expression().as_ref().is_ok_and(|v| v == old))
        })
    }
    pub fn draw(&mut self, ui: &mut egui::Ui) -> bool {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        self.height.draw(ui, tr!(lang, "Height"))
            | self.thickness.draw(ui, tr!(lang, "Thickness"))
            | self.clearance.draw(ui, tr!(lang, "Clearance"))
            | self.draft.draw(ui, tr!(lang, "Draft"))
            | self.fillet.draw(ui, tr!(lang, "Top radius"))
    }
}
#[derive(Debug, Clone, Copy)]
pub(super) enum Pair {
    Lip,
    Snap,
    Joint,
}

#[derive(Debug)]
pub(super) struct Selection {
    targets: Vec<EdgeTarget>,
    pub lid: Option<(EdgeTarget, PickedEntity)>,
    suggested: bool,
}

impl Selection {
    pub fn new(source: &Source) -> Self {
        Self {
            targets: source
                .fillet_bodies
                .iter()
                .filter_map(|c| c.target.clone())
                .collect(),
            lid: None,
            suggested: false,
        }
    }
    pub fn suggest(&mut self, stock: &fitting::Stock, face: fitting::Face, joint: bool) {
        if self.lid.is_some() && !self.suggested {
            return;
        }
        self.lid = stock.mate(face, joint).and_then(|(body, other)| {
            let target = self.targets.iter().find(|t| t.body == body)?;
            Some((target.clone(), other))
        });
        self.suggested = self.lid.is_some();
    }

    pub fn pick(
        &mut self,
        pair: Pair,
        ui: &mut egui::Ui,
        picker: &mut edge_selection::Picker,
        rim: &mut Vec<PickedEntity>,
        labels: &edge_selection::Labels,
        refusal: &mut Option<String>,
    ) -> bool {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        ui.label(if self.targets.len() < 2 {
            match pair {
                Pair::Snap => tr!(lang, "Add a second body for the catch."),
                Pair::Joint => tr!(lang, "Add a second body for the sockets."),
                Pair::Lip => tr!(
                    lang,
                    "Add a second body for the lid before fitting a groove."
                ),
            }
        } else if rim.is_empty() {
            match pair {
                Pair::Snap => tr!(lang, "Choose the mounting face for the hook."),
                Pair::Joint => tr!(lang, "Choose the rectangular end for the fingers."),
                Pair::Lip => tr!(lang, "Choose the end of the housing wall."),
            }
        } else if self.lid.is_none() {
            match pair {
                Pair::Snap => tr!(lang, "Choose the inside wall of the second body."),
                Pair::Joint => tr!(lang, "Choose the matching end of the second plate."),
                Pair::Lip => tr!(lang, "Choose the facing end of the lid on another body."),
            }
        } else if self.suggested {
            tr!(
                lang,
                "Matching face selected. Click another face to replace it."
            )
        } else {
            tr!(lang, "Click another face on either body to replace it.")
        });
        let mut changed = false;
        for choice in picker.input(ui, Kind::Face) {
            let face = match choice {
                Ok(face) => face,
                Err(error) => {
                    *refusal = Some(error);
                    continue;
                }
            };
            let owner = picker.face_owner(face.reference.meaning);
            let Some(target) = self.targets.iter().find(|t| Some(t.body) == owner) else {
                *refusal = Some(tr!(lang, "Choose a face on a native body with a solid.").into());
                continue;
            };
            if target.body == picker.body() {
                rim.clear();
                rim.push(face);
            } else {
                self.suggested = false;
                self.lid = Some((target.clone(), face));
            }
            changed = true;
            *refusal = None;
        }
        if let Some(item) = rim.first() {
            picker.row(
                ui,
                item,
                format!(
                    "{} · {}",
                    match pair {
                        Pair::Snap => tr!(lang, "Hook"),
                        Pair::Joint => tr!(lang, "Fingers"),
                        Pair::Lip => tr!(lang, "Lip"),
                    },
                    crate::language::messages::geometry(lang, &labels.describe(item))
                ),
            );
        }
        if let Some((_, item)) = &self.lid {
            picker.row(
                ui,
                item,
                format!(
                    "{} · {}",
                    match pair {
                        Pair::Snap => tr!(lang, "Catch"),
                        Pair::Joint => tr!(lang, "Sockets"),
                        Pair::Lip => tr!(lang, "Groove"),
                    },
                    crate::language::messages::geometry(lang, &labels.describe(item))
                ),
            );
        }
        changed
    }
}
