// SPDX-License-Identifier: MIT
use crate::{Expression, Sketch, SketchGeometry};
use ferritecad_types::{CadError, ObjectId, Result, StableEntityId};
use ferritecad_types::{Refusal, Spelling};
use serde::{Deserialize, Serialize};

/// A common drill profile applied at the main points of one sketch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hole {
    /// Solid set to cut.
    pub previous: ObjectId,
    /// Drawing supplying the centres and placement.
    pub sketch: ObjectId,
    /// Drill along the normal instead of against it.
    pub reversed: bool,
    /// Diameter of the straight wall.
    pub diameter: Expression,
    /// End condition and optional tip.
    pub extent: HoleExtent,
    /// Treatment of the entrance.
    pub head: HoleHead,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screw: Option<crate::Screw>,
}

/// Length of the bore measured from the drawing plane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum HoleExtent<T = Expression> {
    /// The tip extends beyond the given depth.
    Blind { depth: T, tip: HoleTip<T> },
    /// Cover the complete preceding result along the drilling direction.
    ThroughAll,
}

/// End of a blind bore.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum HoleTip<T = Expression> {
    /// Planar bottom.
    Flat,
    /// Drill point with the given included angle.
    Drill { angle: T },
}

/// Entrance section starting at the sketch plane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum HoleHead<T = Expression> {
    /// Straight bore.
    Simple,
    /// Wider cylindrical section with a flat floor.
    Counterbore { diameter: T, depth: T },
    /// Conical opening with the given included angle.
    Countersink { diameter: T, angle: T },
}

impl Sketch {
    /// Identities of the main points in drawing order.
    pub fn hole_points(&self) -> impl Iterator<Item = StableEntityId> + '_ {
        self.curves
            .iter()
            .filter(|c| !c.construction && matches!(c.geometry, SketchGeometry::Point { .. }))
            .map(|c| c.id)
            .chain(
                Self::pattern_copies(&self.curves, &self.constraints)
                    .into_iter()
                    .flatten()
                    .filter(|c| {
                        !c.construction && matches!(c.geometry, SketchGeometry::Point { .. })
                    })
                    .map(|c| c.id),
            )
    }
}

impl Hole {
    /// Depth where the entrance meets the straight bore, in millimetres.
    pub fn head_depth(&self) -> f64 {
        match &self.head {
            HoleHead::Simple => 0.,
            HoleHead::Counterbore { depth, .. } => depth.value(),
            HoleHead::Countersink { diameter, angle } => {
                (diameter.value() - self.diameter.value()) / (2. * (angle.value() / 2.).tan())
            }
        }
    }
    pub(crate) fn dimensions(&self) -> Result<()> {
        let positive = |e: &Expression, what: &str| {
            if e.value() > 0. && e.value().is_finite() {
                Ok(())
            } else {
                Err(CadError::input(format!(
                    "hole {what} must be positive and finite"
                )))
            }
        };
        let angle = |e: &Expression, what: &str| {
            if e.value() > 0. && e.value() < std::f64::consts::PI {
                Ok(())
            } else {
                Err(CadError::invalid(
                    Refusal::new(format!(
                        "hole {what} angle must be greater than 0 and less than "
                    ))
                    .number(180., Spelling::Degrees),
                ))
            }
        };
        if let Some(screw) = self.screw {
            use crate::Recess;
            let recess = match self.head {
                HoleHead::Simple => Recess::Simple,
                HoleHead::Counterbore { .. } => Recess::Counterbore,
                HoleHead::Countersink { .. } => Recess::Countersink,
            };
            let (diameter, head) = screw.dimensions(recess)?;
            if self.diameter != diameter || self.head != head {
                return Err(CadError::input(
                    "Hole dimensions disagree with the screw designation",
                ));
            }
        }
        positive(&self.diameter, "diameter")?;
        match &self.head {
            HoleHead::Simple => {}
            HoleHead::Counterbore { diameter, .. } | HoleHead::Countersink { diameter, .. } => {
                positive(diameter, "head diameter")?;
                if diameter.value() <= self.diameter.value() {
                    return Err(CadError::input(
                        "hole head diameter must exceed the bore diameter",
                    ));
                }
            }
        }
        match &self.head {
            HoleHead::Simple => {}
            HoleHead::Counterbore { depth, .. } => positive(depth, "counterbore depth")?,
            HoleHead::Countersink { angle: a, .. } => angle(a, "countersink")?,
        }
        if let HoleExtent::Blind { depth, tip } = &self.extent {
            positive(depth, "depth")?;
            if let HoleTip::Drill { angle: a } = tip {
                angle(a, "drill")?;
            }
            if self.head_depth() >= depth.value() {
                return Err(CadError::input("hole head must end before the blind depth"));
            }
        }
        Ok(())
    }
}
