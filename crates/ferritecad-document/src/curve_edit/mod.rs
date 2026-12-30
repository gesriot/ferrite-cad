// SPDX-License-Identifier: MIT
//! Trim and extend operate on the solved drawing. A curve released from
//! a removed rule starts from its last visible geometry.
mod corners;
mod cuts;
mod geometry;
mod mirror;
mod offset;
mod transfer;
pub(crate) use offset::OffsetTargets;
pub use offset::{OffsetChain, OffsetSide};

use crate::{EditChange, Sketch, SketchGeometry as Geometry, SketchLabels, SketchUnits};
use ferritecad_types::{CadError, Result, StableEntityId};
use geometry::{Path, distance};

/// Endpoint identities already tied together, including through third
/// curves. Equal coordinates alone do not imply a persistent joint.
#[derive(Default)]
struct Joints(std::collections::BTreeMap<crate::SketchPointRef, crate::SketchPointRef>);
impl Joints {
    fn group(&self, mut p: crate::SketchPointRef) -> crate::SketchPointRef {
        while let Some(&parent) = self.0.get(&p) {
            p = parent;
        }
        p
    }
    fn join(&mut self, a: crate::SketchPointRef, b: crate::SketchPointRef) -> bool {
        let (u, v) = (self.group(a), self.group(b));
        if u == v {
            return false;
        }
        self.0.insert(u, v);
        true
    }
}

/// Identity for follow-up edits and the label shown at the time of the edit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurveEditItem {
    pub id: StableEntityId,
    pub label: String,
}

/// One edit (the first input curve identifies an offset chain), including the change in freedom of the whole sketch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CurveEditReport {
    pub sketch_id: ferritecad_types::ObjectId,
    pub sketch_name: String,
    pub curve_id: StableEntityId,
    pub curve_label: String,
    /// Labels from the drawing before the edit.
    pub removed_constraints: Vec<CurveEditItem>,
    /// Labels in the resulting drawing, including any new pieces.
    pub written_curves: Vec<CurveEditItem>,
    pub degrees_of_freedom_before: usize,
    pub degrees_of_freedom_after: usize,
}

// With no rules, every independent coordinate is free and no native solve runs.
fn solved_drawing(sketch: &Sketch, solved: Option<(Sketch, usize)>) -> Result<(Sketch, usize)> {
    if let Some(result) = solved {
        return Ok(result);
    }
    if sketch.has_driving_constraints() {
        return Err(CadError::unsupported(
            "curve edits require a sketch solver for constrained geometry",
        ));
    }
    let free = sketch
        .curves
        .iter()
        .filter(|curve| curve.projection.is_none())
        .map(|curve| match curve.geometry {
            Geometry::Text { .. } | Geometry::Point { .. } => 2,
            Geometry::Line { .. } | Geometry::Bezier { .. } => 4,
            Geometry::Ellipse { trim, .. } => {
                if trim.is_some() {
                    7
                } else {
                    5
                }
            }
            Geometry::Circle { .. } => 3,
            Geometry::Spline { ref points, .. } => points.len() * 2,
            Geometry::Arc { .. } => 5,
        })
        .sum();
    Ok((sketch.clone(), free))
}

impl Geometry {
    /// Project a pointer onto a finite sketch curve and identify the nearer end
    /// by travel along the stored direction. A circle has no end to extend.
    pub fn curve_pick(
        &self,
        point: crate::Point2,
        eps: f64,
    ) -> Option<(crate::Point2, Option<crate::SketchPointSelector>)> {
        use crate::SketchPointSelector::{End, Start};
        let path = Path::new(self, eps)?;
        let t = path.nearest(point);
        let end = if t < path.length / 2. { Start } else { End };
        Some((path.point(t), (!path.closed).then_some(end)))
    }
}

impl EditChange {
    fn subject(&self) -> Result<(StableEntityId, &'static str)> {
        match self {
            Self::FilletCorner { a, .. } => Ok((a.curve, "fillet")),
            Self::ChamferCorner { a, .. } => Ok((a.curve, "chamfer")),
            Self::TrimCurve { curve, .. } => Ok((*curve, "trim")),
            Self::ExtendCurve { curve, .. } => Ok((*curve, "extend")),
            _ => Err(CadError::input("choose Trim or Extend")),
        }
    }

    fn cut(
        &self,
        curves: &[crate::SketchCurve],
        constraints: &[crate::SketchConstraint],
        curve: &crate::SketchCurve,
        eps: f64,
    ) -> Result<cuts::Cut> {
        if curve.projection.is_some() {
            return Err(CadError::input(
                "Detach the projection before trimming or extending it",
            ));
        }
        let refusal = || {
            CadError::unsupported(
                "Trim and Extend cannot use a spline as a curve or cutting boundary",
            )
        };
        if matches!(curve.geometry, Geometry::Spline { .. }) {
            return Err(refusal());
        }
        let path = Path::new(&curve.geometry, eps)
            .ok_or_else(|| CadError::input("choose a nondegenerate line, circle or arc"))?;
        let hits = cuts::hits(curves, curve.id, path, eps);
        let cut = match *self {
            Self::TrimCurve { point, .. } => cuts::trim(curve, path, point, hits, eps),
            Self::ExtendCurve { end, .. } => cuts::extend(curve, path, end, hits, eps),
            _ => unreachable!("checked curve edit"),
        };
        // A spline outside the edited interval is irrelevant. Never skip
        // one that could change the nearest boundary of that interval.
        for other in curves {
            if let Geometry::Spline { .. } = &other.geometry {
                let spline = other.fit_spline(curves, constraints, eps)?;
                let changed = cut.as_ref().ok().and_then(|c| Path::new(&c.highlight, eps));
                let support = changed.unwrap_or(path);
                let extend = changed.is_none() && matches!(self, Self::ExtendCurve { .. });
                if spline
                    .spans
                    .into_iter()
                    .any(|span| support.may_meet(span, extend, eps, 40))
                {
                    return Err(refusal());
                }
            }
        }
        cut
    }

    /// Portion removed or added by this edit in the already solved drawing.
    /// No constraints are changed and no solver runs during a hover.
    pub fn curve_highlight(
        &self,
        curves: &[crate::SketchCurve],
        constraints: &[crate::SketchConstraint],
        eps: f64,
    ) -> Result<Geometry> {
        let (id, _) = self.subject()?;
        let curve = curves
            .iter()
            .find(|c| c.id == id)
            .ok_or_else(|| CadError::input("choose a curve in this drawing"))?;
        Ok(self.cut(curves, constraints, curve, eps)?.highlight)
    }

    /// Apply a curve edit to stored coordinates, transferring constraints
    /// and checking the resulting solve against the intended drawing.
    pub fn edit_curve(
        &self,
        sketch: &Sketch,
        sketch_name: &str,
        units: SketchUnits,
        eps: f64,
        solver_available: bool,
        mut solve: impl FnMut(&Sketch) -> Result<Option<(Sketch, usize)>>,
    ) -> Result<(Sketch, CurveEditReport)> {
        let (id, action) = match self {
            Self::MirrorCurves { curves, .. } => (
                *curves
                    .first()
                    .ok_or_else(|| CadError::input("select curves to mirror"))?,
                "mirror",
            ),
            Self::OffsetCurves { curves, .. } => (
                *curves
                    .first()
                    .ok_or_else(|| CadError::input("select a chain to offset"))?,
                "offset",
            ),
            _ => self.subject()?,
        };
        sketch.validate()?;
        let before = SketchLabels::new(sketch, units);
        let curve_label = before.curve(id).to_owned();
        let index = sketch
            .curves
            .iter()
            .position(|c| c.id == id)
            .ok_or_else(|| CadError::input(format!("cannot {action} a {curve_label}")))?;
        let (mut drawing, degrees_of_freedom_before) = solved_drawing(sketch, solve(sketch)?)?;
        let mut edited = sketch.clone();
        let mut written = Vec::new();
        let removed_constraints = if let Self::MirrorCurves { curves, axis, .. } = self {
            let start = edited.curves.len();
            mirror::append(
                &mut edited,
                &drawing,
                curves,
                *axis,
                eps,
                solver_available.then_some(degrees_of_freedom_before),
                &mut solve,
            )?;
            written.extend(edited.curves[start..].iter().map(|c| c.id));
            drawing.curves.extend_from_slice(&edited.curves[start..]);
            Vec::new()
        } else if matches!(self, Self::FilletCorner { .. } | Self::ChamferCorner { .. }) {
            corners::apply(
                self,
                &mut edited,
                &mut drawing,
                &mut written,
                eps,
                units,
                solver_available,
            )?
        } else if let Self::OffsetCurves {
            curves,
            distance,
            side,
            keep_distance,
            ..
        } = self
        {
            let chain = OffsetChain::selected(&drawing.curves, curves, eps)?;
            let start = edited.curves.len();
            chain.append(
                &mut edited,
                &before,
                *distance,
                *side,
                keep_distance.as_deref(),
            )?;
            written.extend(edited.curves[start..].iter().map(|c| c.id));
            drawing.curves.extend_from_slice(&edited.curves[start..]);
            Vec::new()
        } else {
            let pieces = self
                .cut(
                    &drawing.curves,
                    &drawing.constraints,
                    &drawing.curves[index],
                    eps,
                )?
                .pieces;
            let (removed_constraints, released) =
                transfer::transfer(&mut edited, &drawing, id, &pieces, eps);
            // Do this before splicing. Only the subject can change identity or
            // ordering, and its replacement pieces already use solved geometry.
            for (saved, shown) in edited.curves.iter_mut().zip(&drawing.curves) {
                if saved.id == id {
                    written.extend(pieces.iter().map(|p| p.curve.id));
                } else if released.contains(&saved.id) {
                    saved.geometry.clone_from(&shown.geometry);
                    written.push(saved.id);
                }
            }
            edited
                .curves
                .splice(index..=index, pieces.iter().map(|p| p.curve.clone()));
            drawing
                .curves
                .splice(index..=index, pieces.into_iter().map(|p| p.curve));
            removed_constraints
        };
        edited.validate()?;
        let after = SketchLabels::from_parts(&edited.curves, &[], units);
        let (actual, degrees_of_freedom_after) = solved_drawing(&edited, solve(&edited)?)?;
        for (expected, found) in drawing.curves.iter().zip(&actual.curves) {
            if !matches_geometry(&expected.geometry, &found.geometry, eps) {
                return Err(CadError::input(format!(
                    "the edit would move {} when solved",
                    after.curve(expected.id)
                )));
            }
        }
        let removed_constraints = removed_constraints
            .into_iter()
            .map(|id| CurveEditItem {
                id,
                label: before.constraint(id).to_owned(),
            })
            .collect();
        let written_curves = written
            .into_iter()
            .map(|id| CurveEditItem {
                id,
                label: after.curve(id).to_owned(),
            })
            .collect();
        Ok((
            edited,
            CurveEditReport {
                sketch_id: self.object(),
                sketch_name: sketch_name.to_owned(),
                curve_id: id,
                curve_label,
                removed_constraints,
                written_curves,
                degrees_of_freedom_before,
                degrees_of_freedom_after,
            },
        ))
    }
}

// Endpoints alone cannot distinguish complementary arcs. Check the middle
// of the sweep too, allowing either angle to wrap at the seam.
fn matches_geometry(a: &Geometry, b: &Geometry, eps: f64) -> bool {
    use Geometry::*;
    match (a, b) {
        (
            Spline {
                points: p,
                closed: a,
                ..
            },
            Spline {
                points: q,
                closed: b,
                ..
            },
        ) => {
            a == b
                && p.len() == q.len()
                && p.iter()
                    .zip(q)
                    .all(|(u, v)| u.id == v.id && distance(u.at, v.at) <= eps)
        }
        (Ellipse { trim: x, .. }, Ellipse { trim: y, .. }) => {
            use crate::SketchPointSelector::*;
            x.is_some() == y.is_some()
                && [Center, AxisA, AxisB, Start, End].into_iter().all(|s| {
                    a.ellipse_point(s)
                        .zip(b.ellipse_point(s))
                        .is_none_or(|(p, q)| distance(p, q) <= eps)
                })
                && x.zip(*y)
                    .is_none_or(|([a, b], [c, d])| (b - a).signum() == (d - c).signum())
        }
        (Point { at: a }, Point { at: b }) => distance(*a, *b) <= eps,
        (Line { start: a, end: b }, Line { start: c, end: d }) => {
            distance(*a, *c) <= eps && distance(*b, *d) <= eps
        }
        (
            Circle {
                center: a,
                radius: r,
            },
            Circle {
                center: b,
                radius: s,
            },
        ) => distance(*a, *b) <= eps && (r - s).abs() <= eps,
        (
            Arc {
                center: p,
                radius: r,
                ..
            },
            Arc {
                center: q,
                radius: s,
                ..
            },
        ) => {
            let (Some(u), Some(v)) = (Path::new(a, eps), Path::new(b, eps)) else {
                return a == b;
            };
            distance(*p, *q) <= eps
                && (r - s).abs() <= eps
                && [0., 0.5, 1.]
                    .into_iter()
                    .all(|t| distance(u.point(t * u.length), v.point(t * v.length)) <= eps)
        }
        _ => false,
    }
}
