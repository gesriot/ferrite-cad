// SPDX-License-Identifier: MIT
//! Build one chain on the solved sketch. The same calculation supplies the
//! hover geometry and the curves that will be appended to the document.
use super::geometry::{Path, distance};
use crate::{
    EditChange, Expression, LineSide, Point2, Sketch, SketchConstraint,
    SketchConstraintRule as Rule, SketchCurve, SketchGeometry as Geometry, SketchPointRef as Point,
    SketchPointSelector as At, SketchSegmentRef,
};
use ferritecad_types::{CadError, ObjectId, Result, StableEntityId as Id};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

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
    fn reverse(mut self) -> Self {
        self.path = self.path.reversed();
        self.reversed = !self.reversed;
        self
    }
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
        Self::build(
            curves
                .iter()
                .filter(|c| c.construction == seed.construction),
            anchor,
            eps,
            false,
        )
    }

    pub(super) fn selected(curves: &[SketchCurve], ids: &[Id], eps: f64) -> Result<Self> {
        let selection: BTreeSet<_> = ids.iter().copied().collect();
        if selection.len() != ids.len() {
            return Err(CadError::input("select each curve only once"));
        }
        let matching = curves.iter().filter(|c| selection.contains(&c.id));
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

    // Give the solver a consistent starting point. On a free drawing a
    // symmetric distance equation alone also moves the original contour.
    pub(crate) fn resize(sketch: &mut Sketch, changes: &BTreeMap<Id, (String, f64)>) -> Result<()> {
        let eps = ferritecad_types::Tolerance::default().linear();
        let mut groups = BTreeMap::<&str, Vec<(Id, f64)>>::new();
        for c in &sketch.constraints {
            let Some((name, delta)) = changes.get(&c.id) else {
                continue;
            };
            let (id, left) = match &c.rule {
                Rule::PointLineDistance {
                    point, line, side, ..
                } => {
                    let Some(reversed) = sketch.constraints.iter().find_map(|c| match &c.rule {
                        Rule::Parallel { a, b }
                            if a.from.curve == *line && b.from.curve == point.curve =>
                        {
                            Some(a.from.at == At::End)
                        }
                        _ => None,
                    }) else {
                        continue;
                    };
                    (point.curve, (*side == LineSide::Left) != reversed)
                }
                Rule::Radius { curve, .. } => {
                    let Some((_, sign)) = sketch
                        .curves
                        .iter()
                        .find(|c| c.id == *curve)
                        .and_then(|c| Path::new(&c.geometry, eps)?.round())
                    else {
                        continue;
                    };
                    (*curve, sign < 0.)
                }
                _ => continue,
            };
            groups
                .entry(name)
                .or_default()
                .push((id, if left { *delta } else { -*delta }));
        }
        for group in groups.values() {
            let shift = group[0].1;
            if shift.abs() <= eps || group.iter().any(|(_, d)| (d - shift).abs() > eps) {
                continue;
            }
            let ids: Vec<_> = group.iter().map(|&(id, _)| id).collect();
            // A later trim or removal can break the chain. Its surviving
            // rules still go through the regular solve.
            let Ok(chain) = Self::selected(&sketch.curves, &ids, eps) else {
                continue;
            };
            let left = chain.left_side();
            let pieces =
                chain.preview(shift.abs(), if shift > 0. { left } else { left.opposite() })?;
            for (id, geometry) in chain.curves().zip(pieces) {
                sketch
                    .curves
                    .iter_mut()
                    .find(|c| c.id == id)
                    .expect("selected")
                    .geometry = geometry;
            }
        }
        Ok(())
    }

    pub(super) fn append(
        &self,
        sketch: &mut Sketch,
        amount: f64,
        side: OffsetSide,
        parameter: Option<&str>,
    ) -> Result<()> {
        let pieces = self.preview(amount, side)?;
        let left = side == self.left_side();
        let mut ids = Vec::new();
        let mut add = |rule| {
            sketch.constraints.push(SketchConstraint {
                id: Id::new(),
                rule,
            })
        };
        for (m, geometry) in self.members.iter().zip(pieces) {
            let id = Id::new();
            ids.push(id);
            let segment =
                |id, from, to| SketchSegmentRef::new(Point::new(id, from), Point::new(id, to));
            add(if matches!(geometry, Geometry::Line { .. }) {
                Rule::Parallel {
                    a: if m.reversed {
                        segment(m.id, At::End, At::Start)
                    } else {
                        segment(m.id, At::Start, At::End)
                    },
                    b: segment(id, At::Start, At::End),
                }
            } else {
                Rule::Coincident {
                    a: Point::new(m.id, At::Center),
                    b: Point::new(id, At::Center),
                }
            });
            if let Some(name) = parameter {
                let thickness = format!("offset({name})");
                add(if let Some((radius, sign)) = m.path.round() {
                    let smaller = left == (sign > 0.);
                    let op = if smaller { "-" } else { "+" };
                    let value = if smaller {
                        radius - amount
                    } else {
                        radius + amount
                    };
                    Rule::Radius {
                        curve: id,
                        radius: Expression::new(format!("{radius} mm {op} {thickness}"), value)?,
                    }
                } else {
                    Rule::PointLineDistance {
                        point: Point::new(id, At::Start),
                        line: m.id,
                        side: if left != m.reversed {
                            LineSide::Left
                        } else {
                            LineSide::Right
                        },
                        distance: Expression::new(thickness, amount)?,
                    }
                });
            }
            sketch.curves.push(SketchCurve {
                id,
                geometry,
                construction: m.construction,
            });
        }
        for (i, j) in self.joints() {
            add(Rule::Coincident {
                a: Point::new(ids[i], At::End),
                b: Point::new(ids[j], At::Start),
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
