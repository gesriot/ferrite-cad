// SPDX-License-Identifier: MIT
//! Display values shared by sketch dimensions and constraint labels.
use crate::{DirectedAngle, DocumentMeta};
use ferritecad_types::Unit;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SketchUnits {
    length: Unit,
    angle: Unit,
}

impl Default for SketchUnits {
    fn default() -> Self {
        Self {
            length: Unit::Millimeter,
            angle: Unit::Degree,
        }
    }
}

impl From<&DocumentMeta> for SketchUnits {
    fn from(meta: &DocumentMeta) -> Self {
        Self {
            length: meta.display_length_unit,
            angle: meta.display_angle_unit,
        }
    }
}

impl SketchUnits {
    pub fn error(self, error: &ferritecad_types::CadError) -> String {
        error.description().render(self.length, self.angle)
    }

    /// Display length unit shared by the drawing and geometric measurements.
    pub fn length_unit(self) -> Unit {
        self.length
    }

    pub fn angle_unit(self) -> Unit {
        self.angle
    }

    pub fn length(self, mm: f64) -> String {
        format!(
            "{} {}",
            compact(mm / self.length.per_base_unit()),
            self.length.symbol()
        )
    }

    pub fn angle(self, radians: f64) -> String {
        if self.angle == Unit::Degree {
            let degrees = DirectedAngle::from_radians(radians)
                .map(compact_degrees)
                .unwrap_or_else(|_| compact(ferritecad_types::display_degrees(radians)));
            return format!("{degrees}°");
        }
        format!("{} rad", compact(radians))
    }
}

fn compact(value: f64) -> String {
    let exact = value.to_string();
    if exact.chars().count() <= 9 {
        return exact;
    }
    if (1e-3..1e6).contains(&value.abs()) {
        let fixed = format!("{value:.4}");
        let trimmed = fixed.trim_end_matches('0').trim_end_matches('.');
        // Discard a single rounding step from arithmetic such as 0.1 + 0.2.
        if trimmed
            .parse::<f64>()
            .is_ok_and(|v| v.to_bits().abs_diff(value.to_bits()) <= 1)
        {
            return trimmed.to_owned();
        }
        return format!("{trimmed}…");
    }
    format!("{value:.3e}")
}

/// A degree input for the UI, verified through the existing document converter. Its inverse
/// calculation can round to the neighbour of the original input. Prefer the document's display;
/// otherwise try four adjacent floats each way, accepting only exact equality of stored radians.
/// This bounded search changes neither the converter nor CLI output. If no input is found (some
/// arbitrary stored radians have none), keep the displayed degree value.
pub fn editable_degrees(angle: DirectedAngle) -> f64 {
    let shown = angle.degrees();
    let matches = |value| {
        value > -180.
            && DirectedAngle::from_degrees(value).is_ok_and(|candidate| candidate == angle)
    };
    if matches(shown) {
        return shown;
    }
    let (mut lower, mut upper) = (shown, shown);
    for _ in 0..4 {
        lower = lower.next_down();
        upper = upper.next_up();
        for value in [lower, upper] {
            if matches(value) {
                return value;
            }
        }
    }
    shown
}

/// An angle short enough for a label, and never one that reads as another value: its shortest
/// exact spelling when that has at most nine characters, else four decimals followed by an
/// ellipsis. A value that four decimals would turn into `0`, `180` or `-180` while it is not that
/// number is written with all its digits (in scientific form when it is tiny), because a label
/// that says `180…` for 179.9999999 would show the opposite direction.
fn compact_degrees(angle: DirectedAngle) -> String {
    let value = editable_degrees(angle);
    let exact = value.to_string();
    if exact.chars().count() <= 9 {
        return exact;
    }
    let fixed = format!("{value:.4}");
    let trimmed = fixed.trim_end_matches('0').trim_end_matches('.');
    let approx = trimmed.parse::<f64>().unwrap_or(f64::NAN);
    let collapsed = (approx == 0. && value != 0.) || (approx.abs() == 180. && value.abs() != 180.);
    if !approx.is_finite() || collapsed {
        return if value.abs() < 1e-3 {
            format!("{value:e}")
        } else {
            exact
        };
    }
    format!("{trimmed}…")
}
