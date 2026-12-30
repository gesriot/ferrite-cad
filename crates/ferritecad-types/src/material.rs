// SPDX-License-Identifier: MIT
use crate::{CadError, Result};
use serde::{Deserialize, Serialize};

/// A uniform material. The density travels with the name, including for presets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Stored")]
pub struct Material {
    name: String,
    density_kg_m3: f64,
}

// All constructors reject NaN.
impl Eq for Material {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    name: String,
    density_kg_m3: f64,
}

impl TryFrom<Stored> for Material {
    type Error = CadError;
    fn try_from(s: Stored) -> Result<Self> {
        Self::new(&s.name, s.density_kg_m3)
    }
}

impl Material {
    pub fn new(name: &str, density_kg_m3: f64) -> Result<Self> {
        let name = name.trim();
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(CadError::input(
                "Enter a material name without control characters.",
            ));
        }
        if !density_kg_m3.is_finite() || density_kg_m3 <= 0. {
            return Err(CadError::input("Density must be finite and positive."));
        }
        Ok(Self {
            name: name.to_owned(),
            density_kg_m3,
        })
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn density_kg_m3(&self) -> f64 {
        self.density_kg_m3
    }
}

impl Material {
    /// Display name and factor from one displayed density unit to kg/m³.
    pub fn density_unit(length: crate::Unit) -> (&'static str, f64) {
        if matches!(length, crate::Unit::Inch | crate::Unit::Foot) {
            ("lb/in³", 0.45359237 / 0.0254_f64.powi(3))
        } else {
            ("g/cm³", 1000.)
        }
    }
    pub fn description(&self, length: crate::Unit) -> String {
        let (unit, factor) = Self::density_unit(length);
        let density = self.density_kg_m3 / factor;
        let number = if density < 0.000001 {
            format!("{density:e}")
        } else {
            format!("{density:.8}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_string()
        };
        format!("{} · {number} {unit}", self.name)
    }
}
