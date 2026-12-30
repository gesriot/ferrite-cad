// SPDX-License-Identifier: MIT
//! Build one chain on the solved sketch. The same calculation supplies the
//! hover geometry and the curves that will be appended to the document.
use super::geometry::{Path, distance};
use crate::{
    EditChange, Expression, LineSide, Point2, RadiusSide, Sketch, SketchConstraint,
    SketchConstraintRule as Rule, SketchCurve, SketchGeometry as Geometry, SketchLabels,
    SketchPointRef as Point, SketchPointSelector as At, SketchSegmentRef, SketchTangency,
};
use ferritecad_types::{CadError, ObjectId, Result, StableEntityId as Id};
use std::collections::{BTreeSet, VecDeque};

mod seed;
pub(crate) use seed::OffsetTargets;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OffsetSide {
    Inward,
    Outward,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug)]
struct Member {
    id: Id,
    path: Path,
    reversed: bool,
    construction: bool,
}

impl Member {
    fn endpoint(self, start: bool) -> Point {
        Point::new(
            self.id,
            if start != self.reversed {
                At::Start
            } else {
                At::End
            },
        )
    }

    fn reverse(mut self) -> Self {
        self.path = self.path.reversed();
        self.reversed = !self.reversed;
        self
    }
}

#[derive(Clone, Copy, Default)]
struct Links {
    tangent_to_next: bool,
    tangent_ends: u8,
    inherits_radius: bool,
}

/// A chain follows the stored direction of the chosen curve, even when
/// other members are stored backwards or in a different order.
#[derive(Clone, Debug)]
pub struct OffsetChain {
    members: Vec<Member>,
    anchor: Id,
    closed: bool,
    eps: f64,
}

impl OffsetChain {
    /// Follow the two ends of a pick, keeping guides separate from profiles.
    pub fn connected(curves: &[SketchCurve], anchor: Id, eps: f64) -> Result<Self> {
        let seed = curves
            .iter()
            .find(|c| c.id == anchor)
            .ok_or_else(|| CadError::input("select a curve to offset"))?;
        if matches!(seed.geometry, Geometry::Spline { .. }) {
            return Err(CadError::unsupported("Offset does not support splines"));
        }
        let chain = Self::build(
            curves
                .iter()
                .filter(|c| c.construction == seed.construction),
            anchor,
            eps,
            false,
        )?;
        if !chain.closed {
            let start = chain.members[0].path;
            let end = chain.members.last().expect("anchor").path;
            for c in curves
                .iter()
                .filter(|c| c.construction == seed.construction)
            {
                if let Geometry::Spline {
                    closed: false,
                    points,
                    ..
                } = &c.geometry
                {
                    for p in [points.first(), points.last()].into_iter().flatten() {
                        if distance(p.at, start.point(0.)) <= eps
                            || distance(p.at, end.point(end.length)) <= eps
                        {
                            return Err(CadError::unsupported(
                                "Offset cannot follow a chain through a spline",
                            ));
                        }
                    }
                }
            }
        }
        Ok(chain)
    }

    pub(super) fn selected(curves: &[SketchCurve], ids: &[Id], eps: f64) -> Result<Self> {
        let selection: BTreeSet<_> = ids.iter().copied().collect();
        if selection.len() != ids.len() {
            return Err(CadError::input("select each curve only once"));
        }
        let matching = curves.iter().filter(|c| selection.contains(&c.id));
        if matching
            .clone()
            .any(|c| matches!(c.geometry, Geometry::Spline { .. }))
        {
            return Err(CadError::unsupported("Offset does not support splines"));
        }
        if matching
            .clone()
            .filter(|c| Path::new(&c.geometry, eps).is_some())
            .count()
            != ids.len()
        {
            return Err(CadError::input("select curves from this sketch"));
        }
        Self::build(matching, ids[0], eps, true)
    }

    fn build<'a>(
        curves: impl Iterator<Item = &'a SketchCurve>,
        anchor: Id,
        eps: f64,
        explicit: bool,
    ) -> Result<Self> {
        let mut pool: Vec<_> = curves
            .filter_map(|c| {
                Some(Member {
                    id: c.id,
                    path: Path::new(&c.geometry, eps)?,
                    reversed: false,
                    construction: c.construction,
                })
            })
            .collect();
        let index = pool
            .iter()
            .position(|c| c.id == anchor)
            .ok_or_else(|| CadError::input("offset needs a nondegenerate line, arc or circle"))?;
        let seed = pool.swap_remove(index);
        let mut chain = VecDeque::from([seed]);
        let mut closed = seed.path.closed;
        for front in [false, true] {
            while !closed {
                let first = chain[0].path;
                let last = chain[chain.len() - 1].path;
                let start = first.point(0.);
                let end = last.point(last.length);
                let joint = if front { start } else { end };
                let mut found = None;
                for (i, c) in pool.iter().enumerate().filter(|(_, c)| !c.path.closed) {
                    for (at_start, t) in [(true, 0.), (false, c.path.length)] {
                        if distance(c.path.point(t), joint) <= eps
                            && found.replace((i, at_start)).is_some()
                        {
                            return Err(CadError::input(
                                "offset needs a single chain without branches",
                            ));
                        }
                    }
                }
                if distance(start, end) <= eps {
                    if found.is_some() {
                        return Err(CadError::input(
                            "offset needs a single chain without branches",
                        ));
                    }
                    closed = true;
                    break;
                }
                let Some((i, at_start)) = found else { break };
                let mut next = pool.swap_remove(i);
                if at_start == front {
                    next = next.reverse();
                }
                if front {
                    chain.push_front(next);
                } else {
                    chain.push_back(next);
                }
            }
        }
        if explicit && !pool.is_empty() {
            return Err(CadError::input(
                "offset needs one connected chain or a single circle",
            ));
        }
        Ok(Self {
            members: chain.into(),
            anchor,
            closed,
            eps,
        })
    }

    pub fn curves(&self) -> impl Iterator<Item = Id> + '_ {
        self.members.iter().map(|m| m.id)
    }

    pub fn change(
        &self,
        sketch: ObjectId,
        distance: f64,
        side: OffsetSide,
        keep_distance: Option<String>,
    ) -> EditChange {
        EditChange::OffsetCurves {
            sketch,
            curves: std::iter::once(self.anchor)
                .chain(self.curves().filter(|&id| id != self.anchor))
                .collect(),
            distance,
            side,
            keep_distance,
        }
    }

    fn left_side(&self) -> OffsetSide {
        if !self.closed {
            return OffsetSide::Left;
        }
        let origin = self.members[0].path.point(0.);
        let area: f64 = self
            .members
            .iter()
            .map(|c| c.path.signed_area(origin))
            .sum();
        if area > 0. {
            OffsetSide::Inward
        } else {
            OffsetSide::Outward
        }
    }

    /// Classify the pointer against the nearest finite member, not the
    /// supporting line of the initial pick on the far side of a loop.
    pub fn side_at(&self, point: Point2) -> Option<OffsetSide> {
        let (_, left) = self
            .members
            .iter()
            .map(|m| {
                let t = m.path.nearest(point);
                (distance(point, m.path.point(t)), m.path.left(t, point))
            })
            .min_by(|a, b| {
                a.0.total_cmp(&b.0)
                    .then_with(|| b.1.abs().total_cmp(&a.1.abs()))
            })?;
        if left.abs() <= self.eps {
            return None;
        }
        Some(if left > 0. {
            self.left_side()
        } else {
            self.left_side().opposite()
        })
    }

    fn joints(&self) -> impl Iterator<Item = (usize, usize)> {
        let n = self.members.len();
        (0..if self.closed && n > 1 { n } else { n - 1 }).map(move |i| (i, (i + 1) % n))
    }

    pub fn preview(&self, amount: f64, side: OffsetSide) -> Result<Vec<Geometry>> {
        if self.members.iter().any(|m| m.path.elliptic()) {
            return Err(CadError::unsupported(
                "A constant-distance offset of an ellipse cannot be stored exactly. Draw a separate contour.",
            ));
        }
        if amount == 0. {
            return Err(CadError::input(
                "Offset needs a positive distance. For zero use Point on curve or Collinear.",
            ));
        }
        if !amount.is_finite() || amount <= self.eps {
            return Err(CadError::input(
                "enter a positive offset distance above the sketch tolerance",
            ));
        }
        let left = self.left_side();
        let shift = if side == left {
            amount
        } else if side == left.opposite() {
            -amount
        } else {
            return Err(CadError::input(if self.closed {
                "choose inward or outward for a closed offset"
            } else {
                "choose left or right for an open offset"
            }));
        };
        let paths = self
            .members
            .iter()
            .map(|m| {
                m.path
                    .shifted(shift, self.eps)
                    .ok_or_else(|| CadError::input("the offset would collapse a radius"))
            })
            .collect::<Result<Vec<_>>>()?;
        let mut limits: Vec<_> = paths.iter().map(|p| (0., p.length)).collect();
        for (i, j) in self.joints() {
            let a = paths[i];
            let b = paths[j];
            let end = a.point(a.length);
            let start = b.point(0.);
            // A tangent joint, including a straight continuation, already meets.
            if distance(end, start) <= self.eps {
                continue;
            }
            let cost = |p| distance(p, end) + distance(p, start);
            let corner = a
                .intersections(b, self.eps)
                .into_iter()
                .min_by(|&p, &q| cost(p).total_cmp(&cost(q)))
                .ok_or_else(|| CadError::input("the offset curves cannot meet at a corner"))?;
            limits[i].1 = a.near_end(corner, a.length);
            limits[j].0 = b.near_end(corner, 0.);
        }
        let result = paths
            .iter()
            .zip(limits)
            .map(|(p, (a, b))| {
                p.offset_piece(a, b, self.eps)
                    .ok_or_else(|| CadError::input("the offset would collapse or reverse a curve"))
            })
            .collect::<Result<Vec<_>>>()?;
        let finite: Vec<_> = result
            .iter()
            .map(|g| Path::new(g, self.eps).expect("validated offset"))
            .collect();
        for (i, j) in self.joints() {
            if distance(finite[i].point(finite[i].length), finite[j].point(0.)) > self.eps {
                return Err(CadError::input("the offset leaves a gap at a corner"));
            }
        }
        check_intersections(&finite, self.closed, self.eps)?;
        Ok(result)
    }

    // At a smooth joint the normal distance has zero derivative along
    // the tangent. Constrain the joint directly and let it carry the gap.
    fn links(&self, sketch: &Sketch, labels: &SketchLabels, keep: bool) -> Result<Vec<Links>> {
        let mut links = vec![Links::default(); self.members.len()];
        if !keep {
            return Ok(links);
        }
        for (i, j) in self.joints() {
            let (a, b) = (self.members[i], self.members[j]);
            let arcs = (a.path.sweep_sign().is_some(), b.path.sweep_sign().is_some());
            if arcs == (false, false) {
                continue;
            }
            let ends = (a.endpoint(false), b.endpoint(true));
            let tangent = sketch.constraints.iter().any(|c| match c.rule {
                Rule::Tangent(SketchTangency::Ends { a, b }) => ends == (a, b) || ends == (b, a),
                Rule::Tangent(SketchTangency::Curves { curve_a, curve_b }) => {
                    (a.id, b.id) == (curve_a, curve_b) || (a.id, b.id) == (curve_b, curve_a)
                }
                _ => false,
            });
            if !tangent {
                if distance(a.path.tangent(a.path.length), b.path.tangent(0.))
                    <= ferritecad_types::Tolerance::DEFAULT_ANGULAR
                {
                    return Err(CadError::input(format!(
                        "Add Tangent between {} and {} before using Keep distance.",
                        labels.curve(a.id),
                        labels.curve(b.id)
                    )));
                }
                continue;
            }
            links[i].tangent_to_next = true;
            links[i].tangent_ends += 1;
            links[j].tangent_ends += 1;
            links[j].inherits_radius = arcs == (true, true);
        }
        // A closed run of tangent arcs has no first joint.
        if links.iter().all(|l| l.inherits_radius) {
            links[0].inherits_radius = false;
        }
        Ok(links)
    }

    pub(super) fn append(
        &self,
        sketch: &mut Sketch,
        labels: &SketchLabels,
        amount: f64,
        side: OffsetSide,
        parameter: Option<&str>,
    ) -> Result<()> {
        let pieces = self.preview(amount, side)?;
        let left = side == self.left_side();
        let links = self.links(sketch, labels, parameter.is_some())?;
        let mut ids = Vec::new();
        let mut add = |rule| {
            sketch.constraints.push(SketchConstraint {
                id: Id::new(),
                rule,
            })
        };
        for ((m, geometry), link) in self.members.iter().zip(pieces).zip(&links) {
            let id = Id::new();
            ids.push(id);
            if let Some(sign) = m.path.sweep_sign() {
                add(Rule::Coincident {
                    a: Point::new(m.id, At::Center),
                    b: Point::new(id, At::Center),
                });
                if let Some(name) = parameter
                    && !link.inherits_radius
                {
                    add(Rule::RadiusDifference {
                        source: m.id,
                        copy: id,
                        side: if left == (sign > 0.) {
                            RadiusSide::Smaller
                        } else {
                            RadiusSide::Larger
                        },
                        distance: Expression::new(name, amount)?,
                    });
                }
            } else if link.tangent_ends < 2 {
                add(Rule::Parallel {
                    a: SketchSegmentRef::new(m.endpoint(true), m.endpoint(false)),
                    b: SketchSegmentRef::new(Point::new(id, At::Start), Point::new(id, At::End)),
                });
                if let Some(name) = parameter
                    && link.tangent_ends == 0
                {
                    add(Rule::PointLineDistance {
                        point: Point::new(id, At::Start),
                        line: m.id,
                        side: if left != m.reversed {
                            LineSide::Left
                        } else {
                            LineSide::Right
                        },
                        distance: Expression::new(name, amount)?,
                    });
                }
            }
            sketch.curves.push(SketchCurve {
                projection: None,
                id,
                geometry,
                construction: m.construction,
            });
        }
        for (i, j) in self.joints() {
            let a = Point::new(ids[i], At::End);
            let b = Point::new(ids[j], At::Start);
            add(if links[i].tangent_to_next {
                Rule::Tangent(SketchTangency::Ends { a, b })
            } else {
                Rule::Coincident { a, b }
            });
        }
        Ok(())
    }
}

impl OffsetSide {
    fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
            Self::Inward => Self::Outward,
            Self::Outward => Self::Inward,
        }
    }
}

// Coincident supports have no isolated intersection. Include endpoints and
// an interior sample to catch overlaps, including two identical arcs.
fn check_intersections(paths: &[Path], closed: bool, eps: f64) -> Result<()> {
    for (i, &a) in paths.iter().enumerate() {
        for (j, &b) in paths.iter().enumerate().skip(i + 1) {
            let samples = |p: Path| [p.point(0.), p.point(p.length / 2.), p.point(p.length)];
            for p in a
                .intersections(b, eps)
                .into_iter()
                .chain(samples(a))
                .chain(samples(b))
            {
                let Some(s) = a.parameter(p, eps).filter(|t| a.contains(*t)) else {
                    continue;
                };
                let Some(t) = b.parameter(p, eps).filter(|t| b.contains(*t)) else {
                    continue;
                };
                if (j == i + 1 && s == a.length && t == 0.)
                    || (closed && i == 0 && j == paths.len() - 1 && s == 0. && t == b.length)
                {
                    continue;
                }
                return Err(CadError::input(
                    "the offset would intersect or overlap itself",
                ));
            }
        }
    }
    Ok(())
}
