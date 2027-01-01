// SPDX-License-Identifier: MIT
//! A small editor in Details. The committed model owns every reported number.
use crate::language::{Language, phrases, tr};
use crate::sketch_facts::Source;
use ferritecad_document::{DocumentVersion, EditChange, Material};
use ferritecad_jobs::EditRequest;
use ferritecad_types::{ObjectId, Unit};
use std::path::Path;

const PRESETS: [(&str, f64); 4] = [
    ("Aluminium", 2700.),
    ("Steel", 7850.),
    ("Copper", 8960.),
    ("Brass", 8500.),
];

#[derive(Default, Debug)]
pub(crate) struct Editor {
    draft: Option<Draft>,
    pub pending: Option<EditRequest>,
}

#[derive(Debug)]
struct Draft {
    version: DocumentVersion,
    object: ObjectId,
    name: String,
    initial_name: String,
    density: String,
    original: String,
    preset: Option<usize>,
    initial_preset: Option<usize>,
}

impl Draft {
    fn new(
        version: DocumentVersion,
        object: ObjectId,
        material: Option<&Material>,
        unit: Unit,
    ) -> Self {
        let name = material.map_or("", Material::name).to_owned();
        let density = material
            .map(|m| (m.density_kg_m3() / Material::density_unit(unit).1).to_string())
            .unwrap_or_default();
        let preset = PRESETS.iter().position(|&(label, kg)| {
            material.is_some_and(|m| m.name() == label && m.density_kg_m3() == kg)
        });
        Self {
            version,
            object,
            initial_name: name.clone(),
            name,
            original: density.clone(),
            density,
            initial_preset: preset,
            preset,
        }
    }

    fn has_input(&self) -> bool {
        self.preset != self.initial_preset
            || self.name != self.initial_name
            || self.density != self.original
    }

    fn fields(
        &mut self,
        ui: &mut egui::Ui,
        unit: Unit,
        saved: Option<&Material>,
    ) -> Option<Option<Material>> {
        let lang = Language::from_ui(ui);
        let (symbol, scale) = Material::density_unit(unit);
        let preset_label = |name: &str| match name {
            "Aluminium" => tr!(lang, "Aluminium"),
            "Steel" => tr!(lang, "Steel"),
            "Copper" => tr!(lang, "Copper"),
            "Brass" => tr!(lang, "Brass"),
            _ => tr!(lang, "Custom"),
        };
        egui::ComboBox::from_id_salt("material")
            .selected_text(
                self.preset
                    .map_or(tr!(lang, "Custom"), |i| preset_label(PRESETS[i].0)),
            )
            .show_ui(ui, |ui| {
                for (i, (name, density)) in PRESETS.into_iter().enumerate() {
                    if ui
                        .selectable_value(&mut self.preset, Some(i), preset_label(name))
                        .clicked()
                    {
                        self.name = name.to_owned();
                        self.density = (density / scale).to_string();
                    }
                }
                ui.selectable_value(&mut self.preset, None, tr!(lang, "Custom"));
            });
        let value = if let Some(i) = self.preset {
            let (name, density) = PRESETS[i];
            let material = Material::new(name, density).expect("preset");
            if saved != Some(&material) {
                ui.label(material.description(unit));
            }
            Ok(material)
        } else {
            ui.label(tr!(lang, "Name"));
            ui.text_edit_singleline(&mut self.name);
            ui.label(phrases::density_label(lang, symbol));
            ui.add(ferritecad_ui::number(egui::TextEdit::singleline(
                &mut self.density,
            )));
            let density = if self.density == self.original
                && let Some(old) = saved
            {
                old.density_kg_m3()
            } else {
                self.density
                    .trim()
                    .replace(',', ".")
                    .parse::<f64>()
                    .unwrap_or(f64::NAN)
                    * scale
            };
            Material::new(&self.name, density)
        };
        if let Err(error) = &value
            && (!self.density.is_empty() || !self.name.is_empty())
        {
            ui.label(error.to_string());
        }
        let mut result = None;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    value.as_ref().is_ok_and(|m| Some(m) != saved),
                    egui::Button::new(tr!(lang, "Apply material")),
                )
                .clicked()
            {
                result = Some(value.ok());
            }
            if ui
                .add_enabled(saved.is_some(), egui::Button::new(tr!(lang, "Clear")))
                .clicked()
            {
                result = Some(None);
            }
        });
        result
    }
}

impl Editor {
    pub(crate) fn has_input(&self) -> bool {
        self.draft.as_ref().is_some_and(Draft::has_input)
    }

    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        source: &Source,
        path: &Path,
        object: ObjectId,
        idle: bool,
    ) {
        let lang = Language::from_ui(ui);
        let Some(row) = source.mass.bodies.iter().find(|r| r.body == object) else {
            return;
        };
        let unit = source.sketch_units.length_unit();
        let saved = row.material.as_ref();
        if self
            .draft
            .as_ref()
            .is_none_or(|d| d.version != source.version || d.object != object)
        {
            self.draft = Some(Draft::new(source.version, object, saved, unit));
        }
        let draft = self.draft.as_mut().expect("selected body");
        ui.add_enabled_ui(idle && source.refusal.is_none(), |ui| {
            egui::CollapsingHeader::new(tr!(lang, "Material"))
                .id_salt("Material")
                .show(ui, |ui| {
                    if let Some(material) = draft.fields(ui, unit, saved) {
                        self.pending = Some(EditRequest {
                            source: path.into(),
                            destination: Default::default(),
                            expected: draft.version,
                            changes: vec![EditChange::SetMaterial { object, material }],
                        });
                    }
                });
        });
        if let Some(material) = saved {
            ui.label(material.description(unit));
            if let Some(properties) = row.properties {
                ui.label(properties.description(unit));
            } else {
                ui.label(tr!(lang, "Mass unavailable for this result."));
            }
        } else {
            ui.label(tr!(lang, "Choose a material to calculate mass."));
        }
        if source.mass.bodies.len() > 1 {
            ui.strong(tr!(lang, "Total"));
            if let Some(properties) = source.mass.total {
                ui.label(properties.description(unit));
            } else {
                ui.label(tr!(lang, "Each body needs a material and a valid result."));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        feature_parity::native,
        sessions::tests::tabs::Drawn,
        sketch_mode::tests::{
            widgets::{Ui, text},
            window::{apply, open, version},
        },
    };
    use ferritecad_document::Document;
    use ferritecad_types::Result;

    #[test]
    fn body_details_apply_and_undo_material_in_both_display_systems() -> Result<()> {
        if !native() {
            return Ok(());
        }
        for length in [Unit::Millimeter, Unit::Inch] {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("plate.fcad");
            let mut d = Document::create_with(&path, length, Unit::Degree)?;
            let body = ferritecad_fixtures::result_sets::plate(&mut d)?.body;
            d.close()?;
            let mut w = open(&path, Drawn::Native);
            let before = version(&w);
            let mut ui = Ui::new(&mut w);
            crate::commands::select_row(
                w.scene.edit_source.as_ref().expect("source"),
                w.tabs.model_navigation(w.sessions.tab()),
                (body, None, None),
            );
            ui.press(&mut w, "Material", true);
            ui.press(&mut w, "Custom", true);
            ui.press(&mut w, "Steel", true);
            ui.press(&mut w, "Apply material", true);
            let req = w
                .creates
                .sketch
                .take_model_request()
                .expect("material edit");
            assert_eq!(
                req.changes,
                [EditChange::SetMaterial {
                    object: body,
                    material: Some(Material::new("Steel", 7850.)?)
                }]
            );
            assert!(apply(&mut w, req));
            let facts = w.scene.edit_source.as_ref().expect("facts");
            let total = facts.mass.total.expect("mass");
            assert!((total.mass_kg - 0.1884).abs() < 1e-12);
            crate::commands::select_row(
                facts,
                w.tabs.model_navigation(w.sessions.tab()),
                (body, None, None),
            );
            let labels = text(&ui.settle(&mut w)).join(" ");
            assert!(
                labels.contains("Centre of mass") && labels.contains("Moments of inertia"),
                "{labels}"
            );
            assert_eq!(
                labels.matches(Material::density_unit(length).0).count(),
                1,
                "{labels}"
            );
            w.step(true);
            assert_eq!(version(&w), before);
            assert!(
                w.scene
                    .edit_source
                    .as_ref()
                    .expect("facts")
                    .mass
                    .total
                    .is_none()
            );
            w.step(false);
            assert_eq!(
                w.scene.edit_source.as_ref().expect("facts").mass.total,
                Some(total)
            );
        }
        Ok(())
    }
}
