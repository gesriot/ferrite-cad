// SPDX-License-Identifier: MIT
//! Resolve a measurement in the current rebuild. No geometry handles leave the owner.
use crate::RebuildResult;
use ferritecad_kernel::{GeometryKernel, Measurement, SubShapeKind};
use ferritecad_topology::generative::Name;
use ferritecad_types::{CadError, ContentHash, ObjectId, Result, Unit};

/// One Body, or a uniquely named entity of its displayed shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct MeasureTarget {
    /// Body whose displayed result owns the geometry.
    pub body: ObjectId,
    /// Published result, kind and name digest. None requests the entire Body.
    pub entity: Option<(ObjectId, SubShapeKind, ContentHash)>,
}

/// Geometry properties in the document's display unit, squared for areas and cubed for volumes.
#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
    /// Length unit of the document.
    pub unit: Unit,
    /// Converted values for the selected geometry.
    pub geometry: Measurement,
}

impl RebuildResult {
    /// Resolve a unique name against the displayed body of this revision.
    pub fn locate(&self, target: MeasureTarget) -> Result<ferritecad_kernel::LocatedElement> {
        let shape = self
            .shape(target.body)
            .ok_or_else(|| CadError::input("the body has no built solid to measure"))?;
        let entity = if let Some((feature, kind, digest)) = target.entity {
            let names = self
                .topology()
                .feature(feature)
                .filter(|names| names.shape() == Some(shape))
                .ok_or_else(|| CadError::input("the selected result is no longer on this body"))?;
            let bound = names
                .bindings
                .get(&Name { kind, digest })
                .filter(|set| set.len() == 1)
                .and_then(|set| set.first())
                .copied()
                .ok_or_else(|| CadError::input("the selection has no unique geometric name"))?;
            Some(bound)
        } else {
            None
        };
        Ok(ferritecad_kernel::LocatedElement {
            shape,
            part: entity,
            world: Default::default(),
        })
    }

    /// Use only direct, unique bindings on the displayed Body. Never choose a descendant.
    pub fn measure(
        &self,
        kernel: &mut impl GeometryKernel,
        target: MeasureTarget,
        unit: Unit,
    ) -> Result<Measured> {
        let element = self.locate(target)?;
        let (shape, entity) = (element.shape, element.part);
        let mut geometry = kernel.measure(shape, entity)?;
        let mm = unit.per_base_unit();
        let square = mm * mm;
        let cube = square * mm;
        match &mut geometry {
            Measurement::Body {
                dimensions,
                centre,
                moments,
                volume,
                area,
                cavity_volume,
                ..
            } => {
                for size in dimensions {
                    *size /= mm;
                }
                for value in centre {
                    *value /= mm;
                }
                for value in moments {
                    *value /= cube * square;
                }
                *volume /= cube;
                *area /= square;
                *cavity_volume /= cube;
            }
            Measurement::Face { area, radius, .. } => {
                *area /= square;
                if let Some(r) = radius {
                    *r /= mm;
                }
            }
            Measurement::Edge { length, radius } => {
                *length /= mm;
                if let Some(r) = radius {
                    *r /= mm;
                }
            }
            Measurement::Vertex { point } => {
                for coordinate in point {
                    *coordinate /= mm;
                }
            }
        }
        Ok(Measured { unit, geometry })
    }
}
