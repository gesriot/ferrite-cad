// SPDX-License-Identifier: MIT
use super::{LineKind, Options, View};
use ferritecad_kernel::{DrawingLine, OperationContext};
use ferritecad_types::{CadError, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;

#[derive(Debug, Clone)]
pub struct Drawing {
    pub omissions: Vec<super::Omission>,
    pub size: [f64; 2],
    pub scale: f64,
    pub views: Vec<Projection>,
}
#[derive(Debug, Clone)]
pub struct Projection {
    pub view: View,
    pub(super) midpoint: [f64; 2],
    pub(super) center: [f64; 2],
    pub caption: [f64; 2],
    pub strokes: Vec<Stroke>,
}
#[derive(Debug, Clone)]
pub struct Stroke {
    pub kind: LineKind,
    /// Sheet mm, with the origin at top left.
    pub points: Vec<[f64; 2]>,
}

impl Projection {
    pub fn name(&self) -> &'static str {
        match self.view {
            View::Front => "Front",
            View::Top => "Top",
            View::Right => "Right",
            View::Isometric => "Isometric",
        }
    }
}

// Coincident near and far edges project to the same ink. Round well below
// modelling tolerance before comparing endpoints or joining dash patterns.
type Point = [i64; 2];
const GRID: f64 = 1e8;
fn key(p: [f64; 2]) -> Result<Point> {
    if p.iter()
        .any(|v| !v.is_finite() || v.abs() > i64::MAX as f64 / GRID)
    {
        return Err(CadError::input("drawing coordinate out of range"));
    }
    Ok(p.map(|v| (v * GRID).round() as i64))
}
fn point(p: Point) -> [f64; 2] {
    p.map(|v| v as f64 / GRID)
}

fn chains(
    lines: Vec<DrawingLine>,
    opts: &Options,
    context: &OperationContext,
    report: impl Fn(f64),
) -> Result<Vec<Stroke>> {
    use LineKind::*;
    let styles = [Visible, Smooth, Hidden, SmoothHidden, Thread];
    let mut edges = BTreeMap::new();
    let mut centers = BTreeSet::new();
    let mut aligned = BTreeMap::<_, Vec<_>>::new();
    for (i, line) in lines.into_iter().enumerate() {
        if i % 1024 == 0 {
            context.check_cancelled()?;
        }
        if (!opts.hidden && matches!(line.kind, Hidden | SmoothHidden))
            || (!opts.smooth && matches!(line.kind, Smooth | SmoothHidden))
        {
            continue;
        }
        let (mut a, mut b) = (key(line.start)?, key(line.end)?);
        if a == b {
            continue;
        }
        if b < a {
            std::mem::swap(&mut a, &mut b);
        }
        if line.kind == Center {
            centers.insert((a, b));
            continue;
        }
        let rank = styles
            .iter()
            .position(|k| *k == line.kind)
            .expect("line style");
        if let Some(axis) = (0..2).find(|&j| a[j] == b[j]) {
            let events = aligned.entry((axis, a[axis])).or_default();
            events.push((a[1 - axis], rank, 1));
            events.push((b[1 - axis], rank, -1));
        } else {
            edges
                .entry((a, b))
                .and_modify(|r: &mut usize| *r = (*r).min(rank))
                .or_insert(rank);
        }
    }
    // A silhouette can cover only part of a far edge.
    for ((axis, fixed), mut events) in aligned {
        context.check_cancelled()?;
        events.sort_unstable();
        let at = |value| {
            if axis == 0 {
                [fixed, value]
            } else {
                [value, fixed]
            }
        };
        let mut active = [0i64; 5];
        let mut last = events[0].0;
        for (x, rank, delta) in events {
            if x != last
                && let Some(r) = active.iter().position(|n| *n > 0)
            {
                edges.insert((at(last), at(x)), r);
            }
            active[rank] += delta;
            last = x;
        }
    }
    report(0.3);
    let mut adjacency = BTreeMap::<_, BTreeSet<_>>::new();
    for (i, ((a, b), rank)) in edges.into_iter().enumerate() {
        if i % 1024 == 0 {
            context.check_cancelled()?;
        }
        adjacency.entry((rank, a)).or_default().insert(b);
        adjacency.entry((rank, b)).or_default().insert(a);
    }
    report(0.6);
    let mut strokes = Vec::new();
    while let Some((&(rank, start), _)) = adjacency.first_key_value() {
        context.check_cancelled()?;
        let mut path = vec![point(start)];
        let mut current = start;
        while let Some(neighbors) = adjacency.get_mut(&(rank, current)) {
            let next = neighbors.pop_first().expect("nonempty");
            if neighbors.is_empty() {
                adjacency.remove(&(rank, current));
            }
            let back = adjacency.get_mut(&(rank, next)).expect("reverse edge");
            back.remove(&current);
            if back.is_empty() {
                adjacency.remove(&(rank, next));
            }
            if path.len() % 1024 == 0 {
                context.check_cancelled()?;
            }
            path.push(point(next));
            current = next;
            if current == start {
                break;
            }
        }
        strokes.push(Stroke {
            kind: styles[rank],
            points: path,
        });
    }
    strokes.extend(centers.into_iter().map(|(a, b)| Stroke {
        kind: Center,
        points: vec![point(a), point(b)],
    }));
    Ok(strokes)
}

impl Drawing {
    pub(super) fn layout(
        options: &Options,
        views: Vec<(View, Vec<DrawingLine>)>,
        saved_sheet: bool,
        context: &OperationContext,
    ) -> Result<Self> {
        let size = options.paper.size();
        // Keep document strokes in model millimetres until the final
        // placement. Using a provisional ratio here makes the same view
        // round differently for automatic and explicit scales.
        let scale = if saved_sheet { 1. } else { options.scale };
        // Third-angle projection. Collapse empty rows and columns.
        let cell = |view| match view {
            View::Top => [0, 0],
            View::Isometric => [1, 0],
            View::Front => [0, 1],
            View::Right => [1, 1],
        };
        let mut slots = [[0.; 2]; 2];
        let mut placed = Vec::new();
        let count = views.len();
        for (index, (view, lines)) in views.into_iter().enumerate() {
            let report = |fraction: f64| {
                context
                    .progress()
                    .report(0.8 + 0.15 * (index as f64 + fraction) / count as f64);
            };
            report(0.);
            let strokes = chains(lines, options, context, report)?;
            let mut min = [f64::INFINITY; 2];
            let mut max = [f64::NEG_INFINITY; 2];
            for p in strokes.iter().flat_map(|s| &s.points) {
                for i in 0..2 {
                    min[i] = min[i].min(p[i]);
                    max[i] = max[i].max(p[i]);
                }
            }
            if strokes.is_empty() {
                return Err(CadError::input("The selected view has no edges."));
            }
            for i in 0..2 {
                let slot = &mut slots[i][cell(view)[i]];
                *slot = f64::max(*slot, (max[i] - min[i]) * scale + [12., 20.][i]);
            }
            placed.push((
                view,
                strokes,
                [min[0].midpoint(max[0]), min[1].midpoint(max[1])],
            ));
        }
        let mut centers = [[0.; 2]; 2];
        for i in 0..2 {
            let [a, b] = slots[i];
            let space = size[i] - a - b;
            if (!saved_sheet && space < 0.) || !space.is_finite() {
                return Err(CadError::input(
                    "Views do not fit. Choose a smaller scale, fewer views or a larger sheet.",
                ));
            }
            let gap = if a > 0. && b > 0. { space / 2. } else { space };
            centers[i] = [(a + gap) / 2., size[i] - (b + gap) / 2.];
        }
        let views = placed
            .into_iter()
            .map(|(view, mut strokes, mid)| {
                let [col, row] = cell(view);
                let x = centers[0][col];
                let y = centers[1][row];
                for p in strokes.iter_mut().flat_map(|s| &mut s.points) {
                    *p = [
                        x + (p[0] - mid[0]) * scale,
                        y - 4. - (p[1] - mid[1]) * scale,
                    ];
                }
                if !saved_sheet {
                    super::dimensions::layout::axes(&mut strokes);
                }
                Projection {
                    view,
                    midpoint: mid,
                    center: [x, y - 4.],
                    caption: [x, y + slots[1][row] * 0.5 - 6.],
                    strokes,
                }
            })
            .collect();
        Ok(Self {
            size,
            scale,
            views,
            omissions: vec![],
        })
    }

    pub fn svg(&self, context: &OperationContext) -> Result<String> {
        let [w, h] = self.size;
        let mut svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}mm" height="{h}mm" viewBox="0 0 {w} {h}">
<style>
path{{fill:none;stroke:#14191c;stroke-width:.35;stroke-linejoin:round}}
.hidden,.smooth-hidden{{stroke-width:.2;stroke-dasharray:2 1}}
.smooth,.smooth-hidden{{stroke:#64696b;stroke-width:.18}}
.center{{stroke-width:.18;stroke-dasharray:6 1 1 1}}
text{{font:3.5px sans-serif;text-anchor:middle}}
</style>
"#
        );
        if !self.omissions.is_empty() {
            writeln!(
                svg,
                r#"<text x="{}" y="4">Incomplete drawing – omitted STEP definitions: {}</text>"#,
                w / 2.,
                self.omissions.len()
            )
            .expect("writing to String");
        }
        for view in &self.views {
            let [x, y] = view.caption;
            let name = view.name();
            writeln!(
                svg,
                r#"<g id="{name}"><text x="{x:.6}" y="{y:.6}">{name}</text>"#
            )
            .expect("writing to String");
            for stroke in &view.strokes {
                context.check_cancelled()?;
                let style = match stroke.kind {
                    LineKind::Visible => "visible",
                    LineKind::Hidden => "hidden",
                    LineKind::Smooth => "smooth",
                    LineKind::SmoothHidden => "smooth-hidden",
                    LineKind::Center => "center",
                    LineKind::Thread => "thread smooth",
                };
                write!(svg, r#"<path class="{style}" d=""#).expect("writing to String");
                for (i, [x, y]) in stroke.points.iter().enumerate() {
                    let op = if i == 0 { 'M' } else { 'L' };
                    write!(svg, "{op}{x:.8} {y:.8}").expect("writing to String");
                }
                svg.push_str("\"/>\n");
            }
            svg.push_str("</g>\n");
        }
        svg.push_str("</svg>\n");
        Ok(svg)
    }
}
