// SPDX-License-Identifier: MIT
use super::*;
use fitting::{Point, dot, shift};

use crate::feature_field::Field;
use ferritecad_document::{Material, SnapDimensions, SnapStyle};

#[derive(Debug, Clone, Copy)]
pub(crate) struct Row {
    pub start: Point,
    pub along: Point,
    pub up: Point,
    pub count: usize,
    pub pitch: f64,
}

#[derive(Debug)]
pub(super) struct Form {
    pub selection: lip::Selection,
    catch: ObjectId,
    plane: Option<fitting::Plane>,
    problem: Option<ferritecad_ui::Text>,
    fitted: bool,
    wall_hit: Option<(EntityReference, Option<edge_selection::Ray>)>,
    slide: String,
    span: Option<[f64; 2]>,
    material: Option<Material>,
    style: SnapStyle,
    saved: SnapStyle,
    x: Field,
    y: Field,
    direction: Field,
    pub length: Field,
    thickness: Field,
    width: Field,
    reach: Field,
    entry: Field,
    release: Field,
    clearance: Field,
    count: Field,
    pitch: Field,
}

impl Form {
    pub fn new(source: &Source, body: ObjectId, edit: Option<(ObjectId, SnapStyle)>) -> Box<Self> {
        let inputs = source.inputs();
        let field = |slot, default| Field::new(&inputs, source, edit.map(|p| p.0), slot, default);
        let style = edit.map_or(SnapStyle::Window, |p| p.1);
        Box::new(Self {
            selection: lip::Selection::new(source),
            catch: ObjectId::new(),
            plane: None,
            problem: None,
            fitted: false,
            wall_hit: None,
            slide: String::new(),
            span: None,
            material: source.objects.iter().find_map(|o| match &o.payload {
                ObjectPayload::Body(b) if o.id == body => b.material.clone(),
                _ => None,
            }),
            style,
            saved: style,
            x: field(ExpressionSlot::SnapX, 0.0),
            y: field(ExpressionSlot::SnapY, 0.0),
            direction: field(ExpressionSlot::SnapDirection, 0.0),
            length: field(ExpressionSlot::SnapLength, 10.0),
            thickness: field(ExpressionSlot::SnapThickness, 1.5),
            width: field(ExpressionSlot::SnapWidth, 5.0),
            reach: field(ExpressionSlot::SnapReach, 1.0),
            entry: field(ExpressionSlot::SnapEntry, 30.0),
            release: field(ExpressionSlot::SnapRelease, 60.0),
            clearance: field(ExpressionSlot::SnapClearance, 0.2),
            count: field(ExpressionSlot::SnapCount, 1.0),
            pitch: field(ExpressionSlot::SnapPitch, 10.0),
        })
    }
    pub fn locate(
        &mut self,
        stock: &fitting::Stock,
        base: Option<fitting::Face>,
        picker: &edge_selection::Picker,
        adding: bool,
    ) {
        self.problem = None;
        self.plane = base.map(|f| f.plane);
        if !adding {
            self.sync_slide();
            return;
        }
        let Some(base) = base else {
            self.problem = Some(crate::language::text!(
                "Pick a flat mounting face for the hook."
            ));
            return;
        };
        let Some((_, pick)) = &self.selection.lid else {
            return;
        };
        let Some(&wall) = stock.faces.get(&pick.reference.meaning) else {
            self.problem = Some(crate::language::text!(
                "Pick a flat inside wall perpendicular to the mounting face."
            ));
            return;
        };
        let reference = pick.reference;
        let ray = match self.wall_hit {
            Some((saved, ray)) if saved == reference => ray,
            _ => picker.ray(reference),
        };
        self.wall_hit = Some((reference, ray));
        let seat = match stock.seat(base, wall, ray) {
            Ok(seat) => seat,
            Err(reason) => {
                self.problem = Some(reason);
                return;
            }
        };
        if !self.fitted {
            let scale = seat.scale;
            for (field, value) in [
                (
                    &mut self.length,
                    (seat.height * 0.55).clamp(10. * scale, 14. * scale),
                ),
                (&mut self.thickness, 1.5 * scale),
                (&mut self.width, 5. * scale),
                (&mut self.reach, scale),
                (&mut self.clearance, 0.2 * scale),
                (&mut self.pitch, 10. * scale),
            ] {
                field.text = crate::quantity::shown(value, field.unit);
            }
            self.fitted = true;
        }
        self.direction.text = crate::quantity::shown(seat.angle, self.direction.unit);
        self.span = Some(seat.span);
        self.move_to(seat.base, seat.point, seat.row, dot(seat.point, seat.row));
        self.sync_slide();
    }

    fn move_to(&mut self, plane: fitting::Plane, point: Point, along: Point, mut position: f64) {
        if let Some([a, b]) = self.span
            && let Ok(d) = self.dimensions()
        {
            let margin = d.width.value() / 2. + d.clearance.value() + 1e-4;
            let end = b - margin - (d.count.value() - 1.) * d.pitch.value();
            if a + margin <= end {
                position = position.clamp(a + margin, end);
            }
        }
        let p = shift(point, along, position - dot(point, along));
        self.x.text = crate::quantity::shown(dot(p, plane.x), self.x.unit);
        self.y.text = crate::quantity::shown(dot(p, plane.y), self.y.unit);
    }

    pub fn row(&self) -> Option<Row> {
        if self.problem.is_some() || (!self.fitted && self.x.saved.is_none()) {
            return None;
        }
        let b = self.plane?;
        let start = b.at(
            self.x.expression().ok()?.value(),
            self.y.expression().ok()?.value(),
        );
        let (s, c) = self.direction.expression().ok()?.value().sin_cos();
        let along = std::array::from_fn(|i| b.y[i] * c - b.x[i] * s);
        let count = self.count.expression().ok()?.value();
        if count.fract() != 0. || !(1.0..=1000.).contains(&count) {
            return None;
        }
        Some(Row {
            start,
            along,
            up: b.normal,
            count: count as usize,
            pitch: self.pitch.expression().ok()?.value(),
        })
    }

    fn sync_slide(&mut self) {
        if let Some(r) = self.row() {
            self.slide = crate::quantity::shown(dot(r.start, r.along), self.x.unit);
        }
    }

    pub fn handle<'a>(
        &'a mut self,
        slot: usize,
        refusal: &'a mut Option<String>,
    ) -> Option<crate::size_handles::Field<'a>> {
        use crate::size_handles::{Anchor, Field};
        let anchor = Anchor::Snap(slot);
        match slot {
            0 => Some(Field::length(
                crate::language::text!("Length"),
                &mut self.length,
                anchor,
                refusal,
            )),
            1 if [&self.x, &self.y].iter().all(|f| {
                f.expression()
                    .is_ok_and(|e| e.numeric_form_refusal().is_none())
            }) =>
            {
                Some(Field {
                    label: crate::language::text!("Slide"),
                    anchor,
                    text: &mut self.slide,
                    unit: self.x.unit,
                    saved: None,
                    refusal: Some(refusal),
                })
            }
            2 if self.row()?.count > 1 => Some(Field::length(
                crate::language::text!("Pitch"),
                &mut self.pitch,
                anchor,
                refusal,
            )),
            _ => None,
        }
    }

    fn dimensions(&self) -> Result<SnapDimensions> {
        let dimensions = SnapDimensions {
            x: self.x.expression()?,
            y: self.y.expression()?,
            direction: self.direction.expression()?,
            length: self.length.expression()?,
            thickness: self.thickness.expression()?,
            width: self.width.expression()?,
            reach: self.reach.expression()?,
            entry: self.entry.expression()?,
            release: self.release.expression()?,
            clearance: self.clearance.expression()?,
            count: self.count.expression()?,
            pitch: self.pitch.expression()?,
        };
        dimensions.validate()?;
        Ok(dimensions)
    }

    pub fn pair(
        &self,
        base: &EdgeTarget,
        id: ObjectId,
        faces: Vec<EntityReference>,
        lang: ferritecad_ui::Language,
    ) -> Result<Vec<EditChange>> {
        use crate::language::{phrases::object_prefix, tr};
        if let Some(message) = self.problem {
            return Err(CadError::input(message.get(lang)));
        }
        let (wall, pick) = self.selection.lid.as_ref().ok_or_else(|| {
            CadError::input(tr!(lang, "Choose a wall for the catch on another body."))
        })?;
        if !self.fitted {
            return Err(CadError::input(tr!(
                lang,
                "Wait for both faces to load, then pick the wall again."
            )));
        }
        let mut changes = base.addition_for(
            id,
            FeatureAddition::Hook {
                faces,
                style: self.style,
                dimensions: Box::new(self.dimensions()?),
            },
            object_prefix(lang, "Hook"),
        )?;
        changes.extend(wall.addition_for(
            self.catch,
            FeatureAddition::Catch {
                faces: vec![pick.reference],
                hook: id,
            },
            object_prefix(lang, "Catch"),
        )?);
        Ok(changes)
    }
    fn fields(&self) -> [&Field; 12] {
        [
            &self.x,
            &self.y,
            &self.direction,
            &self.length,
            &self.thickness,
            &self.width,
            &self.reach,
            &self.entry,
            &self.release,
            &self.clearance,
            &self.count,
            &self.pitch,
        ]
    }
    pub fn edit(&self, id: ObjectId, changes: &mut Vec<EditChange>) -> Result<()> {
        self.dimensions()?;
        if self.saved != self.style {
            changes.push(EditChange::SetSnapStyle {
                object: id,
                style: self.style,
            });
        }
        for field in self.fields() {
            if let Some(old) = &field.saved {
                let value = field.expression()?;
                if &value != old {
                    changes.push(crate::quantity::change(id, field.slot, old, value));
                }
            }
        }
        Ok(())
    }
    pub fn unchanged(&self) -> bool {
        self.saved == self.style
            && self.fields().iter().all(|f| {
                f.saved
                    .as_ref()
                    .is_some_and(|e| f.expression().is_ok_and(|v| &v == e))
            })
    }
    pub fn draw(&mut self, ui: &mut egui::Ui) -> bool {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let previous = self.style;
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.style, SnapStyle::Window, tr!(lang, "Window"));
            ui.radio_value(&mut self.style, SnapStyle::Ledge, tr!(lang, "Ledge"));
        });
        let mut changed = previous != self.style;
        if let Some(r) = self.row()
            && let Some(b) = self.plane
        {
            if self.fitted {
                ui.small(tr!(
                    lang,
                    "Click the wall again or drag Slide to move the hook."
                ));
            }
            if let Ok(position) = crate::quantity::number(&self.slide, self.x.unit)
                && (position - dot(r.start, r.along)).abs() > 1e-9
            {
                self.move_to(b, r.start, r.along, position);
                self.sync_slide();
                changed = true;
            }
        }
        let manual = ui
            .collapsing(tr!(lang, "Position"), |ui| {
                self.x.draw(ui, "X")
                    | self.y.draw(ui, "Y")
                    | self.direction.draw(ui, tr!(lang, "Direction"))
            })
            .body_returned
            .unwrap_or(false);
        if manual {
            self.span = None;
            self.sync_slide();
        }
        changed |= manual
            | self.length.draw(ui, tr!(lang, "Length"))
            | self.thickness.draw(ui, tr!(lang, "Thickness"))
            | self.width.draw(ui, tr!(lang, "Width"))
            | self.reach.draw(ui, tr!(lang, "Reach"))
            | self.entry.draw(ui, tr!(lang, "Entry"))
            | self.release.draw(ui, tr!(lang, "Release"))
            | self.clearance.draw(ui, tr!(lang, "Clearance"))
            | ui.horizontal(|ui| {
                ui.label(tr!(lang, "Count"));
                ui.add(ferritecad_ui::number(
                    egui::TextEdit::singleline(&mut self.count.text).desired_width(82.),
                ))
                .changed()
            })
            .inner;
        if self.count.expression().is_ok_and(|n| n.value() > 1.) {
            changed |= self.pitch.draw(ui, tr!(lang, "Pitch"));
        }
        if let Ok(d) = self.dimensions() {
            ui.label(crate::language::phrases::snap_strain_note(
                lang,
                &d,
                self.material.as_ref(),
            ));
        }
        changed
    }
}
