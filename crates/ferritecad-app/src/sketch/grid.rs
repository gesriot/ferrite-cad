// SPDX-License-Identifier: MIT
//! Grid steps for placing and dragging geometry in the sketch viewport.
/// Editor-only step. Not model data, not a preference, not persisted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Snap {
    #[default]
    Off,
    Tenth,
    One,
    Five,
    Ten,
}

impl Snap {
    pub(crate) const CHOICES: [(Self, &'static str); 5] = [
        (Self::Off, "Off"),
        (Self::Tenth, "0.1 mm"),
        (Self::One, "1 mm"),
        (Self::Five, "5 mm"),
        (Self::Ten, "10 mm"),
    ];
    pub(crate) fn name(self, unit: ferritecad_types::Unit) -> String {
        match self {
            Self::Off => "Off".to_owned(),
            Self::Tenth => format!("0.1 {unit}"),
            Self::One => format!("1 {unit}"),
            Self::Five => format!("5 {unit}"),
            Self::Ten => format!("10 {unit}"),
        }
    }
    #[cfg(test)]
    pub(crate) fn label(self) -> &'static str {
        Snap::CHOICES
            .iter()
            .find(|(value, _)| *value == self)
            .map(|(_, label)| *label)
            .expect("every Snap value has a label")
    }
    pub(crate) fn round(self, value: f64) -> f64 {
        let snapped = match self {
            Self::Off => return value,
            // Multiply/divide by ten instead of by the inexact binary 0.1:
            // decimal halves round away from zero, and 3/10 displays as "0.3".
            Self::Tenth => (value * 10.0).round() / 10.0,
            Self::One => value.round(),
            Self::Five => (value / 5.0).round() * 5.0,
            Self::Ten => (value / 10.0).round() * 10.0,
        };
        // Both directions of approach select the same zero grid node.
        let snapped = if snapped == 0.0 { 0.0 } else { snapped };
        // Keep invalid pointer coordinates invalid. A
        // float-to-integer cast would turn NaN into zero or saturate it.
        if snapped.is_finite() { snapped } else { value }
    }
}
