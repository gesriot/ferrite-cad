// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::{ProjectionAngle, SheetLayout};
use ferritecad_types::Unit;

pub(super) fn defaults(unit: Unit, auto: bool) -> SheetLayout {
    SheetLayout {
        projection: if matches!(unit, Unit::Inch | Unit::Foot) {
            ProjectionAngle::Third
        } else {
            ProjectionAngle::First
        },
        auto_scale: auto,
        auto_paper: auto,
        positioned: false,
    }
}

fn cell(view: View, first: bool) -> [usize; 2] {
    let [x, y] = match view {
        View::Top => [0, 0],
        View::Isometric => [1, 0],
        View::Front => [0, 1],
        View::Right => [1, 1],
    };
    if first { [1 - x, 1 - y] } else { [x, y] }
}

pub(super) fn bounds(model: &Model) -> Bounds {
    Bounds::of(
        model
            .profiles
            .iter()
            .flat_map(|p| &p.segments)
            .flatten()
            .copied(),
    )
}

pub(super) fn arrange(
    plan: &mut DrawingSheet,
    drawing: &Drawing,
    model: &Model,
) -> Result<Vec<(View, P)>> {
    let spans = drawing
        .views
        .iter()
        .map(|v| {
            let b = Bounds::of(v.strokes.iter().flat_map(|s| s.points.iter().copied()));
            (v.view, sub(b.1, b.0).map(|d| d / drawing.scale))
        })
        .collect::<Vec<_>>();
    fit(plan, spans.iter().copied(), model)?;
    Ok(spans)
}

// Size the mesh before any triangles exist. The final placement still uses
// the ink (including axes and thread marks), just as on an existing sheet.
pub(in crate::drawing) fn mesh_scale(
    plan: &DrawingSheet,
    model: &Model,
    shapes: &[ferritecad_kernel::DrawingPart],
    kernel: &mut dyn GeometryKernel,
    context: &OperationContext,
) -> Result<f64> {
    let Some(layout) = plan.layout.filter(|l| !l.positioned) else {
        return Ok(plan.views.iter().map(|v| v.scale).fold(0., f64::max));
    };
    if !layout.auto_scale {
        return Ok(plan.views[0].scale);
    }
    let mut spans = Vec::new();
    for view in &plan.views {
        // Single native parts already have exact world spans for dimensions.
        if shapes.len() == 1
            && view.view != View::Isometric
            && let Some(size) = model.sizes.values().next()
        {
            spans.push((view.view, super::super::project(view.view, *size)));
            continue;
        }
        let mut span = [0.; 2];
        for (i, extent) in span.iter_mut().enumerate() {
            let mut lo = f64::INFINITY;
            let mut hi = f64::NEG_INFINITY;
            for part in shapes {
                context.check_cancelled()?;
                // Apply the view's linear functional to each column of
                // the instance transform. Translation moves both limits.
                let rows = part.placement.rows();
                let axis = |j: usize| super::super::project(view.view, rows.map(|r| r[j]))[i];
                let direction = ferritecad_types::Vec3::new(axis(0), axis(1), axis(2))?;
                let [a, b] = kernel.projected_bounds(part.shape, direction.normalized()?)?;
                lo = lo.min(a * direction.length() + axis(3));
                hi = hi.max(b * direction.length() + axis(3));
            }
            *extent = hi - lo;
        }
        spans.push((view.view, span));
    }
    let mut estimated = plan.clone();
    fit(&mut estimated, spans, model)?;
    Ok(estimated.views[0].scale)
}

fn fit(
    plan: &mut DrawingSheet,
    spans: impl IntoIterator<Item = (View, P)>,
    model: &Model,
) -> Result<()> {
    let Some(settings) = plan.layout.filter(|l| !l.positioned) else {
        return Ok(());
    };
    let first = settings.projection == ProjectionAngle::First;
    let mut columns = [0_f64; 3];
    let mut rows = [0_f64; 3];
    for (view, span) in spans {
        let [x, y] = cell(view, first);
        columns[x] = columns[x].max(span[0]);
        rows[y] = rows[y].max(span[1]);
    }
    let section = if plan.section.is_some() {
        let b = bounds(model);
        sub(b.1, b.0)
    } else {
        [0.; 2]
    };
    let width = columns.iter().sum::<f64>();
    let height = rows.iter().sum::<f64>();
    let count = |v: [f64; 3]| v.iter().filter(|x| **x > 0.).count() as f64;
    let fits = |[w, h]: P, scale: f64, side: bool| {
        let [dx, dy] = if side {
            [width + section[0], height.max(section[1])]
        } else {
            [width.max(section[0]), height + section[1]]
        };
        let extra = if plan.section.is_some() {
            if side { [40., 0.] } else { [0., 32.] }
        } else {
            [0.; 2]
        };
        w >= dx * scale + count(columns) * 40. + 16. + extra[0]
            && h >= dy * scale + count(rows) * 32. + 36. + extra[1]
    };
    let papers = [Paper::A4.size(), Paper::A3.size(), Paper::A2.size()];
    let explicit = [plan.size];
    let sizes = if settings.auto_paper {
        &papers[..]
    } else {
        &explicit[..]
    };
    let fixed = [plan.views[0].scale];
    let choices = if settings.auto_scale {
        &SCALES[..]
    } else {
        &fixed[..]
    };
    // Prefer a small sheet at full size or larger. Before reducing, try
    // the larger formats. Use the largest standard ratio that fits.
    let mut chosen = None;
    for &size in sizes {
        if let Some(&s) = choices
            .iter()
            .find(|&&s| fits(size, s, false) || fits(size, s, true))
            && chosen.is_none_or(|(_, old, _)| s > old)
        {
            let side = plan.section.is_some()
                && fits(size, s, true)
                && (!fits(size, s, false) || section[0] < section[1]);
            chosen = Some((size, s, side));
            if s >= 1. && (s * width >= size[0] * 0.4 || s * height >= size[1] * 0.4) {
                break;
            }
        }
    }
    let Some(([w, h], scale, side)) = chosen else {
        return Err(CadError::input(
            "Views do not fit. Reduce scale or choose a larger sheet.",
        ));
    };
    plan.size = [w, h];
    let positions = |slots: &[f64], space: f64, n: f64| {
        let gap = (space - scale * slots.iter().sum::<f64>()) / n;
        let mut cursor = 0.;
        slots
            .iter()
            .map(|&d| {
                let stride = if d > 0. { d * scale + gap } else { 0. };
                cursor += stride;
                cursor - stride / 2.
            })
            .collect::<Vec<_>>()
    };
    if side {
        columns[2] = section[0];
    } else {
        rows[2] = section[1];
    }
    let xs = positions(&columns, w, count(columns));
    let ys = positions(&rows, h - 26., count(rows));
    for v in &mut plan.views {
        let [x, y] = cell(v.view, first);
        v.center = [xs[x], ys[y] - 2.];
        v.scale = scale;
    }
    // The first pass can choose a smaller frame than the last annotation
    // fit. Its temporary anchors must be valid until reflow runs again.
    for d in &mut plan.dimensions {
        if d.automatic && (d.at[0] > w || d.at[1] > h) {
            d.at = [w / 2., h / 2.];
        }
    }
    if let Some(section) = &mut plan.section {
        section.center = if side {
            [xs[2], (h - 26.) / 2.]
        } else {
            [w / 2., ys[2] - 2.]
        };
    }
    Ok(())
}

// Merge touching coaxial spans before adding the fixed paper overrun.
pub(in crate::drawing) fn axes(strokes: &mut Vec<super::super::Stroke>) {
    let mut spans: Vec<(P, P)> = vec![];
    strokes.retain(|s| {
        if s.kind != LineKind::Center {
            return true;
        }
        let mut a = s.points[0];
        let mut b = s.points[1];
        let Some(u) = unit(sub(b, a)) else {
            return false;
        };
        let mut i = 0;
        while i < spans.len() {
            let (c, d) = spans[i];
            let t = dot(sub(c, a), u);
            let r = dot(sub(d, a), u);
            if [c, d]
                .into_iter()
                .all(|p| dot(sub(p, a), perp(u)).abs() < 1e-6)
                && t.min(r) <= norm(sub(b, a)) + 1e-6
                && t.max(r) >= -1e-6
            {
                b = step(a, u, norm(sub(b, a)).max(t).max(r));
                a = step(a, u, 0_f64.min(t).min(r));
                spans.swap_remove(i);
                i = 0;
            } else {
                i += 1;
            }
        }
        spans.push((a, b));
        false
    });
    for (a, b) in spans {
        let u = unit(sub(b, a)).expect("nonempty span");
        strokes.push(super::super::Stroke {
            kind: LineKind::Center,
            points: vec![step(a, u, -2.5), step(b, u, 2.5)],
        });
    }
}

const SCALES: [f64; 18] = [
    50., 20., 10., 5., 2., 1., 0.5, 0.2, 0.1, 0.05, 0.02, 0.01, 0.005, 0.002, 0.001, 0.0005,
    0.0002, 0.0001,
];

impl Sheet {
    /// Retry with more paper at the current ratio before reducing it.
    /// Keep positioned views and manual labels fixed on the paper.
    pub(super) fn fit_annotations(&mut self) -> Result<()> {
        let Err(error) = self.reflow() else {
            return Ok(());
        };
        if self.plan.layout.is_none_or(|l| l.positioned)
            || !self.model.pipes.is_empty()
            || !self.plan.notes.is_empty()
        {
            // Moving a view would detach the tip of a paper note.
            for size in [Paper::A3.size(), Paper::A2.size()] {
                if size[0] > self.plan.size[0] {
                    let mut candidate = self.clone();
                    candidate.plan.size = size;
                    if let Some(layout) = &mut candidate.plan.layout {
                        layout.positioned = true;
                    }
                    if candidate.reflow().is_ok() {
                        Arc::make_mut(&mut candidate.drawing).size = size;
                        *self = candidate;
                        return Ok(());
                    }
                }
            }
            return Err(error);
        }
        let settings = self.plan.layout.expect("arranged sheet");
        let original = self.plan.views[0].scale;
        let scales = std::iter::once(original).chain(SCALES.into_iter().filter(|&s| s < original));
        for scale in scales {
            for paper in [Paper::A4, Paper::A3, Paper::A2] {
                let size = paper.size();
                if size[0] < self.plan.size[0] || (size == self.plan.size && scale == original) {
                    continue;
                }
                let mut plan = self.plan.clone();
                plan.size = size;
                plan.views[0].scale = scale;
                plan.layout = Some(SheetLayout {
                    auto_scale: false,
                    auto_paper: false,
                    ..settings
                });
                if fit(&mut plan, self.spans.iter().copied(), &self.model).is_err() {
                    continue;
                }
                let mut candidate = self.clone();
                candidate.plan = plan;
                candidate.plan.layout = Some(settings);
                let drawing = Arc::make_mut(&mut candidate.drawing);
                drawing.size = size;
                let mut picks = BTreeMap::new();
                let mut valid = true;
                for v in &mut drawing.views {
                    let to = candidate
                        .plan
                        .views
                        .iter()
                        .find(|l| l.view == v.view)
                        .expect("view")
                        .center;
                    let ratio = scale / original;
                    for stroke in &mut v.strokes {
                        for p in &mut stroke.points {
                            *p = step(to, sub(*p, v.center), ratio);
                        }
                        // Overrun is always 2.5 mm on paper, at every scale.
                        if stroke.kind == LineKind::Center
                            && let [a, b] = stroke.points.as_mut_slice()
                            && let Some(u) = unit(sub(*b, *a))
                        {
                            *a = step(*a, u, -2.5 * (1. - ratio));
                            *b = step(*b, u, 2.5 * (1. - ratio));
                        }
                    }
                    let extent =
                        Bounds::of(v.strokes.iter().flat_map(|s| s.points.iter().copied()));
                    valid &= extent.fits(size);
                    candidate.bounds.insert(v.view, extent);
                    v.center = to;
                    v.caption = [to[0], extent.1[1] + 5.];
                    let place = |[x, y]: P| step(to, [x - v.midpoint[0], v.midpoint[1] - y], scale);
                    for (&t, s) in &self.model.members {
                        if let Some(pick) = s.pick(t, v.view, place, scale) {
                            picks.insert((v.view, t), pick);
                        }
                    }
                }
                candidate.picks = Arc::new(picks);
                if valid && candidate.reflow().is_ok() && candidate.plan.validate().is_ok() {
                    *self = candidate;
                    return Ok(());
                }
            }
        }
        Err(error)
    }
}
