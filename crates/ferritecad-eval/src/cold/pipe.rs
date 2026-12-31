// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::{DatumReference, EntityKind, Pipe, PipeSection, SpacePath};
use ferritecad_kernel::{
    FacePlane, PathBend as Bend, PathRun as Run, PipeRequest, PlanarPoint, ProfileLoop,
    ProfileSegment, SegmentGeometry as G, SubShapeKind,
};
use ferritecad_types::{CanonicalHasher, Point3 as P, StableEntityId as Id, Vec3 as V};
use std::f64::consts::PI;

mod clearance;

/// Solved axis in model space, retained on both cache hits and misses.
#[derive(Clone, Debug)]
pub struct PipeAxis {
    pub runs: Vec<Run>,
    pub diameter: Option<f64>,
    pub closed: bool,
}
impl PipeAxis {
    /// Developed length at the neutral axis, in millimetres.
    pub fn length(&self) -> f64 {
        self.runs.iter().map(Run::length).sum()
    }
}

fn delta(a: P, b: P) -> Result<V> {
    V::new(b.x - a.x, b.y - a.y, b.z - a.z)
}
fn offset(p: P, v: V, s: f64) -> Result<P> {
    P::new(p.x + v.x * s, p.y + v.y * s, p.z + v.z * s)
}
pub(super) fn tangent(r: &Run, end: bool) -> Result<V> {
    if let Some(b) = r.bend {
        b.axis
            .cross(delta(b.center, if end { r.end } else { r.start })?)?
            .normalized()
    } else {
        delta(r.start, r.end)?.normalized()
    }
}

// Use the identities of the defining stations, never traversal indices or coordinates.
fn label(role: &str, source: &[u8]) -> Result<Id> {
    let mut h = CanonicalHasher::new("pipe.curve");
    h.str(role).bytes(source);
    let mut bytes = [0; 16];
    bytes.copy_from_slice(&h.finish().as_bytes()[..16]);
    bytes[6] = (bytes[6] & 15) | 0x70;
    bytes[8] = (bytes[8] & 63) | 0x80;
    Id::from_bytes(bytes)
}

fn error(i: usize, msg: &str) -> CadError {
    CadError::input(format!("Vertex {} – {msg}", i + 1))
}

/// Round a polyline for the window overlay and the solid builder alike.
/// Each station holds a stable ID, its position and the local bend radius.
pub fn round_path(points: &[(Id, P, f64)], closed: bool, tol: f64) -> Result<Vec<(usize, Run)>> {
    let n = points.len();
    if n < if closed { 3 } else { 2 } {
        return Err(CadError::input("Add another path point"));
    }
    let count = if closed { n } else { n - 1 };
    let mut lines = Vec::new();
    for i in 0..count {
        let j = (i + 1) % n;
        let v = delta(points[i].1, points[j].1)?;
        if v.length() <= tol {
            return Err(error(j, "two consecutive points coincide"));
        }
        lines.push((v.normalized()?, v.length()));
    }
    let mut cuts = vec![0.; n];
    let mut turns = vec![None; n];
    for i in usize::from(!closed)..count {
        let (id, p, r) = points[i];
        let u = lines[(i + n - 1) % n].0;
        let v = lines[i].0;
        let cross = u.cross(v)?;
        let angle = cross.length().atan2(u.dot(v));
        if PI - angle < 1e-10 {
            return Err(error(i, "collinear points reverse direction"));
        }
        if angle < 1e-12 {
            continue;
        }
        if r <= tol || !r.is_finite() {
            return Err(error(i, "use a positive bend radius"));
        }
        let axis = cross.normalized()?;
        cuts[i] = r * (angle * 0.5).tan();
        let start = offset(p, u, -cuts[i])?;
        let center = offset(start, axis.cross(u)?, r)?;
        turns[i] = Some(Run {
            label: label("bend", &id.to_bytes())?,
            start,
            end: offset(p, v, cuts[i])?,
            bend: Some(Bend {
                center,
                axis,
                angle,
            }),
        });
    }
    let mut runs = Vec::new();
    for i in 0..count {
        let j = (i + 1) % n;
        let available = lines[i].1 - cuts[i] - cuts[j];
        if available < -tol {
            return Err(error(
                if cuts[j] > 0. { j } else { i },
                "bends do not fit on this segment",
            ));
        }
        if available > tol {
            let source = [points[i].0.to_bytes(), points[j].0.to_bytes()].concat();
            let start = turns[i].map_or(points[i].1, |r| r.end);
            let end = turns[j].map_or(points[j].1, |r| r.start);
            runs.push((
                i,
                Run {
                    label: label("line", &source)?,
                    start,
                    end,
                    bend: None,
                },
            ));
        }
        if let Some(turn) = turns[j] {
            runs.push((j, turn));
        }
    }
    if runs.is_empty() {
        return Err(error(0, "the path has zero length"));
    }
    Ok(runs)
}

fn reverse(mut r: Run) -> Result<Run> {
    std::mem::swap(&mut r.start, &mut r.end);
    if let Some(b) = &mut r.bend {
        let v = b.axis;
        b.axis = V::new(-v.x, -v.y, -v.z)?;
    }
    Ok(r)
}

impl RebuildResult {
    /// Resolve a station without constructing the tool, including an incomplete draft.
    pub fn pipe_point(
        &self,
        object: ObjectId,
        source: DatumReference,
        kernel: &mut (impl GeometryKernel + ?Sized),
        context: &OperationContext,
    ) -> Result<P> {
        crate::datum::path_point(self, object, source, kernel, context)
    }

    /// Use the accepted model edge chain for the path overlay.
    pub fn pipe_edges(
        &self,
        object: ObjectId,
        seed: DatumReference,
        reversed: bool,
        kernel: &mut (impl GeometryKernel + ?Sized),
        context: &OperationContext,
    ) -> Result<Vec<Run>> {
        chain(object, seed, reversed, self, kernel, context).map(|(runs, _)| runs)
    }
}

pub(super) fn chain(
    id: ObjectId,
    seed: DatumReference,
    reversed: bool,
    state: &RebuildResult,
    kernel: &mut (impl GeometryKernel + ?Sized),
    context: &OperationContext,
) -> Result<(Vec<Run>, bool)> {
    let DatumReference::Model { result, entity } = seed else {
        return Err(CadError::input("Select a model edge"));
    };
    let names = state.topology();
    let handle = names.resolve(EntityKind::Edge, id, result, &[entity])?[0];
    let feature = &names.features[&result];
    let mut available = BTreeMap::new();
    let mut flip = reversed;
    for edge in feature.topology.entities(SubShapeKind::Edge) {
        context.check_cancelled()?;
        let data = match kernel.analytic_edge(edge) {
            Ok(e) if e.ellipse.is_none() => e,
            _ if edge == handle => {
                return Err(CadError::input("Pipe needs a straight or circular edge"));
            }
            _ => continue,
        };
        if handle == edge {
            flip ^= state
                .edge_reversed(result, data.ends)
                .map_err(CadError::input)?;
        }
        let [a, b] = data.ends;
        let start = kernel.vertex_point(a)?;
        let end = kernel.vertex_point(b)?;
        let bend = data.circle.map(|c| Bend {
            center: c.center,
            axis: c.normal,
            angle: c.sweep,
        });
        let label = label("edge", feature.entities[&edge].digest.as_bytes())?;
        available.insert(
            edge,
            (
                data.ends,
                Run {
                    label,
                    start,
                    end,
                    bend,
                },
            ),
        );
    }
    let ([mut first, mut last], r) = available
        .remove(&handle)
        .ok_or_else(|| CadError::input("Missing path edge"))?;
    let mut path = vec![r];
    for _ in 0..2 {
        while first != last {
            let t = tangent(path.last().expect("seed"), true)?;
            let mut next = None;
            for (&edge, &([a, b], r)) in &available {
                let (other, run) = if a == last {
                    (b, r)
                } else if b == last {
                    (a, reverse(r)?)
                } else {
                    continue;
                };
                if t.dot(tangent(&run, false)?) > 1. - 1e-14
                    && next.replace((edge, other, run)).is_some()
                {
                    return Err(error(path.len(), "more than one tangent continuation"));
                }
            }
            let Some((edge, other, run)) = next else {
                break;
            };
            available.remove(&edge);
            path.push(run);
            last = other;
        }
        std::mem::swap(&mut first, &mut last);
        path = path.into_iter().rev().map(reverse).collect::<Result<_>>()?;
    }
    if flip {
        path = path.into_iter().rev().map(reverse).collect::<Result<_>>()?;
    }
    if first == last
        && tangent(&path[0], false)?.dot(tangent(path.last().expect("seed"), true)?) < 1. - 1e-14
    {
        return Err(error(0, "the chain does not close tangentially"));
    }
    Ok((path, first == last))
}

fn circle(id: ObjectId, role: &str, r: f64) -> Result<ProfileLoop> {
    ProfileLoop::closed_curve(ProfileSegment::new(
        label(role, &id.to_bytes())?,
        G::circle(PlanarPoint::new(0., 0.)?, r)?,
    ))
}

fn reach(profile: &Profile, start: P) -> Result<f64> {
    let mut radius: f64 = 0.;
    for s in profile.outer().segments() {
        let d = |p| delta(start, profile.plane().to_model(p)?).map(V::length);
        let extent = match &s.geometry {
            G::Circle { center, radius } | G::Arc { center, radius, .. } => d(*center)? + radius,
            G::Line { start, end } => d(*start)?.max(d(*end)?),
            G::Spline(s) => s
                .spans
                .iter()
                .flatten()
                .try_fold(0_f64, |m, p| d(*p).map(|v| v.max(m)))?,
            G::Ellipse(e) => d(e.center)? + e.a.max(e.b),
            _ => return Err(CadError::unsupported("Unknown spatial Sweep section")),
        };
        radius = radius.max(extent);
    }
    Ok(radius)
}

pub(super) fn request(
    id: ObjectId,
    p: &Pipe,
    objects: &BTreeMap<ObjectId, ObjectRecord>,
    state: &RebuildResult,
    kernel: &mut (impl GeometryKernel + ?Sized),
    context: &OperationContext,
) -> Result<(PipeRequest, PipeAxis)> {
    let tol = context.tolerance().linear();
    let (stations, runs, closed): (Vec<usize>, Vec<Run>, bool) = match &p.path {
        SpacePath::Points {
            points,
            radius,
            closed,
        } => {
            let mut positions = Vec::new();
            for (i, p) in points.iter().enumerate() {
                let base = if let Some(s) = p.anchor {
                    crate::datum::path_point(state, id, s, kernel, context)
                        .map_err(|e| error(i, &e.to_string()))?
                } else {
                    P::ORIGIN
                };
                let [x, y, z] = p.xyz.each_ref().map(|e| e.value());
                positions.push((
                    p.id,
                    P::new(base.x + x, base.y + y, base.z + z)?,
                    p.radius.as_ref().unwrap_or(radius).value(),
                ));
            }
            let (stations, runs) = round_path(&positions, *closed, tol)?.into_iter().unzip();
            (stations, runs, *closed)
        }
        SpacePath::Edges { seed, reversed } => {
            let (runs, closed) = chain(id, *seed, *reversed, state, kernel, context)?;
            ((0..runs.len()).collect(), runs, closed)
        }
    };
    let start = runs[0].start;
    let normal = tangent(&runs[0], false)?;
    let (profile, plane, radius, area) = match &p.section {
        PipeSection::Round {
            diameter,
            thickness,
        } => {
            let r = diameter.value() / 2.;
            let wall = thickness.value();
            if r <= tol {
                return Err(CadError::input("Pipe diameter must be positive"));
            }
            if wall < 0. || wall >= r - tol || (wall > 0. && wall <= tol) {
                return Err(CadError::input(
                    "Use zero for a rod or a wall thickness smaller than the pipe radius",
                ));
            }
            let inner = if wall == 0. { 0. } else { r - wall };
            let frame = FacePlane::new(start, normal)?.sketch_plane(context.tolerance())?;
            let frame = SketchPlane::new(start, frame.x_axis(), normal)?;
            let holes = if inner == 0. {
                vec![]
            } else {
                vec![circle(id, "inner", inner)?]
            };
            (
                Profile::new(frame, circle(id, "outer", r)?, holes)?,
                id,
                r,
                Some(PI * (r - inner) * (r + inner)),
            )
        }
        PipeSection::Sketch { profile } => {
            let section = section_profile("Sweep", id, *profile, state)?;
            let n = section.plane().normal();
            if delta(start, section.plane().origin())?.dot(n).abs() > tol
                || n.cross(normal)?.length() > 1e-8
            {
                return Err(error(
                    stations[0],
                    "place the section at the path start, normal to its tangent",
                ));
            }
            let ObjectPayload::Sketch(s) = &objects[profile].payload else {
                return Err(CadError::input("Choose a sketch section"));
            };
            (section.clone(), s.plane, reach(section, start)?, None)
        }
    };
    for (&i, r) in stations.iter().zip(&runs) {
        if let Some(b) = r.bend
            && delta(b.center, r.start)?.length() <= radius + tol
        {
            return Err(error(
                i,
                "bend radius must exceed the pipe or section radius",
            ));
        }
    }
    clearance::check(&stations, &runs, closed, radius, tol, context)?;
    let axis = PipeAxis {
        runs,
        closed,
        diameter: area.map(|_| 2. * radius),
    };
    let expected_volume = area.map(|a| a * axis.length());
    Ok((
        PipeRequest {
            profile,
            planes: [plane, id],
            runs: axis.runs.clone(),
            closed,
            expected_volume,
        },
        axis,
    ))
}
