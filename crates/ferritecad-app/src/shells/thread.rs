// SPDX-License-Identifier: MIT
use super::{PickedEntity, Source};
use ferritecad_document::{METRIC, MetricSize, ThreadSpec};
use ferritecad_kernel::ThreadCylinder;
use ferritecad_types::{ContentHash, Result, Unit};
use std::collections::BTreeMap;

#[derive(Debug)]
pub(super) struct Form {
    cylinders: BTreeMap<ContentHash, ThreadCylinder>,
    selected: Option<ContentHash>,
    saved: Option<ThreadSpec>,
    choice: ThreadSpec,
    length: String,
    full: bool,
    gap: String,
    unit: Unit,
}

impl Form {
    pub(super) fn new(source: &Source, saved: Option<ThreadSpec>) -> Box<Self> {
        let unit = source.sketch_units.length_unit();
        let choice = saved.unwrap_or(ThreadSpec {
            size: 5.,
            pitch: 0.8,
            length_mm: None,
            clearance_mm: 0.,
            cosmetic: false,
            chamfer: false,
            left_handed: false,
            reversed: false,
        });
        Box::new(Self {
            cylinders: source.cylinders.clone(),
            selected: None,
            saved,
            choice,
            length: crate::quantity::shown(choice.length_mm.unwrap_or(10.), unit),
            full: choice.length_mm.is_none(),
            gap: crate::quantity::shown(choice.clearance_mm, unit),
            unit,
        })
    }

    pub(super) fn select(&mut self, faces: &[PickedEntity]) {
        let [face] = faces else {
            self.selected = None;
            return;
        };
        let key = face.reference.meaning.digest;
        if self.selected == Some(key) {
            return;
        }
        let initial = self.selected.is_none() && self.saved.is_some();
        self.selected = Some(key);
        if initial {
            return;
        }
        let Some(wall) = self.cylinders.get(&key) else {
            return;
        };
        self.length = crate::quantity::shown(wall.length, self.unit);
        // Prefer an exact coarse pilot over a coincident fine pilot.
        let mut best = (f64::INFINITY, usize::MAX);
        for size in METRIC {
            for (index, &(pitch, drill)) in size.taps.iter().enumerate() {
                let distance = if wall.internal {
                    let basic = size.size - pitch * 5. * 3_f64.sqrt() / 8.;
                    (wall.diameter - drill)
                        .abs()
                        .min((wall.diameter - basic).abs())
                } else {
                    (wall.diameter - size.size).abs()
                };
                if (distance, index) < best {
                    best = (distance, index);
                    self.choice.size = size.size;
                    self.choice.pitch = pitch;
                }
            }
        }
    }

    pub(super) fn spec(&self) -> Result<ThreadSpec> {
        let mut s = self.choice;
        s.length_mm = if self.full {
            None
        } else {
            Some(crate::quantity::number(&self.length, self.unit)?)
        };
        s.clearance_mm = crate::quantity::number(&self.gap, self.unit)?;
        Ok(s)
    }
    pub(super) fn unchanged(&self) -> bool {
        self.spec().is_ok_and(|s| Some(s) == self.saved)
    }

    pub(super) fn draw(&mut self, ui: &mut egui::Ui) -> bool {
        let old = (self.choice, self.full);
        if let Some(key) = self.selected {
            if let Some(c) = self.cylinders.get(&key) {
                ui.label(format!(
                    "{} · Ø{} {} · {} {} long",
                    if c.internal { "Hole" } else { "Shaft" },
                    crate::quantity::shown(c.diameter, self.unit),
                    self.unit,
                    crate::quantity::shown(c.length, self.unit),
                    self.unit
                ));
            } else {
                ui.label("Pick a full cylindrical wall with two circular rims.");
            }
        }
        let s = &mut self.choice;
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("thread size")
                .width(66.)
                .selected_text(format!("M{}", s.size))
                .show_ui(ui, |ui| {
                    for row in METRIC {
                        if ui
                            .selectable_value(&mut s.size, row.size, format!("M{}", row.size))
                            .changed()
                        {
                            s.pitch = row.taps[0].0;
                        }
                    }
                });
            if let Ok(row) = MetricSize::get(s.size) {
                egui::ComboBox::from_id_salt("thread pitch")
                    .width(100.)
                    .selected_text(format!("× {} mm", s.pitch))
                    .show_ui(ui, |ui| {
                        for &(p, _) in row.taps {
                            ui.selectable_value(&mut s.pitch, p, format!("× {p} mm"));
                        }
                    });
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut s.cosmetic, false, "Modeled");
            ui.radio_value(&mut s.cosmetic, true, "Designation only");
        });
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut self.full, true, "Full face");
            ui.radio_value(&mut self.full, false, "Length");
        });
        let mut changed = false;
        let mut dimension = |ui: &mut egui::Ui, label: &str, value: &mut String| {
            ui.horizontal(|ui| {
                ui.label(format!("{label} ({})", self.unit));
                changed |= ui
                    .add(ferritecad_ui::number(
                        egui::TextEdit::singleline(value).desired_width(68.),
                    ))
                    .changed();
            });
        };
        if !self.full {
            dimension(ui, "Length", &mut self.length);
        }
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut s.left_handed, "Left-handed");
            ui.checkbox(&mut s.reversed, "Other end");
        });
        if !s.cosmetic {
            ui.checkbox(&mut s.chamfer, "Entry chamfer");
            dimension(ui, "Gap per side", &mut self.gap);
        }
        changed || old != (self.choice, self.full)
    }
}
