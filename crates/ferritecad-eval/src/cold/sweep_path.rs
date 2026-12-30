// SPDX-License-Identifier: MIT
use super::{BTreeMap, ObjectId, ObjectPayload, ObjectRecord, RebuildResult};
use ferritecad_document::{SketchGeometry, SketchLabels, SketchUnits, Sweep};
use ferritecad_kernel::{
    PlanarPoint as P, Profile, ProfileSegment as Edge, SegmentGeometry as G, SketchPlane,
    SweepPathRequest,
};
use ferritecad_types::Refusal;
use ferritecad_types::{CadError, Result, Tolerance, Vec3};
mod clearance;
mod seam;

pub(super) fn request(
    s: &Sweep,
    objects: &BTreeMap<ObjectId, ObjectRecord>,
    state: &RebuildResult,
    tol: Tolerance,
    units: SketchUnits,
) -> Result<SweepPathRequest> {
    let sketch = |id| match &objects[&id].payload {
        ObjectPayload::Sketch(sketch) => Ok(sketch),
        _ => Err(CadError::input("Sweep needs 2 sketches")),
    };
    let name = |id| objects[&id].name.as_deref().unwrap_or("Sketch");
    let section = sketch(s.profile)?;
    let spine = sketch(s.path)?;
    let profile = state.profile(s.profile).ok_or_else(|| {
        CadError::input(format!(
            "{} has 0 usable profiles for Sweep, close one contour",
            name(s.profile)
        ))
    })?;
    if profile.regions().len() != 1 {
        return Err(CadError::input(format!(
            "{} has {} regions, Sweep needs 1 region",
            name(s.profile),
            profile.regions().len()
        )));
    }
    let drawing = &state.presentations[&s.path];
    let labels = SketchLabels::new(spine, units);
    let mut edges = Vec::new();
    for c in drawing.curves().iter().filter(|c| !c.is_construction()) {
        let geometry = match c.geometry() {
            SketchGeometry::Spline { closed, .. } => crate::convert::fitted_spline_geometry(
                c.spline().expect("presented spline"),
                *closed,
            )?,
            SketchGeometry::Circle { .. } => {
                return Err(CadError::input(format!(
                    "{} has no start, use 2 tangent arcs for a circular path",
                    labels.curve(c.id())
                )));
            }
            SketchGeometry::Point { .. } => {
                return Err(CadError::input(format!(
                    "{} has 0 length, make it construction geometry",
                    labels.curve(c.id())
                )));
            }
            g => crate::convert::segment_geometry(&ferritecad_document::SketchCurve {
                projection: None,
                id: c.id(),
                construction: false,
                geometry: g.clone(),
            })?,
        };
        edges.push(Edge::new(c.id(), geometry));
    }
    if edges.is_empty() {
        return Err(CadError::input(format!(
            "{} has 0 path curves, draw a line, arc or spline",
            name(s.path)
        )));
    }
    let path_plane = drawing.plane();
    let (path, closed, profile) = order(edges, path_plane, profile, s.reversed, tol, &labels)?;
    let (start, t) = frame(&path[0].geometry, false);
    let normal = model_vector(path_plane, left(t))?;
    let reach = extent(&profile, path_plane.to_model(start)?, normal)?;
    let mitres = clearance::check(&path, closed, reach, tol, &labels)?;
    Ok(SweepPathRequest {
        profile,
        path_plane,
        path,
        planes: [section.plane, spine.plane],
        closed,
        mitres,
        reversed: s.reversed,
    })
}

fn delta(a: P, b: P) -> P {
    P {
        x: a.x - b.x,
        y: a.y - b.y,
    }
}
fn length(a: P) -> f64 {
    a.x.hypot(a.y)
}
fn unit(a: P) -> P {
    let l = length(a);
    P {
        x: a.x / l,
        y: a.y / l,
    }
}
fn left(a: P) -> P {
    P { x: -a.y, y: a.x }
}
fn dot(a: P, b: P) -> f64 {
    a.x * b.x + a.y * b.y
}
fn model_vector(plane: SketchPlane, v: P) -> Result<Vec3> {
    let (a, b) = (plane.x_axis(), plane.y_axis());
    Vec3::new(
        a.x * v.x + b.x * v.y,
        a.y * v.x + b.y * v.y,
        a.z * v.x + b.z * v.y,
    )
}
fn between(a: ferritecad_types::Point3, b: ferritecad_types::Point3) -> Result<Vec3> {
    Vec3::new(a.x - b.x, a.y - b.y, a.z - b.z)
}

fn frame(g: &G, end: bool) -> (P, P) {
    match g {
        G::Line { start, end: b } => (if end { *b } else { *start }, unit(delta(*b, *start))),
        G::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => {
            let (s, c) = if end { end_angle } else { start_angle }.sin_cos();
            let sign = (end_angle - start_angle).signum();
            (
                P {
                    x: center.x + radius * c,
                    y: center.y + radius * s,
                },
                P {
                    x: -sign * s,
                    y: sign * c,
                },
            )
        }
        G::Ellipse(e) => {
            let [a, b] = e.span();
            let t = if end { b } else { a };
            let v = unit(e.vector(t + std::f64::consts::FRAC_PI_2));
            (e.point(t), if b > a { v } else { delta(P::ORIGIN, v) })
        }
        G::Spline(s) => {
            let p = &s.poles;
            let n = p.len();
            if end {
                (p[n - 1], unit(delta(p[n - 1], p[n - 2])))
            } else {
                (p[0], unit(delta(p[1], p[0])))
            }
        }
        _ => unreachable!("path kinds checked before ordering"),
    }
}

fn order(
    edges: Vec<Edge>,
    plane: SketchPlane,
    profile: &Profile,
    reversed: bool,
    tol: Tolerance,
    labels: &SketchLabels,
) -> Result<(Vec<Edge>, bool, Profile)> {
    let section = profile.plane();
    let name = |e: &Edge| labels.curve(e.label);
    let mut ends = Vec::new();
    for (i, e) in edges.iter().enumerate() {
        for end in [false, true] {
            let (p, t) = frame(&e.geometry, end);
            if !length(t).is_finite() {
                return Err(CadError::input(format!(
                    "{} has a zero tangent at end {}, move the adjacent point",
                    name(e),
                    usize::from(end) + 1
                )));
            }
            ends.push((i, end, p));
        }
    }
    let mut loose = vec![];
    for &(i, end, p) in &ends {
        let count = ends
            .iter()
            .filter(|(_, _, q)| length(delta(*q, p)) <= tol.linear())
            .count();
        if count > 2 {
            return Err(CadError::input(format!(
                "{} meets a branch with {count} ends, use one chain",
                name(&edges[i])
            )));
        }
        if count == 1 {
            loose.push((i, end, p))
        }
    }
    let closed = loose.is_empty();
    if !closed && loose.len() != 2 {
        let (i, _, p) = loose[0];
        let gap = loose
            .iter()
            .map(|(_, _, q)| length(delta(*q, p)))
            .filter(|d| *d > tol.linear())
            .fold(f64::INFINITY, f64::min);
        return Err(CadError::invalid(
            Refusal::new(name(&edges[i]))
                .then(" has a gap of ")
                .mm(gap)
                .then(format!(
                    " to the nearest free end, join the {} free ends into one chain",
                    loose.len()
                )),
        ));
    }
    let mut candidates = Vec::new();
    let mut closest = (f64::INFINITY, 0);
    let mut angle = f64::INFINITY;
    for (i, end, p) in if closed { ends } else { loose } {
        let distance = between(plane.to_model(p)?, section.origin())?
            .dot(section.normal())
            .abs();
        if distance < closest.0 {
            closest = (distance, i)
        }
        if distance > tol.linear() {
            continue;
        }
        let t = model_vector(plane, frame(&edges[i].geometry, end).1)?;
        let tilt = t
            .cross(section.normal())?
            .length()
            .atan2(t.dot(section.normal()).abs());
        angle = angle.min(tilt);
        if tilt <= tol.angular() {
            let axis = plane.normal().cross(section.normal())?.normalized()?;
            let [a, b] = extent(profile, plane.to_model(p)?, axis)?;
            candidates.push((
                i,
                end,
                p,
                (t.dot(section.normal()) > 0.) ^ end,
                a.midpoint(b).abs(),
            ))
        }
    }
    // The same local start after a rigid placement or a file reorder.
    // At a closed seam prefer travel along the section normal.
    candidates.sort_by(|a, b| {
        a.4.total_cmp(&b.4)
            .then(a.2.x.total_cmp(&b.2.x))
            .then(a.2.y.total_cmp(&b.2.y))
            .then(b.3.cmp(&a.3))
    });
    if closed {
        let nearest = candidates.first().map(|c| (c.2, c.4));
        if let Some((start, _)) = nearest {
            candidates.retain(|v| length(delta(v.2, start)) <= tol.linear());
            candidates.sort_by_key(|v| !v.3);
        }
        // A joint wins a tie, so it keeps the start of an existing sweep.
        let limit = nearest.map_or(f64::INFINITY, |(_, d)| d - tol.linear());
        let mut inside = seam::interior(&edges, plane, profile, reversed, limit, tol)?;
        // Right at the linear tolerance a crossing can qualify as a joint on
        // only one side. Try Reverse inside that same curve.
        if inside.is_none()
            && reversed
            && let [(i, ..)] = candidates[..]
        {
            inside = seam::interior(&edges[i..=i], plane, profile, reversed, f64::INFINITY, tol)?
                .map(|(_, flip, placed)| (i, flip, placed));
        }
        if let Some((i, flip, placed)) = inside {
            return Ok((walk(edges, i, flip, tol, labels)?, true, placed));
        }
    }
    if candidates.is_empty() {
        let curve = name(&edges[closest.1]);
        if angle.is_finite() {
            return Err(CadError::invalid(
                Refusal::new(curve)
                    .then(" misses perpendicular by ")
                    .degrees(angle.to_degrees())
                    .then(", make the profile normal to the path"),
            ));
        }
        if closed {
            return Err(CadError::invalid(
                Refusal::new(format!("The nearest joint on {curve} is "))
                    .mm(closest.0)
                    .then(" from the profile plane, put a path joint on it or cross it at ")
                    .degrees(90.)
                    .then(" with a line or arc"),
            ));
        }
        return Err(CadError::invalid(
            Refusal::new(curve)
                .then(" is ")
                .mm(closest.0)
                .then(" from the profile plane, put a path end on it"),
        ));
    }
    if reversed && candidates.len() < 2 {
        if closed {
            return Err(CadError::invalid(
                Refusal::new("Only ")
                    .then(name(&edges[candidates[0].0]))
                    .then(" leaves the joint at ")
                    .degrees(90.)
                    .then(" to the section, Reverse needs both sides perpendicular to the section"),
            ));
        }
        return Err(CadError::input(format!(
            "{} is the only valid start, Reverse needs 2 directions",
            name(&edges[candidates[0].0])
        )));
    }
    let (index, flip, _, _, _) = if reversed && !closed {
        candidates[candidates.len() - 1]
    } else {
        candidates[usize::from(reversed)]
    };
    Ok((
        walk(edges, index, flip, tol, labels)?,
        closed,
        profile.clone(),
    ))
}

fn walk(
    mut edges: Vec<Edge>,
    mut index: usize,
    mut flip: bool,
    tol: Tolerance,
    labels: &SketchLabels,
) -> Result<Vec<Edge>> {
    let mut path = Vec::new();
    loop {
        let mut edge = edges.swap_remove(index);
        if flip {
            edge.reverse_path()?
        }
        let (p, _) = frame(&edge.geometry, true);
        path.push(edge);
        if edges.is_empty() {
            break;
        }
        let next = edges.iter().enumerate().find_map(|(i, e)| {
            [false, true]
                .into_iter()
                .find(|end| length(delta(p, frame(&e.geometry, *end).0)) <= tol.linear())
                .map(|end| (i, end))
        });
        let Some(next) = next else {
            return Err(CadError::input(format!(
                "{} belongs to a separate path with {} unused curves, connect them",
                labels.curve(edges[0].label),
                edges.len()
            )));
        };
        (index, flip) = next;
    }
    Ok(path)
}

// Project onto the signed left normal at the chosen start. Cubic extrema
// occur at the endpoints or the roots of the quadratic derivative.
fn extent(profile: &Profile, start: ferritecad_types::Point3, normal: Vec3) -> Result<[f64; 2]> {
    let plane = profile.plane();
    let origin = between(plane.origin(), start)?.dot(normal);
    let axis = P {
        x: plane.x_axis().dot(normal),
        y: plane.y_axis().dot(normal),
    };
    let project = |p| origin + dot(p, axis);
    let mut range = [f64::INFINITY, f64::NEG_INFINITY];
    let mut add = |v: f64| {
        range[0] = range[0].min(v);
        range[1] = range[1].max(v);
    };
    for e in profile.segments() {
        match &e.geometry {
            G::Line { start, end } => {
                add(project(*start));
                add(project(*end))
            }
            G::Ellipse(e) => {
                let t =
                    dot(axis, e.vector(std::f64::consts::FRAC_PI_2)).atan2(dot(axis, e.vector(0.)));
                for a in e.span().into_iter().chain([t, t + std::f64::consts::PI]) {
                    let p = e.point(a);
                    if e.includes(p, 0.) {
                        add(project(p));
                    }
                }
            }
            G::Circle { center, radius } => {
                add(project(*center) - radius);
                add(project(*center) + radius)
            }
            G::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => {
                add(project(e.geometry.start()?));
                add(project(e.geometry.end()?));
                let a = axis.y.atan2(axis.x);
                for (angle, r) in [(a, *radius), (a + std::f64::consts::PI, -radius)] {
                    if (angle - start_angle.min(*end_angle)).rem_euclid(std::f64::consts::TAU)
                        <= (end_angle - start_angle).abs()
                    {
                        add(project(*center) + r)
                    }
                }
            }
            G::Spline(s) => {
                for span in &s.spans {
                    let [p, q, r, s] = span.map(project);
                    add(p);
                    add(s);
                    let (a, b, c) = (s - p + 3. * (q - r), p - 2. * q + r, q - p);
                    let disc = b * b - a * c;
                    if disc < 0. {
                        continue;
                    }
                    let z = -b - disc.sqrt().copysign(b);
                    for t in [z / a, c / z] {
                        if t > 0. && t < 1. {
                            add(p + t * (3. * c + t * (3. * b + t * a)))
                        }
                    }
                }
            }
            _ => return Err(CadError::unsupported("unknown Sweep profile curve")),
        }
    }
    Ok(range)
}
