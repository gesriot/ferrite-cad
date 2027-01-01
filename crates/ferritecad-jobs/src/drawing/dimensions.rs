// SPDX-License-Identifier: MIT
//! Dimension values live only in a reading of one revision.
use super::{
    Drawing, LineKind, Options, Paper, Pick, View, project_document,
    supports::{Callout, Model},
};
use ferritecad_document::{
    DimensionKind as Kind, Document, DrawingSheet, DrawingTarget, EntityKind, SheetDimension,
    SheetView,
};
use ferritecad_kernel::{GeometryKernel, OperationContext};
use ferritecad_types::{CadError, ObjectId, Result, Unit, display_value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

mod clearance;
mod coverage;
mod detail;
mod features;
mod pattern;
pub use coverage::Omission as DimensionOmission;
pub(super) mod layout;
mod section;
use ferritecad_document::{ProjectionAngle, SheetLayout, Tolerance};

type P = [f64; 2];
fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn step(a: P, u: P, t: f64) -> P {
    [a[0] + u[0] * t, a[1] + u[1] * t]
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn perp([x, y]: P) -> P {
    [-y, x]
}
fn norm(a: P) -> f64 {
    a[0].hypot(a[1])
}
fn unit(a: P) -> Option<P> {
    let d = norm(a);
    (d > 1e-8).then(|| a.map(|x| x / d))
}
fn number(v: f64, places: usize) -> String {
    format!("{v:.places$}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .replace('.', ",")
}

#[derive(Debug, Clone)]
pub struct Ink {
    pub points: Vec<P>,
    pub width: f64,
    pub dash: &'static [f64],
    pub fill: bool,
}
impl Ink {
    fn line(a: P, b: P) -> Self {
        Self {
            points: vec![a, b],
            width: 0.18,
            dash: &[],
            fill: false,
        }
    }
    fn arrow(tip: P, dir: P) -> Self {
        let end = step(tip, dir, 3.);
        Self {
            points: vec![tip, step(end, perp(dir), 0.4), step(end, perp(dir), -0.4)],
            fill: true,
            ..Self::line(tip, end)
        }
    }
}

#[derive(Debug, Clone)]
pub struct Label {
    pub text: String,
    pub at: P,
    pub height: f64,
    pub angle: f64,
    pub missing: bool,
}
impl Label {
    fn new(at: P, text: impl Into<String>, height: f64) -> Self {
        Self {
            at,
            text: text.into(),
            height,
            angle: 0.,
            missing: false,
        }
    }
    pub fn width(&self) -> f64 {
        self.text.chars().count() as f64 * self.height * 0.8
    }
    fn bounds(&self) -> Bounds {
        let (s, c) = self.angle.sin_cos();
        let w = self.width() / 2. + 1.;
        let h = self.height / 2. + 1.;
        let r = [w * c.abs() + h * s.abs(), w * s.abs() + h * c.abs()];
        Bounds(sub(self.at, r), step(self.at, r, 1.))
    }
}
#[derive(Debug, Clone)]
pub struct Annotation {
    pub label: Label,
    pub lines: Vec<Ink>,
    /// Model millimetres or radians, never paper distances.
    pub value: Option<f64>,
}
impl Annotation {
    fn leader(&mut self, tip: P) {
        let [x, y] = self.label.at;
        let w = self.label.width() * 0.5;
        let end = [
            x + (tip[0] - x).signum() * w,
            if tip[1] < y - 2.5 && (tip[0] - x).abs() <= w {
                y - 2.5
            } else {
                y + 2.5
            },
        ];
        let dir = unit(sub(end, tip)).unwrap_or([1., 0.]);
        self.lines.extend([
            Ink::line(tip, end),
            Ink::arrow(tip, dir),
            Ink::line([x - w, end[1]], [x + w, end[1]]),
        ]);
    }
    fn linear(&mut self, a: P, b: P, along: P) {
        let n = perp(along);
        let at = self.label.at;
        let project = |p| step(at, along, dot(sub(p, at), along));
        let (l, r) = (project(a), project(b));
        let u = unit(sub(r, l)).unwrap_or(along);
        for (point, end) in [(a, l), (b, r)] {
            if let Some(dir) = unit(sub(end, point)) {
                self.lines
                    .push(Ink::line(step(point, dir, 0.8), step(end, dir, 1.5)));
            }
        }
        let outside = norm(sub(l, r)) < 8.;
        let ext: f64 = if outside { 4. } else { 0. };
        self.lines.push(Ink::line(
            step(l, u, (-ext).min(dot(sub(at, l), u))),
            step(r, u, ext.max(dot(sub(at, r), u))),
        ));
        let dir = if outside { u.map(|x| -x) } else { u };
        self.lines
            .extend([Ink::arrow(l, dir), Ink::arrow(r, dir.map(|x| -x))]);
        self.label.angle = along[1].atan2(along[0]);
        if self.label.angle > std::f64::consts::FRAC_PI_2 - 1e-9 {
            self.label.angle -= std::f64::consts::PI
        }
        if self.label.angle < -std::f64::consts::FRAC_PI_2 - 1e-9 {
            self.label.angle += std::f64::consts::PI
        }
        self.label.at = step(
            at,
            n,
            if n[1] > 1e-8 || (n[1].abs() < 1e-8 && n[0] > 0.) {
                -2.6
            } else {
                2.6
            },
        );
    }
    fn angular(&mut self, a: P, u: P, b: P, mut v: P) -> Option<f64> {
        if dot(u, v) < 0. {
            v = v.map(|x| -x)
        }
        let cross = dot(perp(u), v);
        if cross.abs() < 1e-8 {
            return None;
        }
        let origin = step(a, u, dot(sub(b, a), perp(v)) / dot(u, perp(v)));
        let radius = norm(sub(self.label.at, origin)).max(6.);
        let sign = dot(sub(self.label.at, origin), step(u, v, 1.)).signum();
        let start = u[1].atan2(u[0]) + if sign < 0. { std::f64::consts::PI } else { 0. };
        let sweep = cross.atan2(dot(u, v));
        let point = |t: f64| {
            let a = start + sweep * t;
            step(origin, [a.cos(), a.sin()], radius)
        };
        self.lines.push(Ink {
            points: (0..=48).map(|i| point(f64::from(i) / 48.)).collect(),
            ..Ink::line(a, b)
        });
        for (p, t) in [(a, 0.), (b, 1.)] {
            let end = point(t);
            self.lines.push(Ink::line(p, end));
            self.lines.push(Ink::arrow(
                end,
                unit(sub(point(t + (0.5 - t) * 0.02), end))?,
            ));
        }
        self.lines
            .push(Ink::line(point(0.5), step(self.label.at, [0., 1.], 2.5)));
        Some(sweep.abs())
    }
}

#[derive(Debug, Clone, Copy)]
struct Bounds(P, P);
impl Bounds {
    fn of(points: impl Iterator<Item = P>) -> Self {
        points.fold(
            Self([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]),
            |mut b, p| {
                for (i, x) in p.into_iter().enumerate() {
                    b.0[i] = b.0[i].min(x);
                    b.1[i] = b.1[i].max(x)
                }
                b
            },
        )
    }
    fn overlaps(self, b: Self) -> bool {
        (0..2).all(|i| self.0[i] < b.1[i] + 1. && b.0[i] < self.1[i] + 1.)
    }
    fn fits(self, [w, h]: P) -> bool {
        self.0[0] > 6. && self.1[0] < w - 6. && self.0[1] > 6. && self.1[1] < h - 29.
    }
    fn mid(self) -> P {
        std::array::from_fn(|i| self.0[i].midpoint(self.1[i]))
    }
}

#[derive(Debug)]
pub struct Page {
    pub size: P,
    pub lines: Vec<Ink>,
    pub labels: Vec<Label>,
    pub dimensions: Vec<Annotation>,
}
impl Page {
    pub fn lines(&self) -> impl Iterator<Item = &Ink> {
        self.lines
            .iter()
            .chain(self.dimensions.iter().flat_map(|d| &d.lines))
    }
    pub fn labels(&self) -> impl Iterator<Item = &Label> {
        self.labels
            .iter()
            .chain(self.dimensions.iter().map(|d| &d.label))
    }
}

#[derive(Debug, Clone)]
pub struct Sheet {
    pub plan: DrawingSheet,
    pub drawing: Arc<Drawing>,
    pub picks: Arc<BTreeMap<(View, DrawingTarget), Pick>>,
    model: Arc<Model>,
    source: ferritecad_types::ContentHash,
    length: Unit,
    angle: Unit,
    date: String,
    size_name: Option<String>,
    bounds: BTreeMap<View, Bounds>,
    spans: Vec<(View, P)>,
}
impl Sheet {
    pub fn read<K: GeometryKernel>(
        doc: &Document,
        new: &Options,
        open: impl FnOnce() -> Result<K>,
        context: &OperationContext,
    ) -> Result<Self> {
        Self::compose(
            doc,
            new,
            doc.drawing_sheet()?,
            layout::defaults(doc.meta().display_length_unit, false),
            open,
            context,
        )
    }

    pub fn defaults(doc: &Document) -> SheetLayout {
        layout::defaults(doc.meta().display_length_unit, true)
    }

    /// Preview or validate a proposed plan before it goes to the edit worker.
    pub fn compose<K: GeometryKernel>(
        doc: &Document,
        new: &Options,
        saved: Option<DrawingSheet>,
        defaults: SheetLayout,
        open: impl FnOnce() -> Result<K>,
        context: &OperationContext,
    ) -> Result<Self> {
        Self::compose_with(
            doc,
            new,
            saved,
            defaults,
            context,
            |options, model, plan| {
                project_document(doc, options, open, context, Some((model, plan)))
            },
        )
    }

    /// Use the matching accepted revision on its owning kernel thread.
    pub fn compose_live(
        doc: &Document,
        new: &Options,
        saved: Option<DrawingSheet>,
        defaults: SheetLayout,
        built: &ferritecad_eval::RebuildResult,
        kernel: &mut dyn GeometryKernel,
        context: &OperationContext,
    ) -> Result<Self> {
        Self::compose_with(
            doc,
            new,
            saved,
            defaults,
            context,
            |options, model, plan| {
                super::project_built(doc, options, built, kernel, context, Some((model, plan)))
            },
        )
    }

    fn compose_with(
        doc: &Document,
        new: &Options,
        saved: Option<DrawingSheet>,
        defaults: SheetLayout,
        context: &OperationContext,
        project: impl FnOnce(&Options, &mut Model, &DrawingSheet) -> Result<Drawing>,
    ) -> Result<Self> {
        context.check_cancelled()?;
        if saved.as_ref().is_some_and(|s| s.views.is_empty()) {
            return Err(CadError::input("Add a view first."));
        }

        let options = if let Some(s) = &saved {
            Options {
                bodies: s.bodies.clone(),
                views: s.views.iter().map(|v| v.view).collect(),
                scale: s.views.iter().map(|v| v.scale).fold(0., f64::max),
                paper: Paper::A2,
                hidden: s.hidden,
                smooth: s.smooth,
            }
        } else {
            new.clone()
        };
        let mut model = Model {
            cut: saved.as_ref().and_then(|s| s.section),
            mass: Some(0.),
            ..Default::default()
        };
        if options.views.is_empty() || !options.scale.is_finite() || options.scale <= 0. {
            return Err(CadError::input("Choose a view and a positive scale."));
        }
        let fresh = saved.is_none();
        let mut plan = saved.unwrap_or_else(|| DrawingSheet {
            id: ObjectId::new(),
            title: String::new(),
            size: options.paper.size(),
            bodies: options.bodies.clone(),
            hidden: options.hidden,
            smooth: options.smooth,
            views: options
                .views
                .iter()
                .map(|&view| SheetView {
                    view,
                    scale: options.scale,
                    center: [0.; 2],
                })
                .collect(),
            dimensions: vec![],
            layout: Some(defaults),
            section: None,
            notes: vec![],
            conditions: String::new(),
        });
        let mut drawing = project(&options, &mut model, &plan)?;
        if !drawing.omissions.is_empty() {
            return Err(CadError::input(
                "Repair omitted STEP parts before dimensioning.",
            ));
        }
        if fresh {
            plan.title = model.names.join(" + ").chars().take(120).collect();
            for (entry, view) in plan.views.iter_mut().zip(&drawing.views) {
                entry.center = [view.center[0], view.center[1] - 9.];
            }
        }
        let spans = layout::arrange(&mut plan, &drawing, &model)?;
        plan.validate()?;
        drawing.size = plan.size;
        let mut picks = BTreeMap::new();
        let mut bounds = BTreeMap::new();
        for v in &mut drawing.views {
            let location = plan
                .views
                .iter()
                .find(|p| p.view == v.view)
                .expect("requested projection");
            let center = location.center;
            for p in v.strokes.iter_mut().flat_map(|s| &mut s.points) {
                *p = step(center, sub(*p, v.center), location.scale / drawing.scale);
            }
            layout::axes(&mut v.strokes);
            let extent = Bounds::of(v.strokes.iter().flat_map(|s| s.points.iter().copied()));
            if !extent.fits(plan.size) || bounds.values().any(|b| extent.overlaps(*b)) {
                return Err(CadError::input(
                    "Views overlap or cross the drawing frame. Reduce scale or use a larger sheet.",
                ));
            }
            v.center = center;
            v.caption = [center[0], extent.1[1] + 5.];
            bounds.insert(v.view, extent);
            let place = |[x, y]: P| {
                step(
                    center,
                    [x - v.midpoint[0], v.midpoint[1] - y],
                    location.scale,
                )
            };
            // Keep the bends intact. The generic symmetry axes above are straight.
            for pipe in &mut model.pipes {
                for span in &pipe.spans {
                    let points: Vec<_> = span
                        .iter()
                        .map(|&p| place(super::project(v.view, p)))
                        .collect();
                    let length = points
                        .windows(2)
                        .map(|w| norm(sub(w[0], w[1])))
                        .sum::<f64>();
                    if length < 1e-7 {
                        continue;
                    }
                    if pipe.leader.is_none_or(|(len, _)| length > len) {
                        let k = points.len() / 2;
                        let mid = if points.len().is_multiple_of(2) {
                            step(points[k - 1], sub(points[k], points[k - 1]), 0.5)
                        } else {
                            points[k]
                        };
                        pipe.leader = Some((length, mid));
                    }
                    v.strokes.push(super::Stroke {
                        kind: LineKind::Center,
                        points,
                    });
                }
            }
            for (&target, s) in &model.members {
                context.check_cancelled()?;
                if let Some(pick) = s.pick(target, v.view, place, location.scale) {
                    picks.insert((v.view, target), pick);
                }
            }
        }
        let mut sheet = Self {
            drawing: Arc::new(drawing),
            plan,
            model: Arc::new(model),
            source: doc.model_without_drawing()?,
            picks: Arc::new(picks),
            bounds,
            spans,
            length: doc.meta().display_length_unit,
            angle: doc.meta().display_angle_unit,
            size_name: doc.sizes()?.map(|t| t.active),
            date: ferritecad_document::local_date(&doc.meta().modified_at).unwrap_or_default(),
        };
        if let Some(b) = sheet.section_bounds()
            && (!b.fits(sheet.plan.size) || sheet.bounds.values().any(|v| b.overlaps(*v)))
        {
            return Err(CadError::input(
                "Move the section inside the frame and away from the views.",
            ));
        }
        sheet.fit_annotations()?;
        context.check_cancelled()?;
        context.progress().report(1.);
        Ok(sheet)
    }

    /// Reuse the measured supports, picks and placed strokes only for
    /// annotation changes. Recheck the snapshot even across undo and redo.
    pub fn reannotate(&self, doc: &Document, plan: &DrawingSheet) -> Result<Option<Self>> {
        let old = &self.plan;
        if old.views != plan.views
            || old.section != plan.section
            || old.size != plan.size
            || old.layout != plan.layout
            || old.bodies != plan.bodies
            || old.hidden != plan.hidden
            || old.smooth != plan.smooth
            || self.source != doc.model_without_drawing()?
        {
            return Ok(None);
        }
        plan.validate()?;
        let mut next = self.clone();
        next.plan = plan.clone();
        next.date = ferritecad_document::local_date(&doc.meta().modified_at).unwrap_or_default();
        next.reflow()?;
        Ok(Some(next))
    }

    pub fn on_section(&self, at: P) -> bool {
        self.section_bounds()
            .is_some_and(|b| (0..2).all(|i| (b.0[i] - 3. ..=b.1[i] + 3.).contains(&at[i])))
    }

    /// Return a proposed placement. Manual dimensions follow their view.
    /// Automatic dimensions are laid out afresh when composing the sheet.
    pub fn moved_view(&self, source: View, delta: P) -> DrawingSheet {
        let mut plan = self.plan.clone();
        if let Some(layout) = &mut plan.layout {
            layout.positioned = true;
        }
        for view in &mut plan.views {
            let shift = match (source, view.view) {
                (a, b) if a == b => delta,
                (View::Front, View::Top) | (View::Top, View::Front) => [delta[0], 0.],
                (View::Front, View::Right) | (View::Right, View::Front) => [0., delta[1]],
                _ => continue,
            };
            view.center = step(view.center, shift, 1.);
            for d in &mut plan.dimensions {
                if d.view == view.view && !d.automatic {
                    d.at = step(d.at, shift, 1.);
                }
            }
        }
        plan
    }

    pub fn check_positions(&self, plan: &DrawingSheet) -> Result<()> {
        let center = |v: View| plan.views.iter().find(|p| p.view == v).map(|p| p.center);
        if let Some(front) = center(View::Front) {
            let first = plan
                .layout
                .is_some_and(|l| l.projection == ProjectionAngle::First);
            if center(View::Right).is_some_and(|r| (r[0] < front[0]) != first)
                || center(View::Top).is_some_and(|t| (t[1] > front[1]) != first)
            {
                return Err(CadError::input(
                    "Keep the top and right views in projection order.",
                ));
            }
        }
        Ok(())
    }

    pub fn view_at(&self, at: P) -> Option<View> {
        self.bounds
            .iter()
            .find(|(_, b)| (0..2).all(|i| (b.0[i] - 3. ..=b.1[i] + 3.).contains(&at[i])))
            .map(|(&v, _)| v)
    }

    pub fn result(&self, body: ObjectId) -> Option<ObjectId> {
        self.model.results.get(&body).copied()
    }

    fn length(&self, v: f64) -> String {
        let places = match self.length {
            Unit::Millimeter => 2,
            Unit::Centimeter => 3,
            Unit::Meter => 5,
            _ => 4,
        };
        number(display_value(v, self.length), places)
    }

    /// Both hover and placement resolve the same named pair. A first
    /// pick must have at least one measurable partner in this view.
    pub fn can_distance(&self, first: Option<&Pick>, candidate: &Pick) -> bool {
        if let Some(p) = first {
            self.distance(p, candidate).is_some()
        } else {
            self.picks
                .values()
                .any(|q| self.distance(candidate, q).is_some())
        }
    }

    fn distance(&self, p: &Pick, q: &Pick) -> Option<(P, P, P, f64)> {
        if p.view != q.view || p.target == q.target {
            return None;
        }
        let support = |p: &Pick| {
            let at = p.path[0];
            if let Some(direction) = p.plane_direction {
                Some((p.center.unwrap_or(at), Some(direction)))
            } else if p.radius.is_some() {
                Some((p.center?, None))
            } else if p.straight || p.target.name.kind == EntityKind::Face {
                Some((at, Some(unit(sub(*p.path.last()?, at))?)))
            } else {
                None
            }
        };
        let ((l, u), (r, v)) = (support(p)?, support(q)?);
        if let (Some(u), Some(v)) = (u, v)
            && dot(perp(u), v).abs() > 1e-8
        {
            return None;
        }
        let dir = if let Some(line) = u.or(v) {
            perp(line)
        } else {
            unit(sub(r, l))?
        };
        if dot(dir, sub(r, l)).abs() <= 1e-8 {
            return None;
        }
        let value = self.model.members.get(&p.target)?.separation(
            self.model.members.get(&q.target)?,
            p.view,
            p.target.body == q.target.body,
            u.is_none() || v.is_none(),
        )?;
        (value.is_finite() && value > 1e-8).then_some((l, r, dir, value))
    }

    pub fn measure(&self, d: &SheetDimension) -> Option<Annotation> {
        let target = *d.targets.first()?;
        let s = self.model.members.get(&target)?;
        let p = self.picks.get(&(d.view, target))?;
        let mut a = Annotation {
            label: Label::new(d.at, "", 3.5),
            lines: vec![],
            value: None,
        };
        let mut leader = None;
        let value = match d.kind {
            Kind::Length => {
                let length = s.length?;
                let end = *p.path.last()?;
                if let Some((leg, n)) = self.chamfer(p) {
                    let count = if n > 1 {
                        format!("{n} × ")
                    } else {
                        String::new()
                    };
                    a.label.text = format!("{count}{} × 45°", self.length(leg));
                    leader = Some(step(p.path[0], sub(end, p.path[0]), 0.5));
                } else if s.straight {
                    a.linear(p.path[0], end, unit(sub(end, p.path[0]))?);
                } else {
                    a.label.text = format!("L {}", self.length(length));
                    leader = Some(p.path[p.path.len() / 2]);
                }
                length
            }
            Kind::Radius | Kind::Diameter | Kind::Hole => {
                let r = s.radius?;
                let size = if d.kind == Kind::Radius { r } else { 2. * r };
                let center = if d.kind == Kind::Hole && d.targets.len() > 1 {
                    d.targets
                        .iter()
                        .filter_map(|&t| self.picks.get(&(d.view, t))?.center)
                        .min_by(|l, r| norm(sub(*l, d.at)).total_cmp(&norm(sub(*r, d.at))))?
                } else {
                    p.center?
                };
                let tip = if let Some(radius) = p.radius.filter(|_| s.full) {
                    step(center, unit(sub(d.at, center))?, radius)
                } else if matches!(s.callout, Some(Callout::Thread { external: true, .. })) {
                    let v = self.plan.views.iter().find(|v| v.view == d.view)?;
                    let end = *p.path.last()?;
                    let mid = step(center, sub(end, center), 0.5);
                    let normal = perp(unit(sub(end, center))?);
                    step(
                        mid,
                        normal,
                        r * v.scale * dot(sub(d.at, mid), normal).signum(),
                    )
                } else {
                    *p.path
                        .iter()
                        .min_by(|a, b| norm(sub(**a, d.at)).total_cmp(&norm(sub(**b, d.at))))?
                };
                a.label.text = match d.kind {
                    Kind::Radius => {
                        let n = if d.automatic { self.arcs(p).len() } else { 1 };
                        let count = if n > 1 {
                            format!("{n} × ")
                        } else {
                            String::new()
                        };
                        format!("{count}R{}", self.length(size))
                    }
                    Kind::Diameter => format!("Ø{}", self.length(size)),
                    _ => {
                        let callout = s.callout?;
                        for t in &d.targets {
                            let other = self.model.members.get(t)?;
                            if other.callout != Some(callout) || (other.radius? - r).abs() > 1e-7 {
                                return None;
                            }
                        }
                        let n = d.targets.len();
                        let count = if n > 1 {
                            format!("{n} × ")
                        } else {
                            String::new()
                        };
                        let text = match callout {
                            Callout::Through => format!("Ø{} THRU", self.length(size)),
                            Callout::Blind(depth) => {
                                format!("Ø{} × {}", self.length(size), self.length(depth))
                            }
                            Callout::Thread {
                                size,
                                pitch,
                                left,
                                depth,
                                through,
                                ..
                            } => format!(
                                "M{} × {}{} {}",
                                number(size, 3),
                                number(pitch, 3),
                                if left { " LH" } else { "" },
                                if through {
                                    "THRU".into()
                                } else {
                                    format!("L {}", self.length(depth))
                                }
                            ),
                        };
                        count + &text
                    }
                };
                leader = Some(tip);
                size
            }
            kind => {
                let other = *d.targets.get(1)?;
                let q = self.picks.get(&(d.view, other))?;
                let scale = self.plan.views.iter().find(|v| v.view == d.view)?.scale;
                let ray = |p: &Pick| unit(sub(*p.path.last()?, p.path[0]));
                match kind {
                    Kind::Angle if p.straight && q.straight => {
                        a.angular(p.path[0], ray(p)?, q.path[0], ray(q)?)?;
                        let (angle, _) = s.relation(self.model.members.get(&other)?)?;
                        let x = display_value(angle, self.angle);
                        a.label.text = number(x, if self.angle == Unit::Degree { 2 } else { 4 })
                            + if self.angle == Unit::Degree {
                                "°"
                            } else {
                                " rad"
                            };
                        angle
                    }
                    Kind::Distance => {
                        let (l, r, dir, value) = self.distance(p, q)?;
                        a.linear(l, r, dir);
                        value
                    }
                    Kind::OffsetX | Kind::OffsetY => {
                        let i = usize::from(kind == Kind::OffsetY);
                        let point = |p: &Pick| {
                            if (p.straight || p.plane_direction.is_some())
                                && (p.path[0][i] - p.path[1][i]).abs() < 1e-6
                            {
                                Some(extreme(p, i, false, d.at))
                            } else {
                                p.center.filter(|_| p.radius.is_some())
                            }
                        };
                        let (l, r) = (point(p)?, point(q)?);
                        let mut dir = [0.; 2];
                        dir[i] = 1.;
                        a.linear(l, r, dir);
                        let length = (r[i] - l[i]).abs() / scale;
                        if let Some(n) = self.pitch_count(d, i) {
                            a.label.text = format!("{n} × {}", self.length(length / n as f64));
                        }
                        length
                    }
                    Kind::Width | Kind::Height => {
                        let i = usize::from(kind == Kind::Height);
                        let l = extreme(p, i, false, d.at);
                        let r = extreme(q, i, true, d.at);
                        let mut dir = [0.; 2];
                        dir[i] = 1.;
                        a.linear(l, r, dir);
                        let size = (r[i] - l[i]) / scale;
                        if d.automatic
                            || target.body == other.body
                                && (size - self.extent(target.body, d.view, i)?).abs() < 1e-5
                        {
                            let expected = self.extent(target.body, d.view, i)?;
                            if (size - expected).abs() > 1e-5 {
                                return None;
                            }
                            expected
                        } else {
                            size
                        }
                    }
                    _ => return None,
                }
            }
        };
        if !value.is_finite() || value <= 1e-8 {
            return None;
        }
        if a.label.text.is_empty() {
            a.label.text = self.length(value)
        }
        if let Some(t) = &d.style.tolerance {
            let signed =
                |v: f64| format!("{}{}", if v >= 0. { "+" } else { "−" }, number(v.abs(), 8));
            let tolerance = match t {
                Tolerance::Symmetric(v) => format!("±{}", number(*v, 8)),
                Tolerance::Limits { upper, lower } => {
                    format!("{} / {}", signed(*upper), signed(*lower))
                }
                Tolerance::Fit(f) => f.clone(),
            };
            let at = a
                .label
                .text
                .find('Ø')
                .and_then(|i| a.label.text[i..].find(' ').map(|j| i + j))
                .unwrap_or(a.label.text.len());
            a.label.text.insert_str(at, &format!(" {tolerance}"));
        }
        if d.kind == Kind::Hole {
            self.pattern_marks(d, &mut a);
        }
        if !d.style.text.is_empty() {
            a.label.text.push(' ');
            a.label.text += &d.style.text;
        }
        if let Some(tip) = leader {
            let marks = std::mem::take(&mut a.lines);
            a.leader(tip);
            a.lines.extend(marks);
        }
        a.value = Some(value);
        Some(a)
    }

    fn extent(&self, body: ObjectId, view: View, i: usize) -> Option<f64> {
        let [x, y, z] = *self.model.sizes.get(&body)?;
        Some(
            match view {
                View::Front => [x, z],
                View::Right => [y, z],
                View::Top => [x, y],
                _ => return None,
            }[i],
        )
    }
    /// Rebuild the generated set only on explicit request. On ordinary model
    /// edits reflow the existing names, including any that have gone missing.
    fn requirements(&self) -> DrawingSheet {
        let mut next = self.plan.clone();
        next.dimensions.retain(|d| !d.automatic);
        let pinned: Vec<_> = next
            .dimensions
            .iter()
            .filter(|d| d.kind == Kind::Hole && self.measure(d).is_some())
            .cloned()
            .collect();
        let manual: BTreeSet<_> = pinned
            .iter()
            .flat_map(|d| d.targets.iter().copied())
            .collect();
        let mut used = BTreeSet::new();
        // A circular end view can specify two overall dimensions at once.
        for v in &next.views {
            let axes = match v.view {
                View::Front => [0, 2],
                View::Right => [1, 2],
                View::Top => [0, 1],
                _ => continue,
            };
            for (&body, size) in &self.model.sizes {
                if axes.iter().any(|&axis| used.contains(&(body, axis))) {
                    continue;
                }
                if let Some(p) = self.picks.values().find(|p| {
                    p.view == v.view
                        && p.target.body == body
                        && p.target.name.kind == EntityKind::Edge
                        && p.radius.is_some()
                        && self.model.members[&p.target].full
                        && axes.iter().all(|&axis| {
                            (size[axis]
                                - 2. * self.model.members[&p.target].radius.unwrap_or_default())
                            .abs()
                                < 1e-5
                        })
                }) {
                    used.extend(axes.map(|axis| (body, axis)));
                    next.dimensions.push(SheetDimension {
                        kind: Kind::Diameter,
                        view: v.view,
                        targets: vec![p.target],
                        at: v.center,
                        automatic: true,
                        style: Default::default(),
                    });
                }
            }
        }
        for v in &next.views {
            let view = v.view;
            let axes = match view {
                View::Front => [0, 2],
                View::Right => [1, 2],
                View::Top => [0, 1],
                _ => continue,
            };
            for &body in self.model.sizes.keys() {
                let picks = || {
                    self.picks
                        .values()
                        .filter(|p| p.view == view && p.target.body == body)
                };
                for (i, axis) in axes.into_iter().enumerate() {
                    if used.contains(&(body, axis)) {
                        continue;
                    }
                    let side = |high| {
                        picks()
                            .filter(|p| {
                                p.target.name.kind == EntityKind::Edge
                                    || p.plane_direction.is_some()
                            })
                            .map(|p| (p, extreme(p, i, high, v.center)[i]))
                            .min_by(|(p, a), (q, b)| {
                                let order = if high { b.total_cmp(a) } else { a.total_cmp(b) };
                                let span =
                                    |p: &Pick| (p.path[0][i] - p.path[p.path.len() - 1][i]).abs();
                                order
                                    .then_with(|| span(p).total_cmp(&span(q)))
                                    .then_with(|| q.straight.cmp(&p.straight))
                                    .then_with(|| {
                                        norm(sub(q.path[0], q.path[1]))
                                            .total_cmp(&norm(sub(p.path[0], p.path[1])))
                                    })
                            })
                    };
                    let (Some((l, _)), Some((r, _))) = (side(false), side(true)) else {
                        continue;
                    };
                    let (kind, targets) = if l.target == r.target {
                        if l.radius.is_none() || used.contains(&(body, axes[1 - i])) {
                            continue;
                        }
                        (Kind::Diameter, vec![l.target])
                    } else {
                        (
                            if i == 0 { Kind::Width } else { Kind::Height },
                            vec![l.target, r.target],
                        )
                    };
                    let d = SheetDimension {
                        kind,
                        targets,
                        at: step(v.center, [1., 1.], 10.),
                        view,
                        automatic: true,
                        style: Default::default(),
                    };
                    if self.measure(&d).is_some() {
                        used.insert((body, axis));
                        if kind == Kind::Diameter {
                            used.insert((body, axes[1 - i]));
                        }
                        next.dimensions.push(d);
                    }
                }
            }
        }
        let mut groups: Vec<SheetDimension> = vec![];
        for (&target, s) in &self.model.members {
            let Some(note) = s.callout else { continue };
            if manual.contains(&target) {
                continue;
            }
            let Some(v) = next
                .views
                .iter()
                .find(|v| {
                    let p = &self.picks[&(v.view, target)];
                    if matches!(note, Callout::Thread { external: true, .. }) {
                        v.view != View::Isometric && p.radius.is_none()
                    } else {
                        p.radius.is_some()
                    }
                })
                .or_else(|| next.views.first())
            else {
                continue;
            };
            if let Some(group) = groups.iter_mut().find(|d| {
                let first = &self.model.members[&d.targets[0]];
                d.view == v.view
                    && d.targets[0].body == target.body
                    && first.callout == Some(note)
                    && !matches!(note, Callout::Thread { external: true, .. })
                    && d.targets.len() < 1000
                    && first
                        .radius
                        .zip(s.radius)
                        .is_some_and(|(r, q)| (r - q).abs() < 1e-7)
            }) {
                group.targets.push(target)
            } else {
                groups.push(SheetDimension {
                    kind: Kind::Hole,
                    targets: vec![target],
                    at: [0.; 2],
                    view: v.view,
                    automatic: true,
                    style: Default::default(),
                })
            }
        }
        self.features(&mut next);
        let details = self.details();
        for d in details {
            if !next
                .dimensions
                .iter()
                .any(|a| a.view == d.view && a.kind == d.kind && a.targets == d.targets)
            {
                next.dimensions.push(d);
            }
        }
        self.separate_rings(&mut groups);
        // Keep the saved order independent of construction identifiers.
        for group in &mut groups {
            group.targets.sort_by(|l, r| {
                let key = |target| self.picks[&(group.view, target)].center;
                key(*l).partial_cmp(&key(*r)).expect("finite centres")
            });
        }
        let mut locations = groups.clone();
        locations.extend(pinned);
        next.dimensions.extend(self.locations(&locations));
        next.dimensions.extend(groups);
        next
    }

    pub fn auto(&mut self) -> Result<()> {
        let mut next = self.requirements();
        for d in next.dimensions.iter_mut().filter(|d| d.automatic) {
            if let Some(old) = self.plan.dimensions.iter().find(|old| {
                old.view == d.view
                    && old.kind == d.kind
                    && (old.targets == d.targets
                        || (d.kind == Kind::Hole
                            && old.targets.len() == d.targets.len()
                            && old.targets.iter().all(|t| d.targets.contains(t))))
            }) {
                d.style = old.style.clone();
            }
        }
        next.dimensions.sort_by_cached_key(|d| {
            if !d.automatic {
                return (0, 0);
            }
            match d.kind {
                Kind::OffsetX | Kind::OffsetY => (
                    1,
                    self.measure(d)
                        .and_then(|a| a.value)
                        .unwrap_or_default()
                        .to_bits(),
                ),
                Kind::Width | Kind::Height => (2, 0),
                _ => (3, 0),
            }
        });
        let mut chains = detail::Chains::default();
        next.dimensions.retain(|d| {
            let covered = chains.covered(self, d);
            !d.automatic
                || (!covered
                    && !self
                        .plan
                        .dimensions
                        .iter()
                        .any(|a| !a.automatic && self.equivalent(a, d)))
        });
        let old = std::mem::replace(&mut self.plan, next);
        if let Err(e) = self.fit_annotations().and_then(|_| self.plan.validate()) {
            self.plan = old;
            return Err(e);
        }
        Ok(())
    }

    fn annotation(&self, d: &SheetDimension) -> Annotation {
        self.measure(d).unwrap_or_else(|| {
            let mut label = Label::new(d.at, "? MISSING", 3.5);
            label.missing = true;
            Annotation {
                label,
                lines: vec![],
                value: None,
            }
        })
    }

    fn reflow(&mut self) -> Result<()> {
        let mut occupied: Vec<_> = self.bounds.values().copied().collect();
        if let Some(mut b) = self.section_bounds() {
            b.1[1] += 9.;
            occupied.push(b);
        }
        occupied.extend(
            self.plan
                .notes
                .iter()
                .map(|n| Label::new(n.at, &n.text, 3.5).bounds()),
        );
        occupied.extend(
            self.drawing
                .views
                .iter()
                .map(|v| Label::new(v.caption, v.name(), 2.5).bounds()),
        );
        occupied.extend(
            self.plan
                .dimensions
                .iter()
                .filter(|d| !d.automatic)
                .map(|d| self.annotation(d).label.bounds()),
        );
        let mut lanes: Vec<Bounds> = vec![];
        let mut leaders: Vec<_> = self
            .plan
            .dimensions
            .iter()
            .filter(|d| !d.automatic)
            .flat_map(|d| self.annotation(d).lines)
            .collect();
        for index in 0..self.plan.dimensions.len() {
            let mut d = self.plan.dimensions[index].clone();
            if !d.automatic {
                continue;
            }
            let extent = self.bounds[&d.view];
            let mut center = extent.mid();
            if let Some(p) = self.picks.get(&(d.view, d.targets[0])) {
                center = p
                    .center
                    .unwrap_or_else(|| Bounds::of(p.path.iter().copied()).mid());
                if d.kind == Kind::Hole && p.radius.is_none() {
                    center = Bounds::of(p.path.iter().copied()).mid();
                }
                if d.kind.paired()
                    && let Some(q) = d.targets.get(1).and_then(|t| self.picks.get(&(d.view, *t)))
                {
                    let i = usize::from(matches!(d.kind, Kind::Height | Kind::OffsetY));
                    let coord = |p: &Pick, high| {
                        if matches!(d.kind, Kind::OffsetX | Kind::OffsetY)
                            && let Some(c) = p.center
                        {
                            c[i]
                        } else {
                            extreme(p, i, high, center)[i]
                        }
                    };
                    let (l, r) = (coord(p, false), coord(q, true));
                    center[i] = l.midpoint(r);
                    // Short walls and long deviations need the text beyond
                    // the extension lines. Keep the arrow tips at the supports.
                    if matches!(
                        d.kind,
                        Kind::Width | Kind::Height | Kind::OffsetX | Kind::OffsetY
                    ) {
                        let half = self.annotation(&d).label.width() / 2.;
                        if (r - l).abs() < 2. * half + 1. {
                            center[i] = if center[i] > extent.mid()[i] {
                                l.max(r) + 4. + half
                            } else {
                                l.min(r) - 4. - half
                            };
                        }
                    }
                }
            }
            let mut candidates = vec![];
            for tier in 0..24 {
                let gap = 9. + 8. * f64::from(tier);
                let above = [center[0], extent.0[1] - gap];
                let below = [center[0], extent.1[1] + gap + 3.];
                let left = [extent.0[0] - gap, center[1]];
                let right = [extent.1[0] + gap, center[1]];
                match d.kind {
                    Kind::Width | Kind::OffsetX => candidates.extend([above, below]),
                    Kind::Height | Kind::OffsetY => {
                        if center[0] > extent.mid()[0] {
                            candidates.extend([right, left])
                        } else {
                            candidates.extend([left, right])
                        }
                    }
                    _ => {
                        for offset in [0., -12., 12., -24., 24.] {
                            candidates.extend([
                                [right[0] + 22., right[1] + offset],
                                [left[0] - 22., left[1] + offset],
                                [above[0] + offset, above[1]],
                                [below[0] + offset, below[1]],
                            ]);
                        }
                    }
                }
            }
            let Some(label) = candidates.into_iter().find_map(|at| {
                d.at = at;
                let a = self.annotation(&d);
                let b = a.label.bounds();
                if !b.fits(self.plan.size)
                    || occupied.iter().chain(&lanes).any(|o| o.overlaps(b))
                    || leaders.iter().any(|line| line.hits(b))
                {
                    return None;
                }
                if matches!(
                    d.kind,
                    Kind::Width | Kind::Height | Kind::OffsetX | Kind::OffsetY
                ) && !a.label.missing
                {
                    let lane = Bounds::of(
                        a.lines
                            .iter()
                            .rev()
                            .take(3)
                            .flat_map(|l| l.points.iter().copied()),
                    );
                    if !lane.fits(self.plan.size)
                        || lanes.iter().any(|other| other.overlaps(lane))
                        || leaders.iter().any(|line| line.hits(lane))
                        || occupied.iter().any(|other| other.overlaps(lane))
                    {
                        return None;
                    }
                    lanes.push(lane);
                }
                if matches!(
                    d.kind,
                    Kind::Hole | Kind::Radius | Kind::Diameter | Kind::Length
                ) && !a.label.missing
                {
                    for line in a.lines.iter().filter(|l| l.dash.is_empty()) {
                        if !Bounds::of(line.points.iter().copied()).fits(self.plan.size)
                            || self
                                .bounds
                                .iter()
                                .any(|(view, b)| *view != d.view && line.hits(*b))
                            || occupied
                                .iter()
                                .skip(self.bounds.len())
                                .chain(&lanes)
                                .any(|&b| line.hits(b))
                            || leaders.iter().any(|other| line.crosses(other))
                        {
                            return None;
                        }
                    }
                    leaders.extend(a.lines.into_iter().filter(|l| l.dash.is_empty()));
                }
                Some(b)
            }) else {
                return Err(CadError::input(
                    "No space for dimensions. Reduce scale or choose a larger sheet.",
                ));
            };
            occupied.push(label);
            self.plan.dimensions[index] = d;
        }
        Ok(())
    }

    pub fn page(&self) -> Page {
        let [w, h] = self.plan.size;
        let mut lines = vec![];
        let mut labels = vec![];
        for view in &self.drawing.views {
            let scale = self
                .plan
                .views
                .iter()
                .find(|v| v.view == view.view)
                .expect("projection")
                .scale;
            let caption = if scale == self.plan.views[0].scale {
                view.name().to_owned()
            } else {
                format!("{} {}", view.name(), ratio(scale))
            };
            labels.push(Label::new(view.caption, caption, 2.5));
            for stroke in &view.strokes {
                use LineKind::*;
                lines.push(Ink {
                    points: stroke.points.clone(),
                    width: if stroke.kind == Visible { 0.35 } else { 0.18 },
                    fill: false,
                    dash: match stroke.kind {
                        Hidden | SmoothHidden => &[2., 1.],
                        Center => &[6., 1., 1., 1.],
                        _ => &[],
                    },
                });
            }
        }
        let mut border = |a, b, width| {
            lines.push(Ink {
                width,
                ..Ink::line(a, b)
            })
        };
        for (x, y) in [(5., 5.), (w - 5., h - 5.)] {
            border([5., y], [w - 5., y], 0.5);
            border([x, 5.], [x, h - 5.], 0.5);
        }
        let x = w - 185.;
        let y = h - 27.;
        border([x, y], [w - 5., y], 0.5);
        border([x, y], [x, h - 5.], 0.5);
        border([x, y + 11.], [w - 5., y + 11.], 0.25);
        let mut cell = |left: f64, right: f64, row: f64, heading: &str, value: String| {
            if left > 0. {
                border([x + left, y + row], [x + left, y + row + 11.], 0.25)
            }
            let mid = x + (left + right) / 2.;
            labels.push(Label::new([mid, y + row + 2.6], heading, 1.8));
            let size = ((right - left - 3.) / (value.chars().count().max(1) as f64 * 0.8)).min(3.2);
            labels.push(Label::new([mid, y + row + 7.3], value, size));
        };
        if let Some(size) = &self.size_name {
            cell(0., 60., 0., "TITLE", self.plan.title.clone());
            cell(60., 85., 0., "SIZE", size.clone());
        } else {
            cell(0., 85., 0., "TITLE", self.plan.title.clone());
        }
        // The projection symbol fills the remaining cell in the title row.
        cell(114., 153., 0., "DATE", self.date.clone());
        cell(153., 180., 0., "SHEET", "1 / 1".into());
        let material = if self.model.mass.is_none() {
            "–".into()
        } else {
            self.model
                .materials
                .iter()
                .cloned()
                .collect::<Vec<_>>()
                .join(" + ")
        };
        cell(0., 72., 11., "MATERIAL", material);
        cell(
            72.,
            114.,
            11.,
            "MASS",
            self.model
                .mass
                .map_or_else(|| "–".into(), |m| format!("{} g", number(m, 2))),
        );
        cell(114., 153., 11., "SCALE", ratio(self.plan.views[0].scale));
        cell(153., 180., 11., "UNITS", self.length.symbol().into());
        lines.push(Ink::line([x + 85., y], [x + 85., y + 11.]));
        section::symbol(
            &mut lines,
            &mut labels,
            [x + 86., y + 5.5],
            self.plan
                .layout
                .map_or(ProjectionAngle::Third, |l| l.projection),
        );
        if !self.plan.conditions.is_empty() {
            lines.push(Ink {
                width: 0.5,
                ..Ink::line([5., y + 11.], [x, y + 11.])
            });
            let size = ((x - 12.) / (0.8 * self.plan.conditions.chars().count() as f64)).min(3.);
            labels.push(Label::new(
                [(x + 5.) / 2., y + 16.],
                &self.plan.conditions,
                size,
            ));
        }
        let mark_start = lines.len();
        self.section_marks(&mut lines, &mut labels);
        for n in &self.plan.notes {
            let mut note = Annotation {
                label: Label::new(n.at, &n.text, 3.5),
                lines: vec![],
                value: None,
            };
            note.leader(n.tip);
            lines.extend(note.lines);
            labels.push(note.label);
        }
        let mut dimensions: Vec<_> = self
            .plan
            .dimensions
            .iter()
            .map(|d| self.annotation(d))
            .collect();
        // Keep the caption near the view centre but out of extension
        // lines, cutting marks and leaders that cross the caption row.
        let mut occupied: Vec<_> = lines[mark_start..]
            .iter()
            .chain(dimensions.iter().flat_map(|d| &d.lines))
            .map(|line| Bounds::of(line.points.iter().copied()))
            .chain(dimensions.iter().map(|d| d.label.bounds()))
            .chain(
                labels
                    .iter()
                    .skip(self.drawing.views.len())
                    .map(Label::bounds),
            )
            .chain(self.bounds.values().copied())
            .collect();
        for (view, caption) in self.drawing.views.iter().zip(&mut labels) {
            let at = caption.at;
            let extent = self.bounds[&view.view];
            let range = ((extent.1[0] - extent.0[0]) / 2.).clamp(12., 36.) as i32;
            for dx in (0..=range).flat_map(|x| [x, -x]) {
                caption.at[0] = at[0] + f64::from(dx);
                let b = caption.bounds();
                if b.fits(self.plan.size) && !occupied.iter().any(|o| o.overlaps(b)) {
                    break;
                }
                caption.at = at;
            }
            occupied.push(caption.bounds());
        }
        for pipe in &self.model.pipes {
            let Some((_, tip)) = pipe.leader else {
                continue;
            };
            let mut note = Annotation {
                label: Label::new(tip, format!("Ø{}", self.length(pipe.diameter)), 2.5),
                value: Some(pipe.diameter),
                lines: vec![],
            };
            // Try short leaders first and avoid the frame, geometry and existing notes.
            let directions = [
                [1., -1.],
                [-1., -1.],
                [1., 1.],
                [-1., 1.],
                [1., 0.],
                [-1., 0.],
                [0., 1.],
                [0., -1.],
            ];
            let place = (3..=(w.max(h) / 4.) as i32).any(|i| {
                directions.iter().any(|&dir| {
                    note.label.at = step(tip, dir, f64::from(i) * 4.);
                    let b = note.label.bounds();
                    b.fits(self.plan.size) && !occupied.iter().any(|o| o.overlaps(b))
                })
            });
            if place {
                note.leader(tip);
                occupied.push(note.label.bounds());
                lines.extend(note.lines);
                labels.push(note.label);
            }
        }
        clearance::clear(&mut dimensions, &self.plan, &lines, &labels);
        Page {
            size: self.plan.size,
            lines,
            labels,
            dimensions,
        }
    }
}

pub fn ratio(s: f64) -> String {
    if s >= 1. {
        format!("{}:1", number(s, 5))
    } else {
        format!("1:{}", number(1. / s, 5))
    }
}

fn extreme(p: &Pick, i: usize, high: bool, at: P) -> P {
    let side = if high { 1. } else { -1. };
    if let (Some(mut center), Some(radius)) = (p.center, p.radius)
        && norm(sub(p.path[0], p.path[p.path.len() - 1])) < 1e-7
    {
        center[i] += side * radius;
        return center;
    }
    p.path
        .iter()
        .copied()
        .max_by(|a, b| {
            (side * a[i]).total_cmp(&(side * b[i])).then_with(|| {
                (b[1 - i] - at[1 - i])
                    .abs()
                    .total_cmp(&(a[1 - i] - at[1 - i]).abs())
            })
        })
        .unwrap_or(at)
}
