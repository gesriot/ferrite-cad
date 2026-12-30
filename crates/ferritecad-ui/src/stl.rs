// SPDX-License-Identifier: MIT
//! Choosing durable bodies and tessellation settings. No document or kernel.

use ferritecad_types::ObjectId;

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum StlChoice {
    #[default]
    Waiting,
    Begin,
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
    let mut choice = StlChoice::Waiting;
    ui.group(|ui| {
        ui.strong("Export STL");
        ui.label("Choose bodies");
        form.hovered = None;
        egui::ScrollArea::vertical()
            .id_salt("stl bodies")
            .max_height(150.0)
            .show(ui, |ui| {
                for body in &form.bodies {
                    let mut checked = form.selected.contains(&body.id);
                    let response = ui.checkbox(&mut checked, &body.label);
                    if response.hovered() {
                        form.hovered = Some(body.id);
                    }
                    if response.changed() {
                        if checked {
                            form.selected.push(body.id);
                        } else {
                            form.selected.retain(|id| *id != body.id);
                        }
                        form.error = None;
                    }
                }
            });
        if form.selected.len() > 1 {
            ui.radio_value(&mut form.separate, true, "Separate files by body name");
            ui.radio_value(&mut form.separate, false, "One combined STL");
        }
        ui.small("Numbers only");
        egui::Grid::new("stl tessellation").show(ui, |ui| {
            ui.label(format!("Linear deflection ({})", form.length_unit));
            ui.add(egui::TextEdit::singleline(&mut form.linear_mm).desired_width(100.0));
            ui.end_row();
            ui.label(format!("Angular deflection ({})",form.angle_unit));
            ui.add(egui::TextEdit::singleline(&mut form.angular_rad).desired_width(100.0));
            ui.end_row();
        });
        ui.label(
            "Exports the current model's selected bodies, including hidden geometry and unsaved changes.",
        );
        if let Some(error) = &form.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    !form.selected.is_empty(),
                    egui::Button::new(if form.selected.len() > 1 && form.separate {
                        "Choose folder…"
                    } else {
                        "Save STL…"
                    }),
                )
                .clicked()
            {
                choice = StlChoice::Save;
            }
            if ui.button("Cancel STL").clicked() {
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
