// SPDX-License-Identifier: MIT
//! Text at the window boundary. The model stores lengths in mm and angles in radians.
use crate::sketch_facts::Source;
use ferritecad_document::{
    EditChange, Expression, ExpressionSlot, ObjectPayload, ParameterValues, SketchUnits,
};
use ferritecad_types::{CadError, Dimension, ObjectId, Quantity, Result, Unit};
use std::sync::Arc;

#[derive(Clone, Debug, Default)]
pub(crate) struct Inputs {
    pub units: SketchUnits,
    parameters: Arc<ParameterValues>,
}

impl Source {
    pub(crate) fn inputs(&self) -> Inputs {
        let mut parameters = ParameterValues::default();
        for object in &self.objects {
            if let ObjectPayload::Parameter(p) = &object.payload {
                parameters.bind(p).expect("stored finite parameter");
            }
        }
        Inputs {
            units: self.sketch_units,
            parameters: Arc::new(parameters),
        }
    }
}

pub(crate) fn unit(units: SketchUnits, dim: Dimension) -> Unit {
    match dim {
        Dimension::Angle => units.angle_unit(),
        Dimension::Length => units.length_unit(),
        _ => Unit::Unitless,
    }
}

pub(crate) fn shown(base: f64, unit: Unit) -> String {
    ferritecad_types::display_value(base, unit).to_string()
}

pub(crate) fn text(expr: &Expression, unit: Unit) -> String {
    if expr.numeric_form_refusal().is_some() {
        expr.source.clone()
    } else {
        shown(expr.value(), unit)
    }
}

fn split_unit(input: &str) -> (&str, &str) {
    let digits = input.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '°');
    (digits, &input[digits.len()..])
}

// A trailing unit applies to the whole fraction. In the document grammar
// "1/4 in" would otherwise divide a scalar by a length.
fn literal(input: &str, default: Unit) -> Result<Option<f64>> {
    let (digits, suffix) = split_unit(input);
    if let Ok(n) = input.parse::<f64>() {
        return Ok(Some(Quantity::new(n, default)?.base_value()));
    }
    let parse = |s: &str| s.trim().parse::<f64>().ok();
    let number = if let Some((a, b)) = digits.split_once('/') {
        let (Some(a), Some(b)) = (parse(a), parse(b)) else {
            return Ok(None);
        };
        if !b.is_finite() || b == 0. {
            return Err(CadError::input("Use a finite nonzero denominator."));
        }
        a / b
    } else if let Some(n) = parse(digits) {
        n
    } else {
        return Ok(None);
    };
    let unit = if suffix.is_empty() {
        default
    } else {
        suffix.parse::<Unit>()?
    };
    if unit.dimension() != default.dimension() {
        return Err(CadError::input(format!(
            "Expected a {} ({default}), found {suffix}.",
            default.dimension()
        )));
    }
    Ok(Some(Quantity::new(number, unit)?.base_value()))
}

pub(crate) fn number(input: &str, unit: Unit) -> Result<f64> {
    literal(&input.trim().replace(',', "."), unit)?.ok_or_else(|| {
        CadError::input(format!(
            "Enter a finite number ({unit}). This field does not store formulas."
        ))
    })
}

impl Inputs {
    pub fn length(&self) -> Unit {
        self.units.length_unit()
    }
    pub fn angle(&self) -> Unit {
        self.units.angle_unit()
    }
    pub fn value(&self, input: &str, unit: Unit, saved: Option<&Expression>) -> Result<Expression> {
        let s = input.trim();
        if let Some(e) = saved
            && text(e, unit) == s
        {
            return Ok(e.clone());
        }
        let s = s.replace(',', ".");
        if let Some(x) = literal(&s, unit)? {
            if let Some(e) = saved
                && e.numeric_form_refusal().is_none()
                && e.value() == x
            {
                return Ok(e.clone());
            }
            return Expression::constant(x);
        }
        self.parameters.expression(&s, unit.dimension())
    }
}

pub(crate) fn change(
    object: ObjectId,
    slot: ExpressionSlot,
    old: &Expression,
    new: Expression,
) -> EditChange {
    if old.numeric_form_refusal().is_some() || new.numeric_form_refusal().is_some() {
        EditChange::SetExpressionText {
            object,
            slot,
            source: new.source,
        }
    } else {
        EditChange::SetExpression {
            object,
            slot,
            expression: new,
        }
    }
}

/// Keep a literal already written in the display unit visible as entered.
pub(crate) fn parameter_text(expr: &Expression, unit: Unit) -> String {
    if split_unit(expr.source.trim()).1 == unit.symbol()
        && literal(&expr.source, unit).is_ok_and(|v| v.is_some())
    {
        expr.source.clone()
    } else {
        text(expr, unit)
    }
}

/// The parameter editor sends source text, including references to newly
/// defined names. Leave graph and syntax errors to the document transaction.
pub(crate) fn source(input: &str, unit: Unit) -> String {
    let s = input.trim().replace(',', ".");
    match literal(&s, unit) {
        Ok(Some(_))
            if !s.contains('/')
                && matches!(
                    split_unit(&s).1,
                    "mm" | "cm" | "m" | "in" | "ft" | "deg" | "rad"
                ) =>
        {
            s
        }
        Ok(Some(n)) => n.to_string(),
        _ => s,
    }
}

pub(crate) fn refusal(reason: &str, _: SketchUnits) -> &str {
    reason
}

#[cfg(test)]
mod tests {
    use super::*;
    use Unit::*;
    use ferritecad_document::Document;

    #[test]
    fn typed_lengths_and_angles_are_dimension_checked() -> Result<()> {
        for (text, unit, expected) in [
            (" 0,25 ", Inch, 6.35),
            (" -1 / 4 in ", Millimeter, -6.35),
            ("1/4", Inch, 6.35),
            ("25 mm", Inch, 25.),
            ("25.4mm", Inch, 25.4),
            ("2.5e-2 m", Inch, 25.),
            ("90 deg", Radian, std::f64::consts::FRAC_PI_2),
            ("0,5 rad", Degree, 0.5),
            ("1/4 ft", Centimeter, 76.2),
        ] {
            assert_eq!(number(text, unit)?, expected, "{text}");
        }
        for input in [
            "", " ", "1e999", "1/0", "1/1e999", "1,5,0", "2 deg", "NaN", "inf", "3/4 rad",
        ] {
            assert!(number(input, Inch).is_err(), "{input}");
            assert!(
                Inputs::default().value(input, Inch, None).is_err(),
                "{input}"
            );
        }
        Ok(())
    }

    #[test]
    fn saved_fields_round_trip_sources_and_bits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        for (length, angle) in [(Inch, Degree), (Millimeter, Radian)] {
            let path = dir.path().join(length.symbol());
            let mut doc = Document::create_with(&path, length, angle)?;
            doc.write_changes(&[EditChange::AddParameter {
                object: ObjectId::new(),
                name: "wall".into(),
                dimension: Dimension::Length,
                expression: "2 mm".into(),
            }])?;
            let inputs = Source::read(&doc)?.inputs();
            let expr = inputs.value("wall * 1,5", length, None)?;
            assert_eq!(expr.source, "wall * 1.5");
            assert_eq!(expr.value(), 3.);
            assert!(inputs.value("wall", angle, None).is_err());
            assert!(number("wall", length).is_err());
            for (unit, e) in [
                (length, expr),
                (length, Expression::new("0.3333333333333333 in", 25.4 / 3.)?),
                (angle, Expression::constant(0.12345678901234568)?),
            ] {
                let got = inputs.value(&text(&e, unit), unit, Some(&e))?;
                assert_eq!(got.source, e.source);
                assert_eq!(got.value().to_bits(), e.value().to_bits());
            }
            use ferritecad_types::{Refusal, Spelling};
            let name = "Plate 25 mm";
            let failure = CadError::invalid(
                Refusal::new("")
                    .object(ObjectId::new(), Some(name))
                    .then(": offsets ")
                    .mm(-6.35)
                    .then(" to ")
                    .mm(2.54)
                    .then(", less than ")
                    .number(90., Spelling::Degrees),
            );
            let (expected, dim) = if length == Inch {
                (
                    "invalid input: Plate 25 mm: offsets -0.25 in to 0.1 in, less than 90 degrees",
                    " (in)",
                )
            } else {
                (
                    "invalid input: Plate 25 mm: offsets -6.35 mm to 2.54 mm, less than 1.5707963267948966 rad",
                    " in mm",
                )
            };
            assert_eq!(inputs.units.error(&failure), expected);
            let failure =
                CadError::invalid(Refusal::new("circle radius must be positive").in_length_unit());
            assert_eq!(
                inputs.units.error(&failure),
                format!("invalid input: circle radius must be positive{dim}")
            );
        }
        Ok(())
    }
}

#[test]
fn dimensional_fields_do_not_bake_units_into_their_labels() {
    fn check(dir: &std::path::Path) {
        for entry in std::fs::read_dir(dir).expect("window sources") {
            let path = entry.expect("entry").path();
            let name = path
                .file_stem()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if name.contains("test") || name == "quantity" {
                continue;
            }
            if path.is_dir() {
                check(&path);
                continue;
            }
            if path.extension().is_none_or(|s| s != "rs") {
                continue;
            }
            let src = std::fs::read_to_string(&path).expect("source");
            let mut in_tests = false;
            for (i, line) in src.lines().enumerate() {
                if line.contains("mod tests {") {
                    in_tests = true;
                }
                if in_tests && line == "}" {
                    in_tests = false;
                }
                if in_tests || line.trim_start().starts_with("//") {
                    continue;
                }
                // The sample plate in New has no existing document.
                if line.contains("pub const LENGTH_UNIT:") {
                    continue;
                }
                for literal in line.split('"').skip(1).step_by(2) {
                    for marker in [
                        "(mm)",
                        "(deg)",
                        "(rad)",
                        "(°)",
                        "in mm",
                        "in degrees",
                        "in radians",
                    ] {
                        assert!(
                            !literal.contains(marker),
                            "{}:{} fixed unit in {line}",
                            path.display(),
                            i + 1
                        );
                    }
                    assert!(
                        !matches!(literal, "mm" | "deg" | "rad"),
                        "{}:{} fixed unit in {line}",
                        path.display(),
                        i + 1
                    );
                }
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    check(&root.join("src"));
    check(&root.join("../ferritecad-ui/src"));
}

#[cfg(test)]
mod forms;
