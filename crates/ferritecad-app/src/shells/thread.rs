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
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let old = (self.choice, self.full);
        if let Some(key) = self.selected {
            if let Some(c) = self.cylinders.get(&key) {
                let kind = if c.internal {
                    tr!(lang, "Hole")
                } else {
                    tr!(lang, "Shaft")
                };
                let d = crate::quantity::shown(c.diameter, self.unit);
                let l = crate::quantity::shown(c.length, self.unit);
                let u = self.unit;
                ui.label(match lang {
                    ferritecad_ui::Language::English => format!("{kind} · Ø{d} {u} · {l} {u} long"),
                    ferritecad_ui::Language::Russian => {
                        format!("{kind} · Ø{d} {u} · длина {l} {u}")
                    }
                });
            } else {
                ui.label(tr!(
                    lang,
                    "Pick a full cylindrical wall with two circular rims."
                ));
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
                    .selected_text(format!("× {} {}", s.pitch, Unit::Millimeter))
                    .show_ui(ui, |ui| {
                        for &(p, _) in row.taps {
                            ui.selectable_value(
                                &mut s.pitch,
                                p,
                                format!("× {p} {}", Unit::Millimeter),
                            );
                        }
                    });
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut s.cosmetic, false, tr!(lang, "Modeled"));
            ui.radio_value(&mut s.cosmetic, true, tr!(lang, "Designation only"));
        });
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut self.full, true, tr!(lang, "Full face"));
            ui.radio_value(&mut self.full, false, tr!(lang, "Length"));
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
            dimension(ui, tr!(lang, "Length"), &mut self.length);
        }
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut s.left_handed, tr!(lang, "Left-handed"));
            ui.checkbox(&mut s.reversed, tr!(lang, "Other end"));
        });
        if !s.cosmetic {
            ui.checkbox(&mut s.chamfer, tr!(lang, "Entry chamfer"));
            dimension(ui, tr!(lang, "Gap per side"), &mut self.gap);
        }
        changed || old != (self.choice, self.full)
    }
}
