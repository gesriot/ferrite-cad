// SPDX-License-Identifier: MIT
use super::geometry::Path;
use crate::{Point2, SketchCurve, SketchGeometry, SketchPointSelector as At};
use ferritecad_types::{CadError, Result, StableEntityId as Id};

#[derive(Clone, Copy)]
pub(super) struct Hit {
    pub t: f64,
    pub target: Id,
    pub end: Option<At>,
}

pub(super) fn hits(curves: &[SketchCurve], id: Id, path: Path, eps: f64) -> Vec<Hit> {
    let mut all = Vec::new();
    for curve in curves {
        if curve.id == id {
            continue;
        }
        let Some(target) = Path::new(&curve.geometry, eps) else {
            continue;
        };
        for p in path.intersections(target, eps) {
            let Some(u) = target.parameter(p, eps).filter(|&u| target.contains(u)) else {
                continue;
            };
            let Some(t) = path.parameter(p, eps) else {
                continue;
            };
            let end = if target.closed {
                None
            } else if u == 0. {
                Some(At::Start)
            } else if u == target.length {
                Some(At::End)
            } else {
                None
            };
            all.push(Hit {
                t,
                target: curve.id,
                end,
            });
        }
    }
    all.sort_by(|a, b| a.t.total_cmp(&b.t));
    let mut unique: Vec<Hit> = Vec::new();
    for hit in all {
        if let Some(last) = unique.last_mut()
            && hit.t - last.t <= eps
        {
            if last.end.is_none() && hit.end.is_some() {
                *last = hit;
            }
        } else {
            unique.push(hit);
        }
    }
    unique
}

pub(super) struct Piece {
    pub curve: SketchCurve,
    pub start: Option<Hit>,
    pub end: Option<Hit>,
}

pub(super) struct Cut {
    pub pieces: Vec<Piece>,
    pub highlight: SketchGeometry,
}

pub(super) fn trim(
    curve: &SketchCurve,
    path: Path,
    point: Point2,
    mut hits: Vec<Hit>,
    eps: f64,
) -> Result<Cut> {
    let t = path
        .parameter(point, eps)
        .filter(|&t| path.contains(t))
        .ok_or_else(|| CadError::input("pick a point on the drawn curve to trim"))?;
    hits.retain(|h| path.contains(h.t));
    if hits.iter().any(|h| (t - h.t).abs() <= eps) {
        return Err(CadError::input(
            "pick inside the portion to trim, away from an intersection",
        ));
    }
    let split = hits.partition_point(|h| h.t < t);
    let before = hits[..split].last().copied();
    let after = hits[split..].first().copied();
    let mut result = Vec::new();
    let mut keep = |id, a, b, start, end| {
        let geometry = path.piece(a, b);
        result.push(Piece {
            curve: SketchCurve {
                projection: None,
                id,
                geometry,
                construction: curve.construction,
            },
            start,
            end,
        });
    };
    let highlight = if path.closed {
        if hits.len() < 2 {
            return Err(CadError::input(
                "trimming a circle needs two distinct intersections",
            ));
        }
        let start = after.unwrap_or(hits[0]);
        let end = before.unwrap_or(hits[hits.len() - 1]);
        let b = if end.t < start.t {
            end.t + path.length
        } else {
            end.t
        };
        keep(curve.id, start.t, b, Some(start), Some(end));
        path.piece(b, start.t + path.length)
    } else {
        if let Some(h) = before
            && h.t > eps
        {
            keep(curve.id, 0., h.t, None, Some(h));
        }
        if let Some(h) = after
            && path.length - h.t > eps
        {
            keep(Id::new(), h.t, path.length, Some(h), None);
        }
        if result.is_empty() && hits.len() < 2 {
            return Err(CadError::input("no intersection divides this curve"));
        }
        path.piece(
            before.map_or(0., |h| h.t),
            after.map_or(path.length, |h| h.t),
        )
    };
    Ok(Cut {
        pieces: result,
        highlight,
    })
}

pub(super) fn extend(
    curve: &SketchCurve,
    path: Path,
    end: At,
    hits: Vec<Hit>,
    eps: f64,
) -> Result<Cut> {
    if path.closed || !matches!(end, At::Start | At::End) {
        return Err(CadError::input(
            "extend needs the start or end of a line or arc",
        ));
    }
    let start = end == At::Start;
    let mut nearest = None;
    let mut best = f64::INFINITY;
    for mut hit in hits {
        if path.contains(hit.t) {
            continue;
        }
        if start && let Some(period) = path.period() {
            hit.t -= period;
        }
        let d = if start { -hit.t } else { hit.t - path.length };
        if d > eps && d < best {
            best = d;
            nearest = Some(hit);
        }
    }
    let hit =
        nearest.ok_or_else(|| CadError::input("no intersection in the extension direction"))?;
    let geometry = if start {
        path.piece(hit.t, path.length)
    } else {
        path.piece(0., hit.t)
    };
    let highlight = if start {
        path.piece(hit.t, 0.)
    } else {
        path.piece(path.length, hit.t)
    };
    Ok(Cut {
        highlight,
        pieces: vec![Piece {
            curve: SketchCurve {
                projection: None,
                geometry,
                ..curve.clone()
            },
            start: start.then_some(hit),
            end: (!start).then_some(hit),
        }],
    })
}
