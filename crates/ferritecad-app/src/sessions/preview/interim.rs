// SPDX-License-Identifier: MIT
//! An unkeyed display while the ordinary edit is pending. Start from the
//! accepted tip every time. No evaluator handles, picks or history entries
//! are issued here. A refusal just keeps the previous upload.
use super::Request;
use crate::LiveScene;
use ferritecad_document::{
    EditChange, EndCondition, ExpressionSlot, Hole, HoleExtent, HoleHead, Motion,
    ObjectPayload as Payload, PatternDirection, PatternTransform, SketchGeometry, SolidOperation,
};
use ferritecad_scene::{SceneItem, SketchPresentation};
use ferritecad_viewport::{FacePickId, RenderSnapshot, VERTEX_FLOATS};
use std::collections::HashMap;

type Point = [f64; 3];

fn delta(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn shift(a: Point, v: Point, t: f64) -> Point {
    std::array::from_fn(|i| a[i] + t * v[i])
}
fn dot(a: Point, b: Point) -> f64 {
    a.into_iter().zip(b).map(|(x, y)| x * y).sum()
}
fn axis(sketch: &SketchPresentation) -> Point {
    let n = sketch.plane().normal();
    [n.x, n.y, n.z]
}

fn translation(motion: &Motion) -> Option<Point> {
    match motion {
        Motion::Translate { x, y, z } => Some([x.value(), y.value(), z.value()]),
        _ => None,
    }
}

struct Bore {
    center: Point,
    travel: Point,
}

fn bores(sketch: &SketchPresentation, hole: &Hole) -> Option<Vec<Bore>> {
    if hole.head != HoleHead::Simple || hole.extent != HoleExtent::ThroughAll {
        return None;
    }
    let mut points = Vec::new();
    for c in sketch.curves().iter().filter(|c| !c.is_construction()) {
        if let SketchGeometry::Point { at } = c.geometry() {
            let p = sketch
                .plane()
                .to_model(ferritecad_kernel::PlanarPoint::new(at.x, at.y).ok()?)
                .ok()?;
            points.push(Bore {
                center: [p.x, p.y, p.z],
                travel: [0.; 3],
            });
        }
    }
    (!points.is_empty()).then_some(points)
}

fn along(v: Point, reversed: bool) -> Option<Point> {
    let length = dot(v, v).sqrt();
    (length > 0.).then(|| v.map(|x| if reversed { -x / length } else { x / length }))
}

// Only a change of pitch of a linear array of one simple drill.
fn copies(pattern: &PatternTransform, seed: Point, change: &EditChange) -> Option<Vec<Bore>> {
    let PatternTransform::Linear {
        direction: PatternDirection::Vector { x, y, z },
        count,
        spacing_mm,
        reversed,
        second,
    } = pattern
    else {
        return None;
    };
    let u = along([*x, *y, *z], *reversed)?;
    let (v, rows, pitch) = if let Some(r) = second {
        let d = r.direction;
        (
            along([d.x, d.y, d.z], r.reversed)?,
            r.count.value() as usize,
            r.spacing_mm.value(),
        )
    } else {
        ([0.; 3], 1, 0.)
    };
    let (du, dv) = match change {
        EditChange::SetExpression {
            slot: ExpressionSlot::PatternSpacing,
            expression,
            ..
        } => (expression.value() - spacing_mm.value(), 0.),
        EditChange::SetPatternSecond {
            second: Some(new), ..
        } => {
            let old = second.as_ref()?;
            if old.count != new.count
                || old.direction != new.direction
                || old.reversed != new.reversed
            {
                return None;
            }
            (0., new.spacing_mm.value() - pitch)
        }
        _ => return None,
    };
    let columns = count.value() as usize;
    let size = columns.checked_mul(rows)?;
    if !(2..=1000).contains(&size) {
        return None;
    }
    let mut result = Vec::with_capacity(size - 1);
    for i in 0..columns {
        for j in 0..rows {
            if i == 0 && j == 0 {
                continue; // The seed keeps its own name and position.
            }
            let (a, b) = (i as f64, j as f64);
            result.push(Bore {
                center: shift(shift(seed, u, a * spacing_mm.value()), v, b * pitch),
                travel: shift(u.map(|x| x * a * du), v, b * dv),
            });
        }
    }
    Some(result)
}

fn key(p: [f32; 3]) -> [u32; 3] {
    p.map(|x| if x == 0. { 0 } else { x.to_bits() })
}

// A named cylindrical wall supplies both rims. Match every sample to its
// solved axis and radius, then move all occurrences on adjoining caps too.
fn drill(
    points: &[[f32; 3]],
    walls: Vec<Vec<usize>>,
    centers: Vec<Bore>,
    n: Point,
    old: f64,
    new: f64,
) -> Option<HashMap<[u32; 3], [f32; 3]>> {
    if old <= 0. || centers.len() > 1000 {
        return None;
    }
    let mut moved = HashMap::new();
    let mut found = vec![false; centers.len()];
    let radial = |p: Point, center: Point| {
        let d = delta(p, center);
        shift(d, n, -dot(d, n))
    };
    let on_wall = |d: Point| (dot(d, d).sqrt() - old).abs() < 0.0001;
    for wall in walls.iter().filter(|w| !w.is_empty()) {
        let p = points[wall[0]].map(f64::from);
        let (i, bore) = centers
            .iter()
            .enumerate()
            .find(|(_, b)| on_wall(radial(p, b.center)))?;
        if found[i] || dot(bore.travel, n).abs() > 1e-7 {
            return None;
        }
        found[i] = true;
        // A cut through a sloped or curved face needs a fresh intersection.
        // Only move walls bounded by two rims perpendicular to the axis.
        let mut other_level = None::<f64>;
        let level = dot(p, n);
        for &j in wall {
            let p = points[j].map(f64::from);
            let r = radial(p, bore.center);
            if !on_wall(r) {
                return None;
            }
            let z = dot(p, n);
            if (z - level).abs() > 0.0001 && (z - *other_level.get_or_insert(z)).abs() > 0.0001 {
                return None;
            }
            let q = shift(shift(p, r, new / old - 1.), bore.travel, 1.);
            moved.insert(key(points[j]), q.map(|x| x as f32));
        }
        other_level?;
    }
    found.iter().all(|x| *x).then_some(moved)
}

pub(crate) fn picture<P>(
    scene: &LiveScene<P>,
    snapshot: &RenderSnapshot,
    input: &Request,
) -> Option<RenderSnapshot> {
    let source = scene.edit_source.as_ref()?;
    let [change] = input.changes.as_slice() else {
        return None;
    };
    if input.expected != source.version || scene.visibility.anything_hidden() {
        return None;
    }
    let feature = change.object();
    let get = |id| {
        source
            .objects
            .iter()
            .find(|o| o.id == id)
            .map(|o| &o.payload)
    };
    let body = source.body_of(feature)?;
    if !matches!(get(body)?, Payload::Body(b) if b.shown_feature()==Some(feature)) {
        return None;
    }
    let index = scene
        .catalogue
        .iter()
        .position(|e| matches!(e.item,SceneItem::Body(id) if id==body))?;
    let mesh = snapshot.meshes().get(index)?;
    // Bound work and temporary storage on the event thread.
    if snapshot
        .meshes()
        .iter()
        .map(|m| m.vertex_count())
        .sum::<usize>()
        > 150_000
    {
        return None;
    }
    let mut points: Vec<_> = mesh
        .vertices()
        .as_chunks::<VERTEX_FLOATS>()
        .0
        .iter()
        .map(|v| [v[0], v[1], v[2]])
        .collect();
    let sketch = |id| scene.sketches.presentation(source, id);
    let object = get(feature)?;
    if let (Payload::MoveBody(m), EditChange::SetMotion { motion, .. }) = (object, change) {
        let offset = delta(translation(motion)?, translation(&m.motion)?);
        for p in &mut points {
            *p = shift(p.map(f64::from), offset, 1.).map(|x| x as f32);
        }
        return snapshot.preview_positions(index, &points);
    }
    let base = mesh.pick_bases()[0] + 1;
    let owned: Vec<_> = (0..mesh.face_count())
        .map(|i| {
            let id = FacePickId::from_raw(base + i as u32, snapshot);
            scene
                .faces
                .of(id, snapshot)
                .iter()
                .any(|name| name.producer == feature)
        })
        .collect();
    let mut faces = vec![Vec::new(); mesh.face_count()];
    for (i, &id) in mesh.faces_of_vertices().iter().enumerate() {
        if id == 0 {
            continue;
        }
        let face = (id - base) as usize;
        if owned[face] {
            faces[face].push(i);
        }
    }
    let moved = match (object, change) {
        (
            Payload::Hole(h),
            EditChange::SetExpression {
                slot: ExpressionSlot::HoleDiameter,
                expression,
                ..
            },
        ) if expression.value() > 0. => {
            let s = sketch(h.sketch)?;
            let n = axis(s);
            let old = h.diameter.value() / 2.;
            let new = expression.value() / 2.;
            // On enlargement each chord must still fit the window's
            // deflection. Project away the axial part of the wall seam.
            if new > old {
                let tolerance = scene.catalogue[index].view_params.linear_deflection();
                let limit = 4. * (2. * new - tolerance) * tolerance * (old / new).powi(2);
                for &[a, b] in mesh.line_indices().as_chunks::<2>().0 {
                    let id = mesh.faces_of_vertices()[a as usize];
                    if id >= base && owned[(id - base) as usize] {
                        let v = delta(
                            points[a as usize].map(f64::from),
                            points[b as usize].map(f64::from),
                        );
                        if dot(v, v) - dot(v, n).powi(2) > limit {
                            return None;
                        }
                    }
                }
            }
            drill(&points, faces, bores(s, h)?, n, old, new)?
        }
        (Payload::Pattern(p), _) => {
            let [seed] = p.features() else { return None };
            let Payload::Hole(h) = get(*seed)? else {
                return None;
            };
            let s = sketch(h.sketch)?;
            let centers = bores(s, h)?;
            let [one] = centers.as_slice() else {
                return None;
            };
            let copies = copies(&p.transform, one.center, change)?;
            let radius = h.diameter.value() / 2.;
            drill(&points, faces, copies, axis(s), radius, radius)?
        }
        (
            Payload::Extrude(e),
            EditChange::SetEndCondition {
                end_condition: EndCondition::Blind { distance },
                ..
            }
            | EditChange::SetExpression {
                slot: ExpressionSlot::ExtrudeDistance,
                expression: distance,
                ..
            },
        ) if matches!(e.operation, SolidOperation::NewBody | SolidOperation::Add)
            && distance.value() > 0. =>
        {
            let EndCondition::Blind { distance: old } = &e.end_condition else {
                return None;
            };
            let s = sketch(e.profile)?;
            let n = along(axis(s), e.reversed)?;
            let origin = s.plane().origin();
            let mut moved = HashMap::new();
            for j in faces.into_iter().flatten() {
                let p = points[j].map(f64::from);
                let z = dot(delta(p, [origin.x, origin.y, origin.z]), n);
                if (z - old.value()).abs() < 0.0001 {
                    let q = shift(p, n, distance.value() - old.value());
                    moved.insert(key(points[j]), q.map(|x| x as f32));
                }
            }
            moved
        }
        _ => return None,
    };
    if moved.is_empty() {
        return None;
    }
    for p in &mut points {
        if let Some(&q) = moved.get(&key(*p)) {
            *p = q;
        }
    }
    snapshot.preview_positions(index, &points)
}
