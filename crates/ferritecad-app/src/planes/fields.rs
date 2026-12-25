// SPDX-License-Identifier: MIT
use super::*;
use Kind::{Edge, Face, Vertex};
use Method::*;

impl Method {
    pub(super) fn fields(self) -> &'static [(&'static str, Kind)] {
        match self {
            Angle => &[("Base", Face), ("Axis", Edge)],
            Points => &[("Origin", Vertex), ("X point", Vertex), ("Y side", Vertex)],
            Midplane => &[("First", Face), ("Second", Face)],
            Normal => &[("Curve", Edge)],
            Offset => &[("Base", Face)],
        }
    }

    pub(super) fn hint(self) -> &'static str {
        match self {
            Angle => "Pick a plane or planar face, then a straight edge or line in it.",
            Points => "Pick three vertices or sketch points in order.",
            Midplane => "Pick two planes or planar faces.",
            Normal => "Pick an open curve or edge and choose its end.",
            Offset => "Pick a plane or planar face. Positive follows its normal.",
        }
    }
}

impl Form {
    pub(super) fn restore(&mut self, plane: &Plane) -> bool {
        self.method = match plane {
            Plane::Angle { base, line, angle } => {
                self.inputs = [Some(*base), Some(*line), None];
                self.number = self.text(angle, Angle);
                Angle
            }
            Plane::Points { points } => {
                self.inputs = points.map(Some);
                Points
            }
            Plane::Midplane { first, second } => {
                self.inputs = [Some(*first), Some(*second), None];
                Midplane
            }
            Plane::Normal { curve, end } => {
                self.inputs[0] = Some(*curve);
                self.end = *end;
                Normal
            }
            Plane::Offset { from, distance_mm } => {
                self.inputs[0] = Some(Ref::Plane { object: *from });
                self.number = self.text(distance_mm, Offset);
                Offset
            }
            Plane::Face {
                result,
                face,
                offset_mm,
            } => {
                self.inputs[0] = Some(Ref::Model {
                    result: *result,
                    entity: *face,
                });
                self.number = self.text(offset_mm, Offset);
                Offset
            }
            Plane::Fixed { .. } => return false,
        };
        true
    }

    pub(super) fn label(&self, r: Ref) -> String {
        match r {
            Ref::Plane { object } => self.names.get(object).into(),
            Ref::Model { entity, .. } => format!(
                "{} · {} {:.6}",
                self.names.get(entity.meaning.producer),
                entity.meaning.kind.as_str(),
                entity.meaning.digest.to_string()
            ),
            Ref::Curve { sketch, curve } => format!(
                "{} · {}",
                self.names.get(sketch),
                self.sketches
                    .get(&sketch)
                    .map_or("missing curve", |s| s.curve(curve))
            ),
            Ref::Point { sketch, point } => format!(
                "{} · {}",
                self.names.get(sketch),
                self.sketches
                    .get(&sketch)
                    .map_or_else(|| "missing point".into(), |s| s.point(point))
            ),
        }
    }

    fn text(&self, expr: &Expression, method: Method) -> String {
        if expr.numeric_form_refusal().is_some() {
            return expr.source.clone();
        }
        if method == Angle {
            ferritecad_types::display_degrees(expr.value()).to_string()
        } else {
            (expr.value() / self.units.length_unit().per_base_unit()).to_string()
        }
    }

    fn value(&self) -> Result<Expression> {
        let text = self.number.trim();
        let saved = match (&self.saved, self.method) {
            (Some(Plane::Angle { angle, .. }), Angle) => Some(angle),
            (Some(Plane::Face { offset_mm, .. }), Offset) => Some(offset_mm),
            (Some(Plane::Offset { distance_mm, .. }), Offset) => Some(distance_mm),
            _ => None,
        };
        if let Some(expr) = saved
            && text == self.text(expr, self.method)
        {
            return Ok(expr.clone());
        }
        if self.method == Offset {
            return Expression::constant(
                crate::sketch::number(text)? * self.units.length_unit().per_base_unit(),
            );
        }
        let expr = if let Some((name, _, value)) = self
            .parameters
            .iter()
            .find(|(name, dim, _)| *dim == Dimension::Angle && name == text)
        {
            Expression::new(name, *value)?
        } else {
            let (number, unit) = text
                .strip_suffix("rad")
                .map_or((text, Unit::Degree), |v| (v.trim(), Unit::Radian));
            let value = number.parse::<f64>().map_err(|_| {
                CadError::input("Enter degrees, radians with rad, or an angle parameter.")
            })?;
            Expression::constant(value * unit.per_base_unit())?
        };
        if expr.value().abs() > std::f64::consts::PI {
            return Err(CadError::input("Use an angle from −180° to 180°."));
        }
        Ok(expr)
    }

    pub(super) fn complete(&self) -> bool {
        self.inputs[..self.method.fields().len()]
            .iter()
            .all(Option::is_some)
    }

    pub(super) fn definition(&self) -> Result<Plane> {
        let input = |i: usize| self.inputs[i].ok_or_else(|| CadError::input(self.method.hint()));
        Ok(match self.method {
            Angle => Plane::Angle {
                base: input(0)?,
                line: input(1)?,
                angle: self.value()?,
            },
            Points => Plane::Points {
                points: Box::new([input(0)?, input(1)?, input(2)?]),
            },
            Midplane => Plane::Midplane {
                first: input(0)?,
                second: input(1)?,
            },
            Normal => Plane::Normal {
                curve: input(0)?,
                end: self.end,
            },
            Offset => match input(0)? {
                Ref::Plane { object } => Plane::Offset {
                    from: object,
                    distance_mm: self.value()?,
                },
                Ref::Model { result, entity } => Plane::Face {
                    result,
                    face: entity,
                    offset_mm: self.value()?,
                },
                _ => return Err(CadError::input(Offset.hint())),
            },
        })
    }

    pub(super) fn fields(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            for (kind, label) in [
                (Angle, "Angle"),
                (Points, "Three points"),
                (Midplane, "Midplane"),
                (Normal, "Normal"),
                (Offset, "Offset"),
            ] {
                if ui.selectable_value(&mut self.method, kind, label).changed() {
                    self.inputs = [None; 3];
                    self.active = 0;
                    self.problem = None;
                    self.number = if kind == Angle { "30" } else { "0" }.into();
                }
            }
        });
        ui.label(self.method.hint());
        for (index, &(field, _)) in self.method.fields().iter().enumerate() {
            ui.horizontal(|ui| {
                if ui
                    .selectable_value(&mut self.active, index, field)
                    .clicked()
                {
                    self.problem = None;
                }
                if let Some(input) = self.inputs[index] {
                    if ui.small_button("Clear").clicked() {
                        self.active = index;
                        self.inputs[index] = None;
                        self.problem = None;
                    }
                    ui.label(self.label(input));
                } else {
                    ui.weak("Pick…");
                }
            });
        }
        match self.method {
            Normal => {
                ui.horizontal(|ui| {
                    ui.radio_value(&mut self.end, DatumEnd::Start, "Start");
                    ui.radio_value(&mut self.end, DatumEnd::End, "End");
                });
            }
            Angle | Offset => {
                ui.horizontal(|ui| {
                    ui.label(if self.method == Angle {
                        "Angle (°)".into()
                    } else {
                        format!("Offset ({})", self.units.length_unit().symbol())
                    });
                    if ui.text_edit_singleline(&mut self.number).changed() {
                        self.problem = None;
                    }
                });
                if self.method == Angle {
                    let value = self
                        .value()
                        .map(|e| self.units.angle(e.value()))
                        .unwrap_or_default();
                    ui.small(format!("Degrees, rad or parameter   {value}"));
                }
            }
            _ => {}
        }
    }
}
