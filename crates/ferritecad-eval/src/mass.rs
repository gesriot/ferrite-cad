// SPDX-License-Identifier: MIT
//! Mass of displayed solids, independent of the display unit and triangulation.
use crate::{RebuildResult, RebuildStatus};
use ferritecad_document::{Material, ObjectPayload, ObjectRecord, consumed_bodies};
use ferritecad_kernel::{GeometryKernel, Measurement};
use ferritecad_types::{ObjectId, Unit};
use serde::Serialize;

/// The three moments use axes through the centre parallel to the document axes.
#[derive(Clone, Copy, PartialEq, Debug, Serialize)]
pub struct MassProperties {
    pub mass_kg: f64,
    pub centre_mm: [f64; 3],
    pub moments_kg_mm2: [f64; 3],
}

impl MassProperties {
    fn combine(self, other: Self) -> Self {
        let mass_kg = self.mass_kg + other.mass_kg;
        let delta: [f64; 3] = std::array::from_fn(|i| other.centre_mm[i] - self.centre_mm[i]);
        let centre_mm =
            std::array::from_fn(|i| self.centre_mm[i] + delta[i] * (other.mass_kg / mass_kg));
        // Parallel axis theorem about the combined centre. Sum the two
        // perpendicular squares directly to avoid subtracting close values.
        let reduced = self.mass_kg * (other.mass_kg / mass_kg);
        let moments_kg_mm2 = std::array::from_fn(|i| {
            self.moments_kg_mm2[i]
                + other.moments_kg_mm2[i]
                + reduced * (delta[(i + 1) % 3].powi(2) + delta[(i + 2) % 3].powi(2))
        });
        Self {
            mass_kg,
            centre_mm,
            moments_kg_mm2,
        }
    }
    fn valid(&self) -> bool {
        self.mass_kg > 0.
            && self.mass_kg.is_finite()
            && self.centre_mm.iter().all(|n| n.is_finite())
            && self
                .moments_kg_mm2
                .iter()
                .all(|n| n.is_finite() && *n >= 0.)
    }
}

#[derive(Clone, PartialEq, Debug, Serialize)]
pub struct BodyMass {
    pub body: ObjectId,
    pub name: String,
    pub material: Option<Material>,
    pub properties: Option<MassProperties>,
}

#[derive(Default, Clone, PartialEq, Debug, Serialize)]
pub struct MassReport {
    pub bodies: Vec<BodyMass>,
    pub total: Option<MassProperties>,
}

impl RebuildResult {
    /// Measurement can fail even for a drawable shape. Keep the scene available
    /// and leave the affected body and total without properties in that case.
    pub fn mass_properties(
        &self,
        objects: &[ObjectRecord],
        kernel: &mut (impl GeometryKernel + ?Sized),
    ) -> MassReport {
        let consumed = consumed_bodies(objects);
        let mut report = MassReport::default();
        let failures = self.report().degraded_bodies;
        for object in objects {
            let ObjectPayload::Body(body) = &object.payload else {
                continue;
            };
            let id = object.id;
            if consumed.contains(&id)
                || body.tip_feature.is_none()
                || matches!(self.status(id), Some(RebuildStatus::Suppressed))
            {
                continue;
            }
            let properties = if let Some(material) = &body.material
                && let Some(shape) = self.shape(id)
                && matches!(self.status(id), Some(RebuildStatus::Built))
                && !failures.iter().any(|b| b.id == id)
                && let Ok(Measurement::Body {
                    volume,
                    centre,
                    moments,
                    ..
                }) = kernel.measure(shape, None)
            {
                let kg_per_mm3 = material.density_kg_m3() * 1e-9;
                let p = MassProperties {
                    mass_kg: volume * kg_per_mm3,
                    centre_mm: centre,
                    moments_kg_mm2: moments.map(|n| n * kg_per_mm3),
                };
                p.valid().then_some(p)
            } else {
                None
            };
            report.bodies.push(BodyMass {
                body: id,
                name: object.name.clone().unwrap_or_else(|| "Body".into()),
                material: body.material.clone(),
                properties,
            });
        }
        if report.bodies.iter().all(|b| b.properties.is_some()) {
            report.total = report
                .bodies
                .iter()
                .filter_map(|b| b.properties)
                .reduce(MassProperties::combine)
                .filter(MassProperties::valid);
        }
        report
    }
}

impl MassProperties {
    /// Coordinates and moments follow the document length unit. JSON stays in kg and mm.
    pub fn description(self, unit: Unit) -> String {
        fn number(x: f64) -> String {
            if x == 0. {
                return "0".into();
            }
            if !(1e-5..1e7).contains(&x.abs()) {
                return format!("{x:.5e}");
            }
            format!("{x:.7}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .into()
        }
        let length = unit.per_base_unit();
        let (weight, kg) = if matches!(unit, Unit::Inch | Unit::Foot) {
            ("lb", 0.45359237)
        } else {
            ("kg", 1.)
        };
        let xyz = self.centre_mm.map(|v| number(v / length)).join(", ");
        let moments = self
            .moments_kg_mm2
            .map(|v| number(v / (kg * length * length)))
            .join(", ");
        format!(
            "Mass {} {weight}\nCentre of mass (X, Y, Z)\n{xyz} {unit}\nMoments of inertia (X, Y, Z)\n{moments} {weight}·{unit}²",
            number(self.mass_kg / kg)
        )
    }
}
