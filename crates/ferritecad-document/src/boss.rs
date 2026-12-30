// SPDX-License-Identifier: MIT
use crate::Expression;
use ferritecad_types::{CadError, ObjectId, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BossExtent<T = Expression> {
    Height {
        height: T,
    },
    UpToFace {
        result: ObjectId,
        face: crate::EntityReference,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Boss {
    pub previous: ObjectId,
    pub sketch: ObjectId,
    pub diameter: Expression,
    pub bore: Expression,
    pub draft: Expression,
    pub fillet: Expression,
    pub extent: crate::BossExtent,
    pub reversed: bool,
}
impl Boss {
    pub(crate) fn dimensions(&self) -> Result<()> {
        if !(0.0..std::f64::consts::FRAC_PI_2).contains(&self.draft.value()) {
            return Err(CadError::input(
                "draft must be at least zero and less than 90 degrees",
            ));
        }
        if !(self.diameter.value().is_finite()
            && self.diameter.value() > self.bore.value()
            && self.bore.value() >= 0.)
        {
            return Err(CadError::input(
                "the bore must be nonnegative and smaller than the outside diameter",
            ));
        }
        if !self.fillet.value().is_finite() || self.fillet.value() < 0. {
            return Err(CadError::input("the root radius cannot be negative"));
        }
        match &self.extent {
            BossExtent::Height { height }
                if !height.value().is_finite() || height.value() <= 0. =>
            {
                return Err(CadError::input("boss height must be positive"));
            }
            BossExtent::UpToFace { face, .. } => {
                crate::entity_reference::validate_kind(face, crate::EntityKind::Face)?;
                if face.meaning.selection != crate::Selection::One {
                    return Err(CadError::input("select one face to limit the bosses"));
                }
            }
            _ => {}
        }
        Ok(())
    }
}
