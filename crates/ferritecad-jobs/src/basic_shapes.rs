// SPDX-License-Identifier: MIT
//! A basic solid expands into ordinary edits. The preview and the accepted
//! change use the same object, curve and dimension identities.
use ferritecad_document::{
    DatumPlane, DatumReference, EditChange, EndCondition, EntityReference, Expression,
    FeatureAddition, Point2, RevolveAxis, RevolveExtent, Sketch, SketchConstraint,
    SketchConstraintRule as Rule, SketchCurve, SketchGeometry as Geometry, SketchPointRef as Point,
    SketchPointSelector::{Center, End, Start},
    SolidOperation,
};
use ferritecad_types::{CadError, ObjectId, Result, StableEntityId as Id, Transform};
use std::f64::consts::FRAC_PI_2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Box,
    Cylinder,
    Sphere,
    Cone,
    Torus,
}

impl Shape {
    pub fn name(self) -> &'static str {
        match self {
            Self::Box => "Box",
            Self::Cylinder => "Cylinder",
            Self::Sphere => "Sphere",
            Self::Cone => "Cone",
            Self::Torus => "Torus",
        }
    }

    /// Input order shared by the form and CLI. Defaults are in mm.
    pub fn dimensions(self) -> &'static [(&'static str, f64)] {
        match self {
            Self::Box => &[("Length", 40.), ("Width", 30.), ("Height", 20.)],
            Self::Cylinder | Self::Cone => &[("Radius", 10.), ("Height", 20.)],
            Self::Sphere => &[("Radius", 10.)],
            Self::Torus => &[("Major radius", 15.), ("Tube radius", 5.)],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    XY,
    Plane(ObjectId),
    Face {
        body: ObjectId,
        result: ObjectId,
        face: EntityReference,
    },
}

#[derive(Debug)]
pub struct Plan {
    pub shape: Shape,
    pub support: Support,
    pub body: ObjectId,
    feature: ObjectId,
    base: ObjectId,
    section: ObjectId,
    axis_sketch: ObjectId,
    profile: ObjectId,
    axis: Id,
    curves: [Id; 4],
    constraints: [Id; 11],
}

impl Plan {
    pub fn new(shape: Shape, support: Support) -> Self {
        Self {
            shape,
            support,
            body: ObjectId::new(),
            feature: ObjectId::new(),
            base: ObjectId::new(),
            section: ObjectId::new(),
            axis_sketch: ObjectId::new(),
            profile: ObjectId::new(),
            axis: Id::new(),
            curves: std::array::from_fn(|_| Id::new()),
            constraints: std::array::from_fn(|_| Id::new()),
        }
    }

    pub fn changes(
        &self,
        at: Point2,
        sizes: &[Expression],
        operation: SolidOperation,
    ) -> Result<Vec<EditChange>> {
        if sizes.len() != self.shape.dimensions().len() || sizes.iter().any(|e| e.value() <= 0.) {
            return Err(CadError::input(format!(
                "{} needs {} positive lengths.",
                self.shape.name(),
                self.shape.dimensions().len()
            )));
        }
        let target = match (self.support, operation) {
            (_, SolidOperation::NewBody) => None,
            (Support::Face { body, .. }, SolidOperation::Add | SolidOperation::Cut) => Some(body),
            _ => return Err(CadError::input("Choose a planar face for Add or Cut.")),
        };
        let mut edits = Vec::new();
        let turn = matches!(self.shape, Shape::Sphere | Shape::Cone | Shape::Torus);
        let mut plane = match self.support {
            Support::Plane(id) => id,
            Support::XY => {
                if !turn {
                    edits.push(EditChange::AddDatumPlane {
                        object: self.base,
                        name: Some("XY".into()),
                        plane: DatumPlane::Fixed {
                            placement: Transform::IDENTITY,
                        },
                    });
                }
                self.base
            }
            Support::Face { result, face, .. } => {
                edits.push(EditChange::AddDatumPlane {
                    object: self.base,
                    name: Some("Face plane".into()),
                    plane: DatumPlane::Face {
                        result,
                        face,
                        offset_mm: Expression::constant(0.)?,
                    },
                });
                self.base
            }
        };
        let cut = operation == SolidOperation::Cut;
        if turn {
            // The profile Y axis points along the support normal. A construction
            // line keeps the chosen location attached when the support moves.
            let section = if self.support == Support::XY {
                DatumPlane::Fixed {
                    placement: Transform::from_rows([
                        [1., 0., 0., at.x],
                        [0., 0., -1., at.y],
                        [0., 1., 0., 0.],
                    ])?,
                }
            } else {
                edits.push(EditChange::AddSketch {
                    object: self.axis_sketch,
                    name: Some("Section axis".into()),
                    sketch: Sketch {
                        plane,
                        curves: vec![curve(
                            self.axis,
                            Geometry::Line {
                                start: at,
                                end: Point2::new(at.x + 1., at.y)?,
                            },
                            true,
                        )],
                        constraints: vec![],
                    },
                });
                DatumPlane::Angle {
                    base: DatumReference::Plane { object: plane },
                    line: DatumReference::Curve {
                        sketch: self.axis_sketch,
                        curve: self.axis,
                    },
                    angle: Expression::constant(FRAC_PI_2)?,
                }
            };
            plane = self.section;
            edits.push(EditChange::AddDatumPlane {
                object: plane,
                name: Some("Section plane".into()),
                plane: section,
            });
        }
        let sketch = self.sketch(plane, at, sizes, cut)?;
        edits.push(EditChange::AddSketch {
            object: self.profile,
            name: Some(format!("{} profile", self.shape.name())),
            sketch,
        });
        let (kind, feature) = if turn {
            (
                "Revolve",
                FeatureAddition::Revolve {
                    profile: self.profile,
                    regions: vec![],
                    axis: RevolveAxis::SketchY,
                    extent: RevolveExtent::FullTurn,
                    operation,
                },
            )
        } else {
            (
                "Extrude",
                FeatureAddition::Extrude {
                    profile: self.profile,
                    regions: vec![],
                    end_condition: EndCondition::Blind {
                        distance: sizes[sizes.len() - 1].clone(),
                    },
                    reversed: cut,
                    operation,
                },
            )
        };
        edits.push(if let Some(body) = target {
            EditChange::AddFeature {
                object: self.feature,
                body,
                name: Some(kind.into()),
                feature,
            }
        } else {
            EditChange::AddBody {
                object: self.body,
                name: Some(self.shape.name().into()),
                feature_object: self.feature,
                feature_name: Some(kind.into()),
                feature,
            }
        });
        Ok(edits)
    }

    fn sketch(&self, plane: ObjectId, at: Point2, d: &[Expression], cut: bool) -> Result<Sketch> {
        let mut sketch = Sketch {
            plane,
            curves: vec![],
            constraints: vec![],
        };
        let [a, b, c, _] = self.curves;
        let origin = Point2::ORIGIN;
        let mut rule = |rule| {
            sketch.constraints.push(SketchConstraint {
                id: self.constraints[sketch.constraints.len()],
                rule,
            })
        };
        let fixed = |point, at: Point2| -> Result<Rule> {
            Ok(Rule::Fixed {
                point,
                x: Expression::constant(at.x)?,
                y: Expression::constant(at.y)?,
            })
        };
        let distance = |id, i: usize| Rule::Distance {
            a: Point::new(id, Start),
            b: Point::new(id, End),
            distance: d[i].clone(),
        };
        let radius = d[0].value();
        match self.shape {
            Shape::Box | Shape::Cone => {
                let cone = self.shape == Shape::Cone;
                let p = if cone { origin } else { at };
                let x = p.x + radius;
                let y = p.y
                    + if cone && cut {
                        -d[1].value()
                    } else {
                        d[1].value()
                    };
                let mut vertices = vec![p, Point2::new(x, p.y)?];
                if !cone {
                    vertices.push(Point2::new(x, y)?);
                }
                vertices.push(Point2::new(p.x, y)?);
                for (i, &start) in vertices.iter().enumerate() {
                    let next = (i + 1) % vertices.len();
                    let id = self.curves[i];
                    sketch.curves.push(curve(
                        id,
                        Geometry::Line {
                            start,
                            end: vertices[next],
                        },
                        false,
                    ));
                    let (u, v) = (Point::new(id, Start), Point::new(id, End));
                    rule(Rule::Coincident {
                        a: v,
                        b: Point::new(self.curves[next], Start),
                    });
                    if !cone || i != 1 {
                        rule(if i == 0 || (!cone && i == 2) {
                            Rule::Horizontal { a: u, b: v }
                        } else {
                            Rule::Vertical { a: u, b: v }
                        });
                    }
                }
                rule(fixed(Point::new(a, Start), p)?);
                rule(distance(a, 0));
                rule(distance(if cone { c } else { b }, 1));
            }
            Shape::Cylinder => {
                sketch
                    .curves
                    .push(curve(a, Geometry::Circle { center: at, radius }, false));
                rule(fixed(Point::new(a, Center), at)?);
                rule(Rule::Radius {
                    curve: a,
                    radius: d[0].clone(),
                });
            }
            Shape::Sphere => {
                sketch.curves.push(curve(
                    a,
                    Geometry::Arc {
                        center: origin,
                        radius,
                        start_angle: -FRAC_PI_2,
                        end_angle: FRAC_PI_2,
                    },
                    false,
                ));
                sketch.curves.push(curve(
                    b,
                    Geometry::Line {
                        start: Point2::new(0., radius)?,
                        end: Point2::new(0., -radius)?,
                    },
                    false,
                ));
                let center = Point::new(a, Center);
                rule(fixed(center, origin)?);
                rule(Rule::Radius {
                    curve: a,
                    radius: d[0].clone(),
                });
                for (arc, line) in [(Start, End), (End, Start)] {
                    let end = Point::new(a, arc);
                    rule(Rule::Vertical { a: center, b: end });
                    rule(Rule::Coincident {
                        a: end,
                        b: Point::new(b, line),
                    });
                }
            }
            Shape::Torus => {
                let tube = d[1].value();
                if tube >= radius {
                    return Err(CadError::input(
                        "Tube radius must be smaller than major radius.",
                    ));
                }
                let center = Point2::new(radius, 0.)?;
                sketch.curves.push(curve(
                    a,
                    Geometry::Circle {
                        center,
                        radius: tube,
                    },
                    false,
                ));
                sketch.curves.push(curve(
                    b,
                    Geometry::Line {
                        start: origin,
                        end: center,
                    },
                    true,
                ));
                let start = Point::new(b, Start);
                let end = Point::new(b, End);
                rule(fixed(start, origin)?);
                rule(Rule::Horizontal { a: start, b: end });
                rule(distance(b, 0));
                rule(Rule::Coincident {
                    a: end,
                    b: Point::new(a, Center),
                });
                rule(Rule::Radius {
                    curve: a,
                    radius: d[1].clone(),
                });
            }
        }
        Ok(sketch)
    }
}

fn curve(id: Id, geometry: Geometry, construction: bool) -> SketchCurve {
    SketchCurve {
        id,
        construction,
        projection: None,
        geometry,
    }
}
