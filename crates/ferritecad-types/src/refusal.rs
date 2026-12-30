// SPDX-License-Identifier: MIT
//! A diagnostic travels with its quantities until a client chooses the units.
//! Display is the version 1 spelling, including historically implicit units.
use crate::{CadError, ObjectId, StableEntityId, Unit, display_value};
use std::fmt::{self, Write};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Words(String),
    Report(Refusal),
    Object(ObjectId, Option<(&'static str, String)>),
    Face(StableEntityId),
    // Use bits so that reports can compare diagnostics even for nonfinite input.
    Number { bits: u64, spelling: Spelling },
    LengthUnit,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Spelling {
    Millimeters,
    ImplicitMillimeters,
    ImplicitRadians,
    Scalar,
    Degrees,
    DegreeSign,
    // Preserve the sweep diagnostics' seven-place rounding in CLI output.
    ShortMillimeters,
    ShortDegreeSign,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal(Vec<Part>);

impl From<String> for Refusal {
    fn from(value: String) -> Self {
        Self::new(value)
    }
}

impl Refusal {
    pub fn new(words: impl Into<String>) -> Self {
        Self(vec![Part::Words(words.into())])
    }

    pub(crate) fn prefixed(mut self, words: &str) -> Self {
        self.0.insert(0, Part::Words(words.into()));
        self
    }

    pub fn then(mut self, words: impl Into<String>) -> Self {
        self.0.push(Part::Words(words.into()));
        self
    }

    /// The CLI names a feature by kind and ID. In the window its complete
    /// tree label already includes the kind when the feature has no name.
    pub fn object(mut self, id: ObjectId, feature: Option<(&'static str, &str)>) -> Self {
        self.0.push(Part::Object(
            id,
            feature.map(|(kind, label)| (kind, label.to_owned())),
        ));
        self
    }

    pub fn face(mut self, id: StableEntityId) -> Self {
        self.0.push(Part::Face(id));
        self
    }

    pub fn number(mut self, value: f64, spelling: Spelling) -> Self {
        self.0.push(Part::Number {
            bits: value.to_bits(),
            spelling,
        });
        self
    }

    pub fn mm(self, value: f64) -> Self {
        self.number(value, Spelling::Millimeters)
    }

    pub fn degrees(self, value: f64) -> Self {
        self.number(value, Spelling::DegreeSign)
    }

    pub fn in_length_unit(mut self) -> Self {
        self.0.push(Part::LengthUnit);
        self
    }

    pub fn followed_by(mut self, source: &CadError) -> Self {
        self.0.extend(source.description().0);
        self
    }

    /// A rebuild may name an input by its document label while the wire
    /// diagnostic still has to identify the producer and consumer by ID.
    pub fn in_report(mut self, wording: Self) -> Self {
        self.0.push(Part::Report(wording));
        self
    }

    pub fn report(&self) -> Option<&Self> {
        self.0.iter().find_map(|part| match part {
            Part::Report(why) => Some(why),
            _ => None,
        })
    }

    pub fn has_face(&self) -> bool {
        self.0.iter().any(|part| matches!(part, Part::Face(_)))
    }

    pub fn has_quantity(&self) -> bool {
        self.0
            .iter()
            .any(|part| matches!(part, Part::Number { .. } | Part::LengthUnit))
    }

    pub fn render(&self, length: Unit, angle: Unit) -> String {
        self.with_labels(length, angle, |_| None, |_| None)
    }

    pub fn with_labels(
        &self,
        length: Unit,
        angle: Unit,
        object: impl Fn(ObjectId) -> Option<String>,
        face: impl Fn(StableEntityId) -> Option<String>,
    ) -> String {
        let mut text = String::new();
        self.write(&mut text, Some((length, angle)), object, face)
            .expect("writing to String");
        text
    }

    fn write(
        &self,
        out: &mut impl Write,
        units: Option<(Unit, Unit)>,
        object: impl Fn(ObjectId) -> Option<String>,
        face: impl Fn(StableEntityId) -> Option<String>,
    ) -> fmt::Result {
        use Spelling::*;
        for part in &self.0 {
            match part {
                Part::Report(_) => continue,
                Part::Words(text) => out.write_str(text)?,
                Part::Object(id, Some((kind, name))) => match units {
                    Some(_) => out.write_str(name)?,
                    None => write!(out, "{kind} {id}")?,
                },
                Part::Object(id, None) => match object(*id) {
                    Some(name) => out.write_str(&name)?,
                    None => write!(out, "{id}")?,
                },
                Part::Face(id) => match face(*id) {
                    Some(name) => out.write_str(&name)?,
                    None => write!(out, "{id}")?,
                },
                Part::LengthUnit => match units {
                    Some((u, _)) if u != Unit::Millimeter => write!(out, " ({u})")?,
                    _ => out.write_str(" in mm")?,
                },
                Part::Number { bits, spelling } => {
                    let v = f64::from_bits(*bits);
                    let angular = matches!(spelling, Degrees | DegreeSign | ShortDegreeSign);
                    if let Some((length, angle)) = units {
                        if *spelling == ImplicitRadians {
                            write!(out, "{} {angle}", display_value(v, angle))?;
                            continue;
                        }
                        if angular && angle != Unit::Degree {
                            write!(out, "{} {angle}", display_value(v.to_radians(), angle))?;
                            continue;
                        }
                        if matches!(
                            spelling,
                            ImplicitMillimeters | Millimeters | ShortMillimeters
                        ) && (length != Unit::Millimeter || *spelling == ImplicitMillimeters)
                        {
                            write!(out, "{} {length}", display_value(v, length))?;
                            continue;
                        }
                    }
                    if matches!(spelling, ShortMillimeters | ShortDegreeSign) {
                        out.write_str(
                            format!("{v:.7}")
                                .trim_end_matches('0')
                                .trim_end_matches('.'),
                        )?;
                    } else {
                        write!(out, "{v}")?;
                    }
                    out.write_str(match spelling {
                        Millimeters | ShortMillimeters => " mm",
                        ImplicitMillimeters | ImplicitRadians | Scalar => "",
                        Degrees => " degrees",
                        DegreeSign | ShortDegreeSign => "°",
                    })?;
                }
            }
        }
        Ok(())
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write(f, None, |_| None, |_| None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Unit::*;

    #[test]
    fn only_quantities_follow_the_document() {
        let object = ObjectId::new();
        let face = StableEntityId::new();
        let reason = Refusal::new("In ")
            .object(object, None)
            .then(" on ")
            .face(face)
            .then(" use offsets ")
            .number(-6.35, Spelling::ImplicitMillimeters)
            .then(" to ")
            .mm(2.54)
            .then(" at ")
            .degrees(90.);
        assert_eq!(
            reason.to_string(),
            format!("In {object} on {face} use offsets -6.35 to 2.54 mm at 90°")
        );
        for (length, angle, values) in [
            (Millimeter, Degree, "-6.35 mm to 2.54 mm at 90°"),
            (Inch, Radian, "-0.25 in to 0.1 in at 1.5707963267948966 rad"),
        ] {
            let text = reason.with_labels(
                length,
                angle,
                |id| (id == object).then(|| "Plate 25 mm".into()),
                |id| (id == face).then(|| "Cut 10°".into()),
            );
            assert_eq!(
                text,
                format!("In Plate 25 mm on Cut 10° use offsets {values}")
            );
        }
    }

    #[test]
    fn nesting_preserves_precision_and_scalar_counts() {
        let cause = CadError::invalid(
            Refusal::new("pitch ")
                .mm(0.003 * 25.4)
                .then(", turns ")
                .number(2., Spelling::Scalar)
                .then(", rotation ")
                .number(std::f64::consts::FRAC_PI_2, Spelling::ImplicitRadians),
        );
        let text = Refusal::new("Helix: ")
            .followed_by(&cause)
            .render(Inch, Degree);
        assert_eq!(
            text,
            "Helix: invalid input: pitch 0.003 in, turns 2, rotation 90 deg"
        );
    }
}
