// SPDX-License-Identifier: MIT
//! Only the explicit sequence determines the order of the sections.
use super::{Editor, Kind, ObjectId, ObjectPayload, Source};

#[derive(Debug)]
pub(super) struct Profile {
    id: ObjectId,
    label: String,
    available: bool,
}

pub(super) fn choices(source: &Source, kind: Kind) -> Vec<Profile> {
    if kind != Kind::Loft {
        return Vec::new();
    }
    source
        .objects
        .iter()
        .filter(|o| matches!(o.payload, ObjectPayload::Sketch(_)))
        .map(|o| Profile {
            id: o.id,
            label: source.object_name(o.id).to_owned(),
            available: source.built_sketches.contains(&o.id) && super::available(source, o).is_ok(),
        })
        .collect()
}

impl Editor {
    pub(crate) fn add_section(&mut self, id: ObjectId) {
        if let Some(form) = &mut self.form
            && form.profiles.iter().any(|p| p.id == id && p.available)
            && !form.draft.sections.contains(&id)
        {
            form.draft.sections.push(id);
        }
    }
}

pub(super) fn draw(
    ui: &mut egui::Ui,
    sections: &mut Vec<ObjectId>,
    ruled: &mut bool,
    profiles: &[Profile],
) {
    ui.label("Sections in order");
    egui::ScrollArea::vertical()
        .id_salt("sections")
        .max_height(148.)
        .show(ui, |ui| {
            let mut swap = None;
            let mut remove = None;
            for (i, id) in sections.iter().enumerate() {
                let p = profiles.iter().find(|p| p.id == *id);
                let name = p.map_or("Missing sketch", |p| &p.label);
                ui.horizontal(|ui| {
                    if ui.add_enabled(i > 0, egui::Button::new("Up")).clicked() {
                        swap = Some((i, i - 1));
                    }
                    if ui
                        .add_enabled(i + 1 < sections.len(), egui::Button::new("Down"))
                        .clicked()
                    {
                        swap = Some((i, i + 1));
                    }
                    if ui.button("Remove").clicked() {
                        remove = Some(i);
                    }
                    let response = crate::references::row(ui, &format!("{}. {name}", i + 1), false);
                    crate::references::drawing(ui, *id, &response);
                });
            }
            if let Some((a, b)) = swap {
                sections.swap(a, b);
            }
            if let Some(i) = remove {
                sections.remove(i);
            }
        });
    egui::ComboBox::from_id_salt("append section")
        .selected_text("Add section…")
        .show_ui(ui, |ui| {
            let mut offered = false;
            for p in profiles.iter().filter(|p| p.available) {
                if !sections.contains(&p.id) {
                    offered = true;
                    let response = ui.selectable_label(false, &p.label);
                    crate::references::drawing(ui, p.id, &response);
                    if response.clicked() {
                        sections.push(p.id);
                    }
                }
            }
            if !offered {
                ui.label("No other profiles available.");
            }
        });
    if sections.len() < 2 {
        ui.label("Choose at least two sketches.");
    }
    ui.checkbox(ruled, "Ruled")
        .on_hover_text("Connect each consecutive pair with straight spans.");
}
