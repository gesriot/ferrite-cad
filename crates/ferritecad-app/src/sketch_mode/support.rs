// SPDX-License-Identifier: MIT
//! Preview a signed offset and emit only the missing datum definitions at Finish.
use super::{Draft, Editor, Plane, Source};
use ferritecad_document::{DatumPlane, EditChange, EntityReference, Expression, ObjectPayload};
use ferritecad_kernel::SketchPlane;
use ferritecad_types::ObjectId;
use std::{collections::BTreeSet, path::Path};

#[derive(Debug, Clone)]
pub(super) struct Offset {
    pub(super) text: String,
    id: ObjectId,
    name: String,
    stored: Vec<(ObjectId, DatumPlane)>,
}

impl Default for Offset {
    fn default() -> Self {
        Self {
            text: "0".into(),
            id: ObjectId::new(),
            name: String::new(),
            stored: Vec::new(),
        }
    }
}

impl Editor {
    /// Only an accepted Finish can have published this draft's fresh identity.
    /// Leave the existing selection alone on refusal, cancellation or a tab switch.
    pub(crate) fn select_created(&self, source: &Source, nav: &mut ferritecad_ui::ModelNavigation) {
        if let Some(d) = &self.draft
            && d.original.is_none()
            && source.built_sketches.len() > 1
            && let Some(row) = source.model_tree.rows.iter().find(|r| r.id.0 == d.sketch)
        {
            crate::commands::select_row(source, nav, row.id);
            nav.picture = false;
        }
    }

    pub(crate) fn begin_face(
        &mut self,
        path: &Path,
        source: &Source,
        result: ObjectId,
        face: EntityReference,
        frame: SketchPlane,
    ) -> bool {
        self.begin_face_in(
            path,
            source,
            result,
            face,
            frame,
            ferritecad_ui::Language::English,
        )
    }

    pub(crate) fn begin_face_in(
        &mut self,
        path: &Path,
        source: &Source,
        result: ObjectId,
        face: EntityReference,
        frame: SketchPlane,
        lang: ferritecad_ui::Language,
    ) -> bool {
        if !self.begin_new_in(path, source, None, lang) {
            return false;
        }
        let d = self.draft.as_mut().expect("opened a new sketch");
        d.plane = d.planes.len();
        d.initial_plane = d.plane;
        d.planes.push(Plane {
            id: ObjectId::new(),
            name: crate::language::tr!(lang, "Selected face").into(),
            frame: Some(frame),
            addition: Some(DatumPlane::Face {
                result,
                face,
                offset_mm: Expression::constant(0.).expect("zero is finite"),
            }),
        });
        true
    }
}

impl Draft {
    #[cfg(test)]
    pub(super) fn offset_name(&self) -> &str {
        &self.offset.name
    }

    pub(super) fn prepare_offsets_in(&mut self, source: &Source, lang: ferritecad_ui::Language) {
        self.offset.name = crate::object_names::next_in(&source.objects, "Plane", lang);
        let built: BTreeSet<_> = source.datum_planes.iter().map(|(id, _)| *id).collect();
        for object in &source.objects {
            if let ObjectPayload::DatumPlane(
                plane @ (DatumPlane::Face { .. } | DatumPlane::Offset { .. }),
            ) = &object.payload
                && built.contains(&object.id)
            {
                self.offset.stored.push((object.id, plane.clone()));
            }
        }
    }

    pub(super) fn distance(&self) -> Result<f64, String> {
        self.inputs
            .value(&self.offset.text, self.units.length_unit(), None)
            .map(|e| e.value())
            .map_err(|e| e.to_string())
    }

    pub(super) fn frame(&self) -> Option<SketchPlane> {
        let plane = &self.planes[self.plane];
        let frame = plane.frame?;
        let mm = self.distance().ok()?;
        if mm == 0. && !matches!(plane.addition, Some(DatumPlane::Face { .. })) {
            Some(frame)
        } else {
            frame.offset_by(mm).ok()
        }
    }

    pub(super) fn choose_plane(&mut self, ui: &mut egui::Ui, look: &mut bool) {
        ui.horizontal_wrapped(|ui| {
            ui.label("Plane");
            egui::ComboBox::from_id_salt("sketch plane")
                .width(92.)
                .truncate()
                .selected_text(&self.planes[self.plane].name)
                .show_ui(ui, |ui| {
                    for (i, plane) in self.planes.iter().enumerate() {
                        if ui
                            .selectable_value(&mut self.plane, i, &plane.name)
                            .changed()
                        {
                            *look = true;
                        }
                    }
                });
            // Keep the label with the 55-point input when a narrow panel
            // has room for only the plane selector on this row.
            if ui.available_size_before_wrap().x < 140. {
                ui.end_row();
            }
            ui.label(format!("Offset ({})", self.units.length_unit()));
            ui.add(ferritecad_ui::number(
                egui::TextEdit::singleline(&mut self.offset.text).desired_width(55.),
            ));
        });
        if let Err(reason) = self.distance() {
            ui.label(reason);
        }
    }

    pub(super) fn add_plane(&self, changes: &mut Vec<EditChange>) -> Result<ObjectId, String> {
        let base = &self.planes[self.plane];
        let value = self
            .inputs
            .value(&self.offset.text, self.units.length_unit(), None)
            .map_err(|e| e.to_string())?;
        let mm = value.value();
        let numeric = value.numeric_form_refusal().is_none();
        let derived = if let Some(DatumPlane::Face { result, face, .. }) = &base.addition {
            DatumPlane::Face {
                result: *result,
                face: *face,
                offset_mm: value,
            }
        } else {
            if let Some(plane) = &base.addition {
                changes.push(EditChange::AddDatumPlane {
                    object: base.id,
                    name: Some(base.name.clone()),
                    plane: plane.clone(),
                });
            }
            if numeric && mm == 0. {
                return Ok(base.id);
            }
            DatumPlane::Offset {
                from: base.id,
                distance_mm: value,
            }
        };
        // A plane driven by a formula can move away from the typed number.
        let typed = |saved: &Expression| {
            numeric && saved.numeric_form_refusal().is_none() && saved.value() == mm
        };
        // The use UUID belongs to a reference, not to the face it denotes.
        for (id, existing) in &self.offset.stored {
            let same = match (&derived, existing) {
                (
                    DatumPlane::Face { result, face, .. },
                    DatumPlane::Face {
                        result: saved,
                        face: other,
                        offset_mm,
                    },
                ) => result == saved && face.meaning == other.meaning && typed(offset_mm),
                (
                    DatumPlane::Offset { from, .. },
                    DatumPlane::Offset {
                        from: saved,
                        distance_mm,
                    },
                ) => from == saved && typed(distance_mm),
                _ => false,
            };
            if same {
                return Ok(*id);
            }
        }
        changes.push(EditChange::AddDatumPlane {
            object: self.offset.id,
            name: Some(self.offset.name.clone()),
            plane: derived,
        });
        Ok(self.offset.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_offset_reuses_only_a_plane_with_a_numeric_offset() {
        let mut d = Draft::new("Sketch".into(), super::super::draft::planes(&[], &[]), None);
        d.planes[0].addition = None;
        d.offset.text = "10".into();
        let saved = ObjectId::new();
        for (source, reused) in [("10", true), ("gap", false)] {
            let plane = DatumPlane::Offset {
                from: d.planes[0].id,
                distance_mm: Expression::new(source, 10.).expect("offset"),
            };
            d.offset.stored = vec![(saved, plane)];
            let mut changes = Vec::new();
            let id = d.add_plane(&mut changes).expect("plane");
            assert_eq!(
                (id == saved, changes.is_empty()),
                (reused, reused),
                "{source}"
            );
        }
    }
}
