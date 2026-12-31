// SPDX-License-Identifier: MIT
use super::*;
use Method::*;
use ferritecad_document::{DatumAxis as Axis, DatumPoint as Point};

impl Method {
    pub(super) fn construction_title(self) -> Option<&'static str> {
        match self {
            AxisPoints | AxisPlanes | Cylinder | ThroughNormal => Some("Axis"),
            Coordinates | VertexPoint | Center | Intersection => Some("Point"),
            _ => None,
        }
    }
}
impl Editor {
    pub(crate) fn construct(
        &mut self,
        path: &Path,
        source: &Source,
        axis: bool,
        lang: ferritecad_ui::Language,
    ) -> bool {
        if !self.begin(path, source, None, lang) {
            return false;
        }
        let f = self.form.as_mut().expect("opened");
        f.start(usize::from(!axis) + 1);
        true
    }
}
impl Form {
    /// A new plane, axis or point, by its place in `fresh`.
    fn start(&mut self, kind: usize) {
        self.name.clone_from(&self.fresh[kind]);
        self.switch([Angle, AxisPoints, Coordinates][kind]);
    }

    // A narrow ribbon has room for Plane alone. The other two start here.
    pub(super) fn kinds(&mut self, ui: &mut egui::Ui) {
        if self.saved.is_some() || self.original.is_some() {
            return;
        }
        let current = match self.method.construction_title() {
            None => 0,
            Some("Axis") => 1,
            Some(_) => 2,
        };
        let lang = ferritecad_ui::Language::from_ui(ui);
        ui.horizontal(|ui| {
            for (kind, label) in [
                crate::language::text!("Plane"),
                crate::language::text!("Axis"),
                crate::language::text!("Point"),
            ]
            .into_iter()
            .enumerate()
            {
                if ui
                    .selectable_label(kind == current, label.get(lang))
                    .clicked()
                    && kind != current
                {
                    self.start(kind);
                }
            }
        });
        ui.separator();
    }

    pub(super) fn restore_construction(&mut self, payload: &ObjectPayload) {
        let (method, a, b) = match payload {
            ObjectPayload::DatumAxis(axis) => match *axis {
                Axis::Points { first, second } => (AxisPoints, Some(first), Some(second)),
                Axis::Planes { first, second } => (AxisPlanes, Some(first), Some(second)),
                Axis::Cylinder { face } => (Cylinder, Some(face), None),
                Axis::Normal { point, plane } => (ThroughNormal, Some(point), Some(plane)),
            },
            ObjectPayload::DatumPoint(point) => match *point {
                Point::Coordinates { ref xyz } => {
                    self.xyz = xyz
                        .each_ref()
                        .map(|e| crate::quantity::text(e, self.values.length()));
                    (Coordinates, None, None)
                }
                Point::Vertex { vertex } => (VertexPoint, Some(vertex), None),
                Point::Center { circle } => (Center, Some(circle), None),
                Point::Intersection { axis, plane } => (Intersection, Some(axis), Some(plane)),
            },
            _ => unreachable!(),
        };
        self.method = method;
        self.inputs = [a, b, None];
    }

    pub(super) fn construction_changes(&self) -> Result<Vec<EditChange>> {
        let object = self.object;
        let name = Some(self.name.clone());
        let input =
            |i: usize| self.inputs[i].ok_or_else(|| CadError::input(self.method.hint(self.lang)));
        let payload = match self.method {
            AxisPoints => ObjectPayload::DatumAxis(Axis::Points {
                first: input(0)?,
                second: input(1)?,
            }),
            AxisPlanes => ObjectPayload::DatumAxis(Axis::Planes {
                first: input(0)?,
                second: input(1)?,
            }),
            Cylinder => ObjectPayload::DatumAxis(Axis::Cylinder { face: input(0)? }),
            ThroughNormal => ObjectPayload::DatumAxis(Axis::Normal {
                point: input(0)?,
                plane: input(1)?,
            }),
            Coordinates => {
                let field = |i: usize| {
                    self.values.value(
                        &self.xyz[i],
                        self.values.length(),
                        match &self.original {
                            Some(ObjectPayload::DatumPoint(Point::Coordinates { xyz })) => {
                                Some(&xyz[i])
                            }
                            _ => None,
                        },
                    )
                };
                ObjectPayload::DatumPoint(Point::Coordinates {
                    xyz: [field(0)?, field(1)?, field(2)?],
                })
            }
            VertexPoint => ObjectPayload::DatumPoint(Point::Vertex { vertex: input(0)? }),
            Center => ObjectPayload::DatumPoint(Point::Center { circle: input(0)? }),
            Intersection => ObjectPayload::DatumPoint(Point::Intersection {
                axis: input(0)?,
                plane: input(1)?,
            }),
            _ => unreachable!(),
        };
        if Some(&payload) == self.original.as_ref() {
            return Ok(vec![]);
        }
        let edit = self.original.is_some();
        Ok(vec![match payload {
            ObjectPayload::DatumAxis(axis) if edit => EditChange::SetDatumAxis { object, axis },
            ObjectPayload::DatumPoint(point) if edit => EditChange::SetDatumPoint { object, point },
            ObjectPayload::DatumAxis(axis) => EditChange::AddDatumAxis { object, name, axis },
            ObjectPayload::DatumPoint(point) => EditChange::AddDatumPoint {
                object,
                name,
                point,
            },
            _ => unreachable!(),
        }])
    }
}
