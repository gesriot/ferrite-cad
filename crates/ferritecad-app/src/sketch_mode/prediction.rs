// SPDX-License-Identifier: MIT
//! Predict the rebuild from precisely the coordinates Finish would store.
use ferritecad_document::{EditChange, Point2, Sketch, SketchGeometry};
use ferritecad_types::{ObjectId, StableEntityId};
use std::collections::{HashMap, HashSet};

const TOLERANCE_MM: f64 = 1e-6;
pub(super) fn elsewhere(lang: ferritecad_ui::Language) -> &'static str {
    crate::language::tr!(
        lang,
        "Finish would not keep the drawing as shown; the solver settles elsewhere."
    )
}

fn near(a: Point2, b: Point2) -> bool {
    (a.x - b.x).abs() <= TOLERANCE_MM && (a.y - b.y).abs() <= TOLERANCE_MM
}

pub(super) fn agrees(a: &SketchGeometry, b: &SketchGeometry) -> bool {
    use SketchGeometry::{Arc, Circle, Line, Point};
    match (a, b) {
        (
            SketchGeometry::Spline {
                points: p,
                closed: a,
            },
            SketchGeometry::Spline {
                points: q,
                closed: b,
            },
        ) => {
            a == b
                && p.len() == q.len()
                && p.iter()
                    .zip(q)
                    .all(|(u, v)| u.id == v.id && near(u.at, v.at))
        }
        (SketchGeometry::Text { at: a, text: p }, SketchGeometry::Text { at: b, text: q }) => {
            near(*a, *b) && p == q
        }
        (Point { at: a }, Point { at: b }) => near(*a, *b),
        (Line { start: a, end: e }, Line { start: b, end: f }) => near(*a, *b) && near(*e, *f),
        (
            Circle {
                center: a,
                radius: r,
            },
            Circle {
                center: b,
                radius: s,
            },
        ) => near(*a, *b) && (r - s).abs() <= TOLERANCE_MM,
        (
            Arc {
                center: a,
                radius: r,
                start_angle: s,
                end_angle: e,
            },
            Arc {
                center: b,
                radius: t,
                start_angle: u,
                end_angle: v,
            },
        ) => near(*a, *b) && (r - t).abs() <= TOLERANCE_MM && s == u && e == v,
        _ => a == b,
    }
}

fn membership_changed(a: &SketchGeometry, b: &SketchGeometry) -> bool {
    match (a, b) {
        (SketchGeometry::Spline { points: p, .. }, SketchGeometry::Spline { points: q, .. }) => {
            p.iter().map(|v| v.id).ne(q.iter().map(|v| v.id))
        }
        _ => false,
    }
}

/// The request before geometry writes: retain only surviving curve and rule identities.
pub(super) fn seed(original: Option<&Sketch>, drawing: &Sketch) -> Sketch {
    let mut seed = drawing.clone();
    for c in &mut seed.curves {
        if let Some(saved) = original.and_then(|s| s.curves.iter().find(|s| s.id == c.id)) {
            // A new point may already carry a rule. The first trial solve
            // must use the edited membership even before coordinate writes.
            if c.projection.is_none() && !membership_changed(&saved.geometry, &c.geometry) {
                c.geometry = saved.geometry.clone();
            }
        }
    }
    seed
}

fn reproduces(predicted: &Sketch, drawing: &Sketch) -> bool {
    predicted.curves.len() == drawing.curves.len()
        && predicted
            .curves
            .iter()
            .zip(&drawing.curves)
            .all(|(a, b)| a.id == b.id && agrees(&a.geometry, &b.geometry))
}

/// Follow the final rules through both stored and newly drawn curves.
fn connected_curves(drawing: &Sketch, starts: &[usize]) -> HashSet<StableEntityId> {
    let mut neighbours: HashMap<_, Vec<_>> = HashMap::new();
    for constraint in drawing
        .constraints
        .iter()
        .filter(|c| !c.rule.is_reference())
    {
        let mut curves = constraint
            .rule
            .curves()
            .into_iter()
            .chain(constraint.rule.points().into_iter().map(|p| p.curve));
        if let Some(first) = curves.next() {
            for other in curves.filter(|id| *id != first) {
                neighbours.entry(first).or_default().push(other);
                neighbours.entry(other).or_default().push(first);
            }
        }
    }
    let mut pending: Vec<_> = starts.iter().map(|&i| drawing.curves[i].id).collect();
    let mut reached = HashSet::new();
    while let Some(id) = pending.pop() {
        if reached.insert(id)
            && let Some(next) = neighbours.get(&id)
        {
            pending.extend(next);
        }
    }
    reached
}

pub(super) fn geometry_changes(
    id: ObjectId,
    original: Option<&Sketch>,
    drawing: &Sketch,
    lang: ferritecad_ui::Language,
    solve: impl FnMut(&Sketch) -> Result<Option<Sketch>, String>,
) -> Result<Vec<EditChange>, String> {
    let (_, writes) = checked_seed(original, drawing, lang, solve)?;
    Ok(writes
        .into_iter()
        .filter(|&i| drawing.curves[i].projection.is_none())
        .map(|i| EditChange::SetCurveGeometry {
            sketch: id,
            curve: drawing.curves[i].id,
            geometry: drawing.curves[i].geometry.clone(),
        })
        .collect())
}

/// Exact stored coordinates that reproduce the visible drawing on rebuild.
pub(super) fn checked_seed(
    original: Option<&Sketch>,
    drawing: &Sketch,
    lang: ferritecad_ui::Language,
    mut solve: impl FnMut(&Sketch) -> Result<Option<Sketch>, String>,
) -> Result<(Sketch, Vec<usize>), String> {
    let mut seed = seed(original, drawing);
    let first = solve(&seed)?;
    let predicted = first.as_ref().unwrap_or(&seed);
    let mut writes = Vec::new();
    for (i, (p, shown)) in predicted.curves.iter().zip(&drawing.curves).enumerate() {
        if let Some(saved) = original.and_then(|s| s.curves.iter().find(|c| c.id == shown.id))
            && (membership_changed(&saved.geometry, &shown.geometry)
                || !agrees(&p.geometry, &shown.geometry))
        {
            writes.push(i);
        }
    }
    for &i in &writes {
        seed.curves[i].geometry = drawing.curves[i].geometry.clone();
    }
    let last = if writes.is_empty() {
        first
    } else {
        solve(&seed)?
    };
    if !reproduces(last.as_ref().unwrap_or(&seed), drawing) {
        let Some(original) = original.filter(|_| !writes.is_empty()) else {
            return Err(elsewhere(lang).into());
        };
        let reached = connected_curves(drawing, &writes);
        let stored: HashSet<_> = original.curves.iter().map(|c| c.id).collect();
        let previous_count = writes.len();
        writes.clear();
        for (i, curve) in drawing.curves.iter().enumerate() {
            if reached.contains(&curve.id) && stored.contains(&curve.id) {
                seed.curves[i].geometry = curve.geometry.clone();
                writes.push(i);
            }
        }
        if writes.len() == previous_count
            || !reproduces(solve(&seed)?.as_ref().unwrap_or(&seed), drawing)
        {
            return Err(elsewhere(lang).into());
        }
    }
    Ok((seed, writes))
}
