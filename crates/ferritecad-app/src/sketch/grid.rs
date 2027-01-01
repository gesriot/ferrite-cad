// SPDX-License-Identifier: MIT
//! Grid steps for placing and dragging geometry in the sketch viewport.
/// Window preference in display units, independent of the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Snap {
    #[default]
    Auto,
    Off,
    Tenth,
    One,
    Five,
    Ten,
}

impl Snap {
    pub(crate) fn preference(ctx: &egui::Context) -> Self {
        ctx.data(|d| d.get_temp(egui::Id::new("sketch grid")).unwrap_or_default())
    }

    pub(crate) fn remember(self, ctx: &egui::Context) {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("sketch grid"), self));
    }

    pub(crate) const CHOICES: [(Self, &'static str); 5] = [
        (Self::Off, "Off"),
        (Self::Tenth, "0.1 mm"),
        (Self::One, "1 mm"),
        (Self::Five, "5 mm"),
        (Self::Ten, "10 mm"),
    ];
    pub(crate) fn name(self, unit: ferritecad_types::Unit) -> String {
        match self {
            Self::Auto => "Auto".to_owned(),
            Self::Off => "Off".to_owned(),
            Self::Tenth => format!("0.1 {unit}"),
            Self::One => format!("1 {unit}"),
            Self::Five => format!("5 {unit}"),
            Self::Ten => format!("10 {unit}"),
        }
    }
    pub(crate) fn display(
        self,
        unit: ferritecad_types::Unit,
        lang: ferritecad_ui::Language,
    ) -> String {
        match self {
            Self::Auto => crate::language::tr!(lang, "Auto").to_owned(),
            Self::Off => crate::language::tr!(lang, "Off").to_owned(),
            _ => self.name(unit),
        }
    }
    pub(crate) fn label(self) -> &'static str {
        if self == Self::Auto {
            return "Auto";
        }
        Snap::CHOICES
            .iter()
            .find(|(value, _)| *value == self)
            .map(|(_, label)| *label)
            .expect("every Snap value has a label")
    }
    pub(crate) fn round(self, value: f64) -> f64 {
        self.round_at(value, 1.)
    }

    pub(crate) fn round_at(self, value: f64, automatic: f64) -> f64 {
        let snapped = match self {
            Self::Auto if automatic < 1. => {
                let ticks = (1. / automatic).round();
                (value * ticks).round() / ticks
            }
            Self::Auto => (value / automatic).round() * automatic,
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

/// Nearest 1, 2 or 5 times a power of ten.
pub(crate) fn nearest_step(desired: f64) -> f64 {
    let decade = 10_f64.powf(desired.log10().floor());
    let multiplier = match desired / decade {
        x if x < 1.5 => 1.,
        x if x < 3.5 => 2.,
        x if x < 7.5 => 5.,
        _ => 10.,
    };
    (decade * multiplier).max(1e-9)
}
