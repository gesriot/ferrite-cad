// SPDX-License-Identifier: MIT
//! Dependent sketch geometry. The seed alone participates in the solve.
//! Expand in the solved plane, preserving the seed and row/column identity.
use crate::{
    Expression, Point2, Sketch, SketchConstraint, SketchConstraintRule as Rule, SketchCurve,
    SketchGeometry as G,
};
use ferritecad_types::{CadError, CanonicalHasher, Result, StableEntityId as Id};
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, collections::BTreeMap, f64::consts::TAU};

/// Transient output. Keep the fitted splines so clamped endpoints follow
/// even neighbours outside the pattern.
#[derive(Debug, Default)]
pub struct PatternCopies {
    pub curves: Vec<SketchCurve>,
    pub splines: BTreeMap<Id, crate::CubicSpline>,
}
impl std::ops::Deref for ExpandedSketch<'_> {
    type Target = Sketch;
    fn deref(&self) -> &Sketch {
        &self.drawing
    }
}

#[derive(Debug)]
pub struct ExpandedSketch<'a> {
    drawing: Cow<'a, Sketch>,
    pub splines: BTreeMap<Id, crate::CubicSpline>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "layout", rename_all = "snake_case", deny_unknown_fields)]
pub enum SketchPattern {
    Rectangular {
        sources: Vec<Id>,
        columns: Expression,
        rows: Expression,
        x_step: Expression,
        y_step: Expression,
    },
    Circular {
        sources: Vec<Id>,
        center: Point2,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        center_point: Option<crate::SketchPointRef>,
        count: Expression,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<Expression>,
    },
    BoltCircle {
        center: Point2,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        center_point: Option<crate::SketchPointRef>,
        diameter: Expression,
        count: Expression,
    },
}

impl SketchPattern {
    pub fn center_point(&self) -> Option<crate::SketchPointRef> {
        match self {
            Self::Circular { center_point, .. } | Self::BoltCircle { center_point, .. } => {
                *center_point
            }
            Self::Rectangular { .. } => None,
        }
    }

    pub fn sources(&self) -> &[Id] {
        match self {
            Self::Circular { sources, .. } | Self::Rectangular { sources, .. } => sources,
            Self::BoltCircle { .. } => &[],
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Rectangular { columns, rows, .. } => format!(
                "Rectangular pattern · {} × {}",
                columns.value(),
                rows.value()
            ),
            Self::Circular { count, .. } => format!("Circular pattern · {}", count.value()),
            Self::BoltCircle { count, .. } => format!("Bolt circle · {} points", count.value()),
        }
    }

    pub fn validate(&self) -> Result<()> {
        self.placements().map(drop)
    }

    fn placements(&self) -> Result<usize> {
        fn count(n: &Expression) -> Result<usize> {
            if !(1.0..=1000.).contains(&n.value()) || n.value().fract() != 0. {
                return Err(CadError::input(
                    "pattern counts must be whole numbers from 1 to 1000",
                ));
            }
            Ok(n.value() as usize)
        }
        let sources = self.sources();
        if !matches!(self, Self::BoltCircle { .. })
            && (sources.is_empty()
                || sources
                    .iter()
                    .collect::<std::collections::BTreeSet<_>>()
                    .len()
                    != sources.len())
        {
            return Err(CadError::input(
                "choose one or more distinct pattern sources",
            ));
        }
        let total = match self {
            Self::Rectangular {
                columns,
                rows,
                x_step,
                y_step,
                ..
            } => {
                if [x_step, y_step]
                    .iter()
                    .any(|e| !e.value().is_finite() || e.value() == 0.)
                {
                    return Err(CadError::input("pattern steps must be finite and nonzero"));
                }
                count(columns)? * count(rows)?
            }
            Self::Circular {
                count: n,
                step,
                center,
                ..
            } => {
                Point2::new(center.x, center.y)?;
                if let Some(step) = step
                    && (!step.value().is_finite()
                        || step.value() == 0.
                        || step.value().abs() * (n.value() - 1.) >= TAU)
                {
                    return Err(CadError::input(
                        "use a nonzero step and keep the last copy within one turn",
                    ));
                }
                count(n)?
            }
            Self::BoltCircle {
                count: n,
                diameter,
                center,
                ..
            } => {
                Point2::new(center.x, center.y)?;
                if !diameter.value().is_finite() || diameter.value() <= 0. {
                    return Err(CadError::input("bolt circle diameter must be positive"));
                }
                count(n)?
            }
        };
        if !(2..=1000).contains(&total) {
            return Err(CadError::input(
                "a sketch pattern needs 2 to 1000 placements including the original",
            ));
        }
        Ok(total)
    }

    fn copies(
        &self,
        rule: Id,
        curves: &std::collections::BTreeMap<Id, &SketchCurve>,
        out: &mut PatternCopies,
        fits: &BTreeMap<Id, crate::CubicSpline>,
        remaining: &mut usize,
    ) -> Result<()> {
        let n = self.placements()?;
        // Resolve against the supplied drawing on each expansion, including
        // a solved drag preview. Never substitute stale numeric coordinates.
        let linked = if let Some(point) = self.center_point() {
            use crate::SketchPointSelector as S;
            Some(
                match (curves.get(&point.curve).map(|c| &c.geometry), point.at) {
                    (Some(G::Point { at } | G::Text { at, .. }), S::At) => *at,
                    (Some(G::Circle { center, .. } | G::Ellipse { center, .. }), S::Center) => {
                        *center
                    }
                    (Some(G::Line { start, .. }), S::Start) => *start,
                    (Some(G::Line { end, .. }), S::End) => *end,
                    _ => {
                        return Err(CadError::input(
                            "Choose a sketch point, line end or circle center for the pattern.",
                        ));
                    }
                },
            )
        } else {
            None
        };
        let seeds = self
            .sources()
            .iter()
            .map(|id| {
                curves
                    .get(id)
                    .copied()
                    .ok_or_else(|| CadError::input("a sketch pattern source is missing"))
            })
            .collect::<Result<Vec<_>>>()?;
        let size = seeds
            .iter()
            .map(|seed| match &seed.geometry {
                G::Spline { points, .. } => 1 + points.len(),
                _ => 1,
            })
            .sum::<usize>();
        let instances = if seeds.is_empty() {
            n
        } else {
            (n - 1).saturating_mul(size)
        };
        *remaining = remaining.checked_sub(instances).ok_or_else(|| {
            CadError::input("a sketch can generate at most 100000 curves and spline points")
        })?;
        let mut place =
            |col: usize, row: usize, angle: f64, offset: Point2, center: Point2| -> Result<()> {
                let (sin, cos) = angle.sin_cos();
                let transform = |p: Point2| {
                    let (x, y) = (p.x - center.x, p.y - center.y);
                    Point2::new(
                        center.x + x * cos - y * sin + offset.x,
                        center.y + x * sin + y * cos + offset.y,
                    )
                };
                for &c in &seeds {
                    let mut copy = c.clone();
                    copy.id = derived(rule, c.id, col, row)?;
                    copy.projection = None;
                    match &mut copy.geometry {
                        G::Point { at } => *at = transform(*at)?,
                        G::Bezier { poles } => {
                            for p in poles {
                                *p = transform(*p)?;
                            }
                        }
                        G::Text { at, text } => {
                            *at = transform(*at)?;
                            text.angle = Expression::constant(text.angle.value() + angle)?;
                        }
                        G::Line { start, end } => {
                            *start = transform(*start)?;
                            *end = transform(*end)?;
                        }
                        G::Ellipse {
                            center,
                            angle: rotation,
                            ..
                        } => {
                            *center = transform(*center)?;
                            *rotation += angle;
                        }
                        G::Circle { center, .. } => *center = transform(*center)?,
                        G::Arc {
                            center,
                            start_angle,
                            end_angle,
                            ..
                        } => {
                            *center = transform(*center)?;
                            *start_angle += angle;
                            *end_angle += angle;
                        }
                        G::Spline { points, .. } => {
                            if let Some(mut fit) = fits.get(&c.id).cloned() {
                                for p in fit.poles.iter_mut().chain(fit.spans.iter_mut().flatten())
                                {
                                    *p = transform(*p)?;
                                }
                                out.splines.insert(copy.id, fit);
                            }
                            for p in points {
                                p.id = derived(rule, p.id, col, row)?;
                                p.at = transform(p.at)?;
                            }
                        }
                    }
                    copy.geometry.validate()?;
                    out.curves.push(copy);
                }
                Ok(())
            };
        let zero = Point2::new(0., 0.)?;
        match self {
            Self::Rectangular {
                columns,
                rows,
                x_step,
                y_step,
                ..
            } => {
                for row in 0..rows.value() as usize {
                    for col in 0..columns.value() as usize {
                        if row != 0 || col != 0 {
                            place(
                                col,
                                row,
                                0.,
                                Point2::new(
                                    col as f64 * x_step.value(),
                                    row as f64 * y_step.value(),
                                )?,
                                zero,
                            )?;
                        }
                    }
                }
            }
            Self::Circular {
                center,
                count,
                step,
                ..
            } => {
                let angle = step.as_ref().map_or(TAU / count.value(), Expression::value);
                for i in 1..count.value() as usize {
                    place(i, 0, i as f64 * angle, zero, linked.unwrap_or(*center))?;
                }
            }
            Self::BoltCircle {
                center,
                diameter,
                count,
                ..
            } => {
                let center = linked.unwrap_or(*center);
                let r = diameter.value() * 0.5;
                for i in 0..count.value() as usize {
                    let (sin, cos) = (TAU * i as f64 / count.value()).sin_cos();
                    out.curves.push(SketchCurve {
                        id: derived(rule, rule, i, 0)?,
                        construction: false,
                        projection: None,
                        geometry: G::Point {
                            at: Point2::new(center.x + r * cos, center.y + r * sin)?,
                        },
                    });
                }
            }
        }
        Ok(())
    }
}

// Use the rule's UUIDv7 timestamp with a deterministic random field.
// Neither the coordinates nor the current size of the array enter the key.
fn derived(rule: Id, source: Id, column: usize, row: usize) -> Result<Id> {
    let mut h = CanonicalHasher::new("sketch.pattern.instance");
    h.bytes(&rule.to_bytes())
        .bytes(&source.to_bytes())
        .u64(column as u64)
        .u64(row as u64);
    let mut bytes = rule.to_bytes();
    bytes[6..].copy_from_slice(&h.finish().as_bytes()[..10]);
    bytes[6] = (bytes[6] & 15) | 0x70;
    bytes[8] = (bytes[8] & 63) | 0x80;
    Id::from_bytes(bytes)
}

impl Sketch {
    /// Generate dependent strokes after solving the defining curves.
    pub fn pattern_copies(
        curves: &[SketchCurve],
        rules: &[SketchConstraint],
    ) -> Result<Vec<SketchCurve>> {
        Ok(Self::generate(curves, rules, &BTreeMap::new())?.curves)
    }

    pub fn pattern_geometry(
        curves: &[SketchCurve],
        rules: &[SketchConstraint],
    ) -> Result<PatternCopies> {
        let mut fits = BTreeMap::new();
        for c in rules {
            if let Rule::Pattern { pattern } = &c.rule {
                for id in pattern.sources() {
                    if let Some(seed) = curves.iter().find(|curve| curve.id == *id)
                        && matches!(seed.geometry, G::Spline { .. })
                        && !fits.contains_key(id)
                    {
                        fits.insert(
                            *id,
                            seed.fit_spline(
                                curves,
                                rules,
                                ferritecad_types::Tolerance::DEFAULT_LINEAR,
                            )?,
                        );
                    }
                }
            }
        }
        Self::generate(curves, rules, &fits)
    }

    fn generate(
        curves: &[SketchCurve],
        rules: &[SketchConstraint],
        fits: &BTreeMap<Id, crate::CubicSpline>,
    ) -> Result<PatternCopies> {
        let mut copies = PatternCopies::default();
        if !rules.iter().any(|c| matches!(c.rule, Rule::Pattern { .. })) {
            return Ok(copies);
        }
        let seeds = curves.iter().map(|c| (c.id, c)).collect();
        let mut remaining = 100_000;
        for c in rules {
            if let Rule::Pattern { pattern } = &c.rule {
                pattern.copies(c.id, &seeds, &mut copies, fits, &mut remaining)?;
            }
        }
        let mut ids = std::collections::BTreeSet::new();
        for curve in curves.iter().chain(&copies.curves) {
            if !ids.insert(curve.id)
                || matches!(&curve.geometry,
                G::Spline {points,..} if points.iter().any(|p| !ids.insert(p.id)))
            {
                return Err(CadError::input("a sketch pattern repeats an existing ID"));
            }
        }
        Ok(copies)
    }

    pub fn expanded(&self) -> Result<ExpandedSketch<'_>> {
        let copies = Self::pattern_geometry(&self.curves, &self.constraints)?;
        let mut drawing = Cow::Borrowed(self);
        if !copies.curves.is_empty() {
            drawing.to_mut().curves.extend(copies.curves);
        }
        Ok(ExpandedSketch {
            drawing,
            splines: copies.splines,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn n(value: f64) -> Expression {
        Expression::constant(value).expect("finite value")
    }
    fn curve(geometry: G) -> SketchCurve {
        SketchCurve {
            id: Id::new(),
            construction: false,
            projection: None,
            geometry,
        }
    }
    fn copies(curves: &[SketchCurve], id: Id, pattern: SketchPattern) -> Result<Vec<SketchCurve>> {
        Sketch::pattern_copies(
            curves,
            &[SketchConstraint {
                id,
                rule: Rule::Pattern { pattern },
            }],
        )
    }

    #[test]
    fn rectangular_sketch_pattern_follows_the_seed_and_preserves_rows() -> Result<()> {
        let id = Id::new();
        let mut seed = curve(G::Point {
            at: Point2::new(1., 2.)?,
        });
        let source = seed.id;
        let grid = |columns| SketchPattern::Rectangular {
            sources: vec![source],
            columns: n(columns),
            rows: n(3.),
            x_step: n(25.4),
            y_step: n(-7.),
        };
        let first = copies(&[seed.clone()], id, grid(4.))?;
        assert_eq!(first.len(), 11);
        assert_eq!(
            first[0].geometry,
            G::Point {
                at: Point2::new(26.4, 2.)?
            }
        );
        assert_eq!(
            first[3].geometry,
            G::Point {
                at: Point2::new(1., -5.)?
            }
        );
        seed.geometry = G::Point {
            at: Point2::new(3., 4.)?,
        };
        let moved = copies(&[seed.clone()], id, grid(5.))?;
        assert_eq!(first[3].id, moved[4].id);
        assert_eq!(
            moved[4].geometry,
            G::Point {
                at: Point2::new(3., -3.)?
            }
        );
        assert!(copies(&[seed.clone()], id, grid(1.5)).is_err());
        assert!(copies(&[seed], id, grid(400.)).is_err());
        assert!(copies(&[], id, grid(4.)).is_err());
        Ok(())
    }

    #[test]
    fn circular_sketch_pattern_rotates_arcs_and_construction_lines_about_its_center() -> Result<()>
    {
        let center = Point2::new(3., 7.)?;
        let at = Point2::new(5., 7.)?;
        let mut line = curve(G::Line {
            start: center,
            end: at,
        });
        line.construction = true;
        let arc = curve(G::Arc {
            center: at,
            radius: 1.,
            start_angle: 0.,
            end_angle: 1.,
        });
        let pattern = |step| SketchPattern::Circular {
            center_point: None,
            sources: vec![line.id, arc.id],
            center,
            count: n(4.),
            step,
        };
        let id = Id::new();
        let seeds = [line.clone(), arc.clone()];
        let full = copies(&seeds, id, pattern(None))?;
        assert_eq!(full.len(), 6);
        assert!(full[0].construction);
        assert_eq!(
            full[0].geometry,
            G::Line {
                start: center,
                end: Point2::new(3., 9.)?
            }
        );
        let G::Arc {
            center: at,
            start_angle,
            end_angle,
            ..
        } = full[1].geometry
        else {
            return Err(CadError::input("expected an arc"));
        };
        assert_eq!(at, Point2::new(3., 9.)?);
        assert_eq!(start_angle, TAU / 4.);
        assert_eq!(end_angle, 1. + TAU / 4.);
        let reverse = copies(&seeds, id, pattern(Some(n(-TAU / 4.))))?;
        assert_eq!(reverse[1].id, full[1].id);
        assert_eq!(
            reverse[0].geometry,
            G::Line {
                start: center,
                end: Point2::new(3., 5.)?
            }
        );
        assert!(copies(&seeds, id, pattern(Some(n(TAU / 3.)))).is_err());
        Ok(())
    }

    #[test]
    fn sketch_pattern_preserves_spline_clamping_from_an_unselected_line() -> Result<()> {
        use crate::{
            SketchPointRef as Ref, SketchPointSelector as At, SketchTangency, SplinePoint,
        };
        let first = Id::new();
        let line = curve(G::Line {
            start: Point2::new(-1., 0.)?,
            end: Point2::ORIGIN,
        });
        let spline = curve(G::Spline {
            closed: false,
            points: vec![
                SplinePoint {
                    id: first,
                    at: Point2::ORIGIN,
                },
                SplinePoint {
                    id: Id::new(),
                    at: Point2::new(1., 2.)?,
                },
                SplinePoint {
                    id: Id::new(),
                    at: Point2::new(4., 1.)?,
                },
            ],
        });
        let rules = [
            SketchConstraint {
                id: Id::new(),
                rule: Rule::Tangent(SketchTangency::SplineEnd {
                    spline: Ref::new(spline.id, At::SplinePoint(first)),
                    neighbour: Ref::new(line.id, At::End),
                }),
            },
            SketchConstraint {
                id: Id::new(),
                rule: Rule::Pattern {
                    pattern: SketchPattern::Circular {
                        center_point: None,
                        sources: vec![spline.id],
                        center: Point2::ORIGIN,
                        count: n(2.),
                        step: Some(n(TAU / 4.)),
                    },
                },
            },
        ];
        let copies = Sketch::pattern_geometry(&[line, spline], &rules)?;
        let fit = &copies.splines[&copies.curves[0].id];
        assert!(fit.spans[0][1].x.abs() < 1e-10);
        assert!(fit.spans[0][1].y > 0.);
        Ok(())
    }

    #[test]
    fn pattern_center_tracks_solved_geometry_without_changing_instance_ids() -> Result<()> {
        use crate::{SketchPointRef as P, SketchPointSelector as S};
        let seed = curve(G::Point {
            at: Point2::new(4., 0.)?,
        });
        let mut pivot = curve(G::Point { at: Point2::ORIGIN });
        let id = Id::new();
        let bolts = SketchPattern::BoltCircle {
            center: Point2::ORIGIN,
            center_point: Some(P::new(pivot.id, S::At)),
            count: n(4.),
            diameter: n(8.),
        };
        let original = copies(&[pivot.clone()], id, bolts.clone())?;
        pivot.geometry = G::Point {
            at: Point2::new(5., 7.)?,
        };
        let moved = copies(&[pivot.clone()], id, bolts.clone())?;
        assert_eq!(original[0].id, moved[0].id);
        assert_eq!(
            moved[0].geometry,
            G::Point {
                at: Point2::new(9., 7.)?
            }
        );
        assert!(copies(&[], id, bolts).is_err());
        pivot.geometry = G::Circle {
            center: Point2::new(5., 7.)?,
            radius: 1.,
        };
        let array = SketchPattern::Circular {
            center: Point2::ORIGIN,
            center_point: Some(P::new(pivot.id, S::Center)),
            sources: vec![seed.id],
            count: n(2.),
            step: None,
        };
        let instances = copies(&[pivot, seed], id, array)?;
        assert!(
            matches!(instances[0].geometry,G::Point{at} if (at.x-6.).abs()<1e-10 && (at.y-14.).abs()<1e-10)
        );
        Ok(())
    }

    #[test]
    fn numeric_pattern_centers_round_trip_the_original_cbor_bytes() {
        #[derive(Serialize)]
        #[serde(tag = "layout", rename_all = "snake_case")]
        enum Legacy {
            Circular {
                sources: Vec<Id>,
                center: Point2,
                count: Expression,
                step: Expression,
            },
            BoltCircle {
                center: Point2,
                diameter: Expression,
                count: Expression,
            },
        }
        let center = Point2::new(4., 8.).expect("center");
        for old in [
            Legacy::BoltCircle {
                center,
                diameter: n(8.),
                count: n(6.),
            },
            Legacy::Circular {
                sources: vec![Id::new()],
                center,
                count: n(2.),
                step: n(1.),
            },
        ] {
            let mut original = vec![];
            ciborium::into_writer(&old, &mut original).expect("old");
            let rule: SketchPattern = ciborium::from_reader(original.as_slice()).expect("read");
            assert!(rule.center_point().is_none());
            let mut written = vec![];
            ciborium::into_writer(&rule, &mut written).expect("new");
            assert_eq!(original, written);
        }
    }
}
