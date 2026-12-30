// SPDX-License-Identifier: MIT
use crate::Expression;
use ferritecad_types::{CadError, ObjectId, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RibSide {
    Both,
    Positive,
    Negative,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rib {
    pub previous: ObjectId,
    pub sketch: ObjectId,
    pub thickness: Expression,
    pub draft: Expression,
    pub side: crate::RibSide,
}
impl Rib {
    pub(crate) fn dimensions(&self) -> Result<()> {
        if !(0.0..std::f64::consts::FRAC_PI_2).contains(&self.draft.value()) {
            return Err(CadError::input(
                "draft must be at least zero and less than 90 degrees",
            ));
        }
        if !self.thickness.value().is_finite() || self.thickness.value() <= 0. {
            return Err(CadError::input("rib thickness must be positive"));
        }
        Ok(())
    }
}
