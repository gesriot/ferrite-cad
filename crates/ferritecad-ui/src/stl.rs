// SPDX-License-Identifier: MIT
//! Choosing durable bodies and tessellation settings. No document or kernel.

use crate::i18n::{Language, ui_tr};
use ferritecad_types::ObjectId;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum StlChoice {
    #[default]
    Waiting,
    Begin,
    BeginThreeMf,
    Save,
    Cancel,
}

#[derive(Debug, Clone)]
pub struct StlBodyRow {
    pub id: ObjectId,
    pub label: String,
}

#[derive(Debug, Clone)]
pub struct StlExportForm {
    pub three_mf: bool,
    pub open_in_slicer: bool,
    pub imports: Vec<(String, bool)>,
    pub count: String,
    pub length_unit: ferritecad_types::Unit,
    pub angle_unit: ferritecad_types::Unit,
    pub bodies: Vec<StlBodyRow>,
    pub selected: Vec<ObjectId>,
    pub hovered: Option<ObjectId>,
    pub separate: bool,
    pub linear_mm: String,
    pub angular_rad: String,
    pub error: Option<String>,
}

pub fn stl_export_form(ui: &mut egui::Ui, form: Option<&mut StlExportForm>) -> StlChoice {
    let Some(form) = form else {
        return StlChoice::Waiting;
    };
    let lang = Language::from_ui(ui);
    let mut choice = StlChoice::Waiting;
    ui.group(|ui| {
        ui.strong(if form.three_mf {
            ui_tr!(lang, "Export 3MF")
        } else {
            ui_tr!(lang, "Export STL")
        });
        ui.label(ui_tr!(lang, "Choose bodies"));
        form.hovered = None;
        egui::ScrollArea::vertical()
            .id_salt("stl bodies")
            .max_height(150.0)
            .show(ui, |ui| {
                for (label, checked) in &mut form.imports {
                    if ui.checkbox(checked, label.as_str()).changed() {
                        form.error = None;
                        form.count.clear();
                    }
                }
                for body in &form.bodies {
                    let mut checked = form.selected.contains(&body.id);
                    let response = ui.checkbox(&mut checked, &body.label);
                    if response.hovered() {
                        form.hovered = Some(body.id);
                    }
                    if response.changed() {
                        form.count.clear();
                        if checked {
                            form.selected.push(body.id);
                        } else {
                            form.selected.retain(|id| *id != body.id);
                        }
                        form.error = None;
                    }
                }
            });
        if !form.three_mf && form.selected.len() > 1 {
            ui.radio_value(
                &mut form.separate,
                true,
                ui_tr!(lang, "Separate files by body name"),
            );
            ui.radio_value(&mut form.separate, false, ui_tr!(lang, "One combined STL"));
        }
        let any = !form.selected.is_empty() || form.imports.iter().any(|(_, selected)| *selected);
        accuracy(ui, form, any, lang);
        ui.label(ui_tr!(
            lang,
            "Exports the current model's selected bodies, including hidden geometry and unsaved changes."
        ));
        if let Some(error) = &form.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        let save = if form.three_mf {
            ui_tr!(lang, "Save 3MF…")
        } else if form.selected.len() > 1 && form.separate {
            ui_tr!(lang, "Choose folder…")
        } else {
            ui_tr!(lang, "Save STL…")
        };
        ui.horizontal(|ui| {
            if ui.add_enabled(any, egui::Button::new(save)).clicked() {
                choice = StlChoice::Save;
            }
            let cancel = if form.three_mf {
                ui_tr!(lang, "Cancel 3MF")
            } else {
                ui_tr!(lang, "Cancel STL")
            };
            if ui.button(cancel).clicked() {
                choice = StlChoice::Cancel;
            }
        });
    });
    choice
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PublishedStl<'a> {
    pub destination: &'a str,
    pub body: &'a str,
    pub triangles: usize,
    pub bytes: usize,
}

fn accuracy(ui: &mut egui::Ui, form: &mut StlExportForm, any: bool, lang: Language) {
    ui.horizontal_wrapped(|ui| {
        for (label, mm) in [
            (ui_tr!(lang, "Draft"), 0.1),
            (ui_tr!(lang, "Normal"), 0.01),
            (ui_tr!(lang, "Fine"), 0.002),
        ] {
            let linear = ferritecad_types::display_value(mm, form.length_unit).to_string();
            let angular = ferritecad_types::display_value(0.5, form.angle_unit).to_string();
            let active = form.linear_mm == linear && form.angular_rad == angular;
            if ui.selectable_label(active, label).clicked() {
                form.linear_mm = linear;
                form.angular_rad = angular;
                form.count.clear();
                form.error = None;
            }
        }
    });
    if any {
        ui.small(if form.count.is_empty() {
            ui_tr!(lang, "Counting triangles…")
        } else {
            &form.count
        });
    }
    egui::CollapsingHeader::new(ui_tr!(lang, "Custom accuracy"))
        .id_salt("Custom accuracy")
        .show(ui, |ui| {
            for (label, value, unit) in [
                (
                    ui_tr!(lang, "Linear deflection"),
                    &mut form.linear_mm,
                    form.length_unit,
                ),
                (
                    ui_tr!(lang, "Angular deflection"),
                    &mut form.angular_rad,
                    form.angle_unit,
                ),
            ] {
                ui.label(format!("{label} ({unit})"));
                if ui
                    .add(crate::number(
                        egui::TextEdit::singleline(value).desired_width(120.),
                    ))
                    .changed()
                {
                    form.count.clear();
                    form.error = None;
                }
            }
        });
    if form.three_mf {
        ui.checkbox(&mut form.open_in_slicer, ui_tr!(lang, "Open in slicer"))
            .on_hover_text(ui_tr!(
                lang,
                "Open the saved file with the system's default 3MF application."
            ));
    }
}
