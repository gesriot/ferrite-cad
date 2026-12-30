// SPDX-License-Identifier: MIT
//! Transport the section to a real vertex, keeping every path curve whole.
use super::*;
use ferritecad_types::{Point3, Transform};

struct Crossing {
    index: usize,
    point: P,
    tangent: P,
    distance: f64,
}

/// The crossing inside a line or an arc nearest the middle of the profile,
/// provided that it is nearer than `limit`.
pub(super) fn interior(
    edges: &[Edge],
    plane: SketchPlane,
    profile: &Profile,
    reversed: bool,
    limit: f64,
    tol: Tolerance,
) -> Result<Option<(usize, bool, Profile)>> {
    let section = *profile.plane();
    let normal = section.normal();
    let along = P {
        x: normal.dot(plane.x_axis()),
        y: normal.dot(plane.y_axis()),
    };
    if normal.dot(plane.normal()).abs().atan2(length(along)) > tol.angular() {
        return Ok(None);
    }
    let distance =
        |p| Ok::<_, CadError>(between(plane.to_model(p)?, section.origin())?.dot(normal));
    let axis = plane.normal().cross(normal)?.normalized()?;
    let [a, b] = extent(profile, section.origin(), axis)?;
    let mid = a.midpoint(b);
    let mut hits = Vec::new();
    for (index, e) in edges.iter().enumerate() {
        let mut add = |point, tangent| -> Result<()> {
            let offset = between(plane.to_model(point)?, section.origin())?.dot(axis);
            hits.push(Crossing {
                index,
                point,
                tangent,
                distance: (mid - offset).abs(),
            });
            Ok(())
        };
        match e.geometry {
            G::Line { start, end } => {
                let t = unit(delta(end, start));
                let v = model_vector(plane, t)?;
                if v.cross(normal)?.length().atan2(v.dot(normal).abs()) > tol.angular() {
                    continue;
                }
                let a = distance(start)?;
                let b = distance(end)?;
                if a * b < 0. {
                    let d = a / (a - b);
                    add(
                        P {
                            x: start.x + d * (end.x - start.x),
                            y: start.y + d * (end.y - start.y),
                        },
                        t,
                    )?;
                }
            }
            G::Ellipse(ellipse) => {
                let [a, b] = ellipse.span();
                let t = dot(along, ellipse.vector(std::f64::consts::FRAC_PI_2))
                    .atan2(dot(along, ellipse.vector(0.)))
                    + std::f64::consts::FRAC_PI_2;
                for u in [t, t + std::f64::consts::PI] {
                    let p = ellipse.point(u);
                    if ellipse.includes(p, 0.) && distance(p)?.abs() <= tol.linear() {
                        add(
                            p,
                            unit(
                                ellipse.vector(u + (b - a).signum() * std::f64::consts::FRAC_PI_2),
                            ),
                        )?;
                    }
                }
            }
            G::Arc {
                center,
                radius,
                start_angle,
                end_angle,
            } => {
                // A normal section through a circle contains its centre.
                // Both antipodes can be on one long arc.
                if distance(center)?.abs() > tol.linear() {
                    continue;
                }
                let sweep = end_angle - start_angle;
                let radial = left(unit(along));
                for side in [-1., 1.] {
                    let r = P {
                        x: side * radial.x,
                        y: side * radial.y,
                    };
                    let phase = ((r.y.atan2(r.x) - start_angle) * sweep.signum())
                        .rem_euclid(std::f64::consts::TAU);
                    if phase > 0. && phase < sweep.abs() {
                        add(
                            P {
                                x: center.x + radius * r.x,
                                y: center.y + radius * r.y,
                            },
                            P {
                                x: -r.y * sweep.signum(),
                                y: r.x * sweep.signum(),
                            },
                        )?;
                    }
                }
            }
            _ => {}
        }
    }
    hits.retain(|h| h.distance < limit);
    let Some(hit) = hits.into_iter().min_by(|a, b| {
        a.distance
            .total_cmp(&b.distance)
            .then(a.point.x.total_cmp(&b.point.x))
            .then(a.point.y.total_cmp(&b.point.y))
            .then(edges[a.index].label.cmp(&edges[b.index].label))
    }) else {
        return Ok(None);
    };
    let flip = (dot(hit.tangent, along) < 0.) ^ reversed;
    let (joint, t) = frame(&edges[hit.index].geometry, flip);
    // Rotate the basis and the section's offset together, including
    // any eccentricity and any roll about the tangent.
    let angle = dot(left(hit.tangent), t).atan2(dot(hit.tangent, t));
    let turn = Transform::from_rotation(plane.normal(), angle)?;
    let v = turn.apply_to_vector(between(section.origin(), plane.to_model(hit.point)?)?)?;
    let p = plane.to_model(joint)?;
    let placed = SketchPlane::new(
        Point3::new(p.x + v.x, p.y + v.y, p.z + v.z)?,
        turn.apply_to_vector(section.x_axis())?,
        turn.apply_to_vector(normal)?,
    )?;
    Ok(Some((
        hit.index,
        flip,
        Profile::new(placed, profile.outer().clone(), profile.inner().to_vec())?,
    )))
}
