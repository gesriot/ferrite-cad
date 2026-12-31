// SPDX-License-Identifier: MIT
use super::*;
use Kind::{Edge, Face, Vertex};
use Method::*;

impl Method {
    pub(super) fn fields(self) -> &'static [(&'static str, Kind)] {
        match self {
            AxisPoints => &[("First", Vertex), ("Second", Vertex)],
            AxisPlanes => &[("First", Face), ("Second", Face)],
            Cylinder => &[("Cylinder", Face)],
            ThroughNormal => &[("Point", Vertex), ("Plane", Face)],
            Coordinates => &[],
            VertexPoint => &[("Vertex", Vertex)],
            Center => &[("Circle", Edge)],
            Intersection => &[("Axis", Edge), ("Plane", Face)],
            Tangent => &[("Surface", Face), ("Base", Face)],
            Angle => &[("Base", Face), ("Line", Edge)],
            Points => &[("Origin", Vertex), ("X point", Vertex), ("Y side", Vertex)],
            Midplane => &[("First", Face), ("Second", Face)],
            Normal => &[("Curve", Edge)],
            Offset => &[("Base", Face)],
        }
    }

    pub(super) fn hint(self) -> &'static str {
        match self {
            AxisPoints => "Pick two distinct points or vertices.",
            AxisPlanes => "Pick two intersecting planes or flat faces.",
            Cylinder => "Pick a cylindrical face.",
            ThroughNormal => "Pick a point and a planar face or plane.",
            Coordinates => "Enter coordinates in document units.",
            VertexPoint => "Pick a vertex or sketch point.",
            Center => "Pick a circular edge or sketch circle.",
            Intersection => "Pick an axis or line and a plane.",
            Tangent => {
                "Pick a cylinder or cone, then a plane or planar face. Zero follows the base normal."
            }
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
            Plane::Tangent {
                surface,
                base,
                angle,
            } => {
                self.inputs = [Some(*surface), Some(*base), None];
                self.number = self.text(angle, Angle);
                Tangent
            }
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
        reference_label(&self.names, &self.sketches, r)
    }

    fn text(&self, expr: &Expression, method: Method) -> String {
        crate::quantity::text(
            expr,
            if method == Angle {
                self.values.angle()
            } else {
                self.values.length()
            },
        )
    }
    fn value(&self) -> Result<Expression> {
        let text = self.number.trim();
        let saved = match (&self.saved, self.method) {
            (Some(Plane::Tangent { angle, .. }), Tangent) => Some(angle),
            (Some(Plane::Angle { angle, .. }), Angle) => Some(angle),
            (Some(Plane::Face { offset_mm, .. }), Offset) => Some(offset_mm),
            (Some(Plane::Offset { distance_mm, .. }), Offset) => Some(distance_mm),
            _ => None,
        };
        let unit = if matches!(self.method, Angle | Tangent) {
            self.values.angle()
        } else {
            self.values.length()
        };
        let expr = self.values.value(text, unit, saved)?;
        if matches!(self.method, Angle | Tangent) && expr.value().abs() > std::f64::consts::PI {
            let limit = crate::quantity::shown(std::f64::consts::PI, unit);
            return Err(CadError::input(format!(
                "Use an angle from −{limit} to {limit} {unit}."
            )));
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
            AxisPoints | AxisPlanes | Cylinder | ThroughNormal | Coordinates | VertexPoint
            | Center | Intersection => return Err(CadError::input("This reference has no plane.")),
            Tangent => Plane::Tangent {
                surface: input(0)?,
                base: input(1)?,
                angle: self.value()?,
            },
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

    pub(super) fn switch(&mut self, method: Method) {
        self.method = method;
        self.inputs = [None; 3];
        self.active = 0;
        self.problem = None;
        self.number = if method == Angle {
            crate::quantity::shown(30f64.to_radians(), self.values.angle())
        } else {
            "0".into()
        };
    }

    pub(super) fn fields(&mut self, ui: &mut egui::Ui) {
        self.kinds(ui);
        ui.horizontal_wrapped(|ui| {
            let choices: &[(Method, &str)] = match self.method.construction_title() {
                Some("Axis") => &[
                    (AxisPoints, "Two points"),
                    (AxisPlanes, "Two planes"),
                    (Cylinder, "Cylinder"),
                    (ThroughNormal, "Normal"),
                ],
                Some(_) => &[
                    (Coordinates, "Coordinates"),
                    (VertexPoint, "Vertex"),
                    (Center, "Circle centre"),
                    (Intersection, "Intersection"),
                ],
                None => &[
                    (Angle, "Angle"),
                    (Points, "Three points"),
                    (Midplane, "Midplane"),
                    (Tangent, "Tangent"),
                    (Normal, "Normal"),
                    (Offset, "Offset"),
                ],
            };
            for &(kind, label) in choices {
                if ui.selectable_label(self.method == kind, label).clicked() && self.method != kind
                {
                    self.switch(kind);
                }
            }
        });
        ui.label(self.method.hint());
        if self.method == Coordinates {
            for (label, text) in ["X", "Y", "Z"].into_iter().zip(&mut self.xyz) {
                ui.horizontal(|ui| {
                    ui.label(format!("{label} ({})", self.values.length()));
                    ui.add(ferritecad_ui::number(egui::TextEdit::singleline(text)));
                });
            }
        }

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
                    crate::references::link(ui, &self.label(input), input, false);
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
            Angle | Tangent | Offset => {
                ui.horizontal(|ui| {
                    ui.label(if matches!(self.method, Angle | Tangent) {
                        format!("Angle ({})", self.values.angle())
                    } else {
                        format!("Offset ({})", self.units.length_unit().symbol())
                    });
                    if ui
                        .add(ferritecad_ui::number(egui::TextEdit::singleline(
                            &mut self.number,
                        )))
                        .changed()
                    {
                        self.problem = None;
                    }
                });
                if matches!(self.method, Angle | Tangent) {
                    let value = self
                        .value()
                        .map(|e| self.units.angle(e.value()))
                        .unwrap_or_default();
                    ui.small(format!("Number or formula   {value}"));
                }
            }
            _ => {}
        }
    }
}
