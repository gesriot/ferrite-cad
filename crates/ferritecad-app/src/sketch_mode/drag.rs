// SPDX-License-Identifier: MIT
//! A point or circle rim owns its press until release or cancellation.
mod worker;
use super::{
    Editor, Selection,
    draft::{Draft, State, Tool},
    geometry, rules,
};
use ferritecad_document::{
    Expression, Point2, Sketch, SketchConstraint, SketchConstraintRule as Rule, SketchGeometry,
    SketchPointRef, SketchPointSelector,
};
use ferritecad_eval::SketchDrag;
use ferritecad_types::StableEntityId;
use ferritecad_ui::{PointerButton, ViewportEvent, ViewportInput};
use ferritecad_viewport::Camera;

fn no_solver(lang: ferritecad_ui::Language) -> &'static str {
    crate::language::tr!(
        lang,
        "This build has no sketch solver, so constrained drawings cannot be dragged."
    )
}

/// Events following a released gesture whose final sample still awaits a frame.
#[derive(Debug)]
pub(super) struct Input {
    event: ViewportEvent,
    claimed: bool,
    editable: bool,
    shift: bool,
}

#[derive(Copy, Clone, Debug)]
enum Handle {
    Point(SketchPointRef),
    Rim(StableEntityId),
}

impl Handle {
    fn selection(self) -> Selection {
        match self {
            Self::Point(point) => Selection::Point(point),
            Self::Rim(circle) => Selection::Curve(circle),
        }
    }
}

#[derive(Debug)]
enum Motion {
    Armed,
    Free,
    LinkedRim(StableEntityId),
    Constrained(Box<SketchDrag>),
    Worker(worker::Worker),
    Stationary,
}

#[derive(Debug)]
pub(super) struct Gesture {
    handle: Handle,
    // The handle and its Coincident partners: they move together, so none is a snap target.
    carried: Vec<SketchPointRef>,
    anchor: Point2,
    press: (f32, f32),
    before: State,
    motion: Motion,
    sample: Option<[f64; 2]>,
    released: bool,
}

impl Gesture {
    pub(super) fn preview(&self) -> Option<&[ferritecad_document::SketchCurve]> {
        if let Motion::Worker(w) = &self.motion {
            w.shown()
        } else {
            None
        }
    }

    pub(super) fn pending_frame(&self) -> bool {
        self.sample.is_some() || self.released || self.waiting()
    }

    fn waiting(&self) -> bool {
        matches!(&self.motion,Motion::Worker(w) if w.waiting())
    }

    fn start(&mut self, draft: &mut Draft) {
        let id = match self.handle {
            Handle::Point(p) => p.curve,
            Handle::Rim(id) => id,
        };
        if draft
            .state
            .curves
            .iter()
            .any(|c| c.id == id && c.projection.is_some())
        {
            draft.message = crate::language::tr!(
                draft.lang,
                "This projection follows the model. Detach it before dragging."
            )
            .into();
            self.motion = Motion::Stationary;
            return;
        }
        if draft.large()
            && (matches!(self.handle, Handle::Point(_))
                || matches!(self.handle, Handle::Rim(circle) if draft.state.constraints.iter().any(|c|
                matches!(c.rule, Rule::RadiusDifference {source, copy,..} if source == circle || copy == circle))))
        {
            self.motion = match worker::Worker::start(draft, self.handle, self.anchor) {
                Ok(w) => Motion::Worker(w),
                Err(error) => {
                    draft.message = error.to_string();
                    Motion::Stationary
                }
            };
            return;
        }
        let point = match self.handle {
            Handle::Point(point) => point,
            Handle::Rim(circle) => {
                let held = draft
                    .state
                    .constraints
                    .iter()
                    .any(|c| c.rule.holds_radius_of(circle));
                self.motion = if held {
                    Motion::Stationary
                } else if draft.state.constraints.iter().any(|c| {
                    matches!(c.rule, Rule::RadiusDifference { source, copy, .. } if source == circle || copy == circle)
                }) {
                    Motion::LinkedRim(circle)
                } else {
                    Motion::Free
                };
                return;
            }
        };
        if draft
            .state
            .constraints
            .iter()
            .all(|c| c.rule.is_reference())
        {
            self.motion = Motion::Free;
            return;
        }
        if !ferritecad_eval::solver_available() {
            draft.message = no_solver(draft.lang).into();
            self.motion = Motion::Stationary;
            return;
        }
        #[cfg(test)]
        STARTS.with(|n| n.set(n.get() + 1));
        let sketch = Sketch {
            plane: draft.planes[draft.plane].id,
            curves: draft.state.curves.clone(),
            constraints: draft.state.constraints.clone(),
        };
        self.motion = match SketchDrag::begin_with_units(sketch, draft.sketch, point, draft.units) {
            Ok(drag) => Motion::Constrained(Box::new(drag)),
            Err(e) => {
                draft.refused(ferritecad_eval::SketchConflict::in_sketch(e, &draft.name));
                Motion::Stationary
            }
        };
    }

    fn sample(&mut self, draft: &mut Draft, target: Point2) {
        match &mut self.motion {
            Motion::Free => {
                let (id, selector) = match self.handle {
                    Handle::Point(point) => (point.curve, Some(point.at)),
                    Handle::Rim(circle) => (circle, None),
                };
                let curve = draft
                    .state
                    .curves
                    .iter_mut()
                    .find(|c| c.id == id)
                    .expect("the press owns a curve in the draft");
                use SketchGeometry as G;
                use SketchPointSelector as S;
                match (&mut curve.geometry, selector) {
                    (G::Spline { points, closed }, Some(S::SplinePoint(id))) => {
                        let Some(index) = points.iter().position(|p| p.id == id) else {
                            return;
                        };
                        let previous = points[index].at;
                        points[index].at = target;
                        if let Err(error) = super::spline::validate(points, *closed) {
                            points[index].at = previous;
                            draft.refused(error);
                            return;
                        }
                    }
                    (G::Bezier { poles }, Some(S::Start)) => poles[0] = target,
                    (G::Bezier { poles }, Some(S::End)) => poles[3] = target,
                    (G::Line { start, .. }, Some(S::Start)) => *start = target,
                    (G::Line { end, .. }, Some(S::End)) => *end = target,
                    (G::Ellipse { center, .. } | G::Circle { center, .. }, Some(S::Center)) => {
                        *center = target
                    }
                    (
                        G::Ellipse {
                            center,
                            semi_a,
                            semi_b,
                            angle,
                            ..
                        },
                        Some(s @ (S::AxisA | S::AxisB | S::OppositeA | S::OppositeB)),
                    ) => {
                        let (x, y) = (target.x - center.x, target.y - center.y);
                        let size = x.hypot(y);
                        if size < 1e-8 {
                            return;
                        }
                        let b = matches!(s, S::AxisB | S::OppositeB);
                        if b {
                            *semi_b = size
                        } else {
                            *semi_a = size
                        }
                        let quarter = std::f64::consts::FRAC_PI_2;
                        *angle = y.atan2(x)
                            - match s {
                                S::AxisB => quarter,
                                S::OppositeA => 2. * quarter,
                                S::OppositeB => -quarter,
                                _ => 0.,
                            };
                    }
                    (g @ G::Ellipse { .. }, Some(s @ (S::Start | S::End))) => {
                        let e = g.ellipse().expect("ellipse");
                        let [a, b] = e.span();
                        let sign = (b - a).signum();
                        let t = e.parameter(ferritecad_kernel::PlanarPoint {
                            x: target.x,
                            y: target.y,
                        });
                        if let G::Ellipse { trim, .. } = g {
                            let sweep = if s == S::Start { b - t } else { t - a };
                            let sweep = sign * (sweep * sign).rem_euclid(std::f64::consts::TAU);
                            if sweep.abs() > 1e-8 {
                                *trim = Some(if s == S::Start {
                                    [b - sweep, b]
                                } else {
                                    [a, a + sweep]
                                })
                            }
                        }
                    }
                    (G::Point { at } | G::Text { at, .. }, Some(S::At)) => *at = target,
                    (G::Circle { radius, .. }, None) => {
                        let next = (target.x - self.anchor.x).hypot(target.y - self.anchor.y);
                        if next > 0.0 {
                            *radius = next;
                        }
                    }
                    _ => unreachable!("only a selectable point or circle rim can own a drag"),
                }
                draft.clear_message();
            }
            Motion::LinkedRim(circle) => {
                // A temporary radius drives the press. Never save this rule or
                // its degree count, only the geometry held by the actual rules.
                let radius = (target.x - self.anchor.x).hypot(target.y - self.anchor.y);
                if !radius.is_finite() || radius <= 0. {
                    return;
                }
                let mut sketch = Sketch {
                    plane: draft.planes[draft.plane].id,
                    curves: draft.state.curves.clone(),
                    constraints: draft.state.constraints.clone(),
                };
                sketch.constraints.push(SketchConstraint {
                    id: StableEntityId::new(),
                    rule: Rule::Radius {
                        curve: *circle,
                        radius: Expression::constant(radius).expect("finite radius"),
                    },
                });
                match draft.solve(&sketch) {
                    Ok(Some((solved, _))) => {
                        if let Err(error) =
                            super::spline::check(&solved.curves, &draft.state.constraints)
                        {
                            draft.refused(error);
                            return;
                        }
                        draft.state.curves = solved.curves;
                        draft.clear_message();
                    }
                    Ok(None) => draft.message = no_solver(draft.lang).into(),
                    Err(error) => draft.refused(error),
                }
            }
            Motion::Constrained(drag) => {
                #[cfg(test)]
                SAMPLES.with(|n| n.set(n.get() + 1));
                match drag.move_to(target) {
                    Ok(solved) => {
                        if let Err(error) =
                            super::spline::check(&solved.curves, &draft.state.constraints)
                        {
                            draft.refused(error);
                            return;
                        }
                        draft.state.curves = solved.curves;
                        draft.clear_message();
                    }
                    Err(e) => {
                        draft.refused(ferritecad_eval::SketchConflict::in_sketch(e, &draft.name))
                    }
                }
            }
            Motion::Worker(w) => w.request(target),
            Motion::Armed | Motion::Stationary => {}
        }
    }

    fn finish(self, draft: &mut Draft) {
        let changed = draft
            .state
            .curves
            .iter()
            .zip(&self.before.curves)
            .any(|(a, b)| match &self.motion {
                Motion::Free => a.geometry != b.geometry,
                Motion::Worker(_) | Motion::LinkedRim(_) | Motion::Constrained(_) => {
                    !super::prediction::agrees(&a.geometry, &b.geometry)
                }
                Motion::Armed | Motion::Stationary => false,
            });
        if changed {
            draft.undo.push(self.before);
            draft.redo.clear();
        } else {
            draft.state = self.before;
        }
    }
}

pub(super) fn cancel(gesture: &mut Option<Gesture>, draft: &mut Draft) {
    if let Some(g) = gesture.take() {
        draft.state = g.before;
        draft.clear_message();
    }
}

impl Editor {
    /// A sketch point or circle rim owns the primary press until release or cancellation.
    pub(crate) fn gesturing(&self) -> bool {
        self.gesture
            .as_ref()
            .is_some_and(|gesture| !gesture.released)
    }

    /// Give the view every event except a primary gesture that began on an editable handle.
    pub(crate) fn route(
        &mut self,
        input: &mut ViewportInput,
        event: ViewportEvent,
        claimed: bool,
        editable: bool,
        shift: bool,
    ) {
        if matches!(event, ViewportEvent::GestureCancelled) && self.gesture.is_some() {
            self.deferred.clear();
            self.deliver(input, event, claimed, editable, shift);
            return;
        }
        if !self.deferred.is_empty() || self.gesture.as_ref().is_some_and(|g| g.released) {
            self.deferred.push_back(Input {
                event,
                claimed,
                editable,
                shift,
            });
            input.request_redraw();
            return;
        }
        self.deliver(input, event, claimed, editable, shift);
    }

    pub(super) fn resume_events(&mut self, input: &mut ViewportInput) {
        while !self.gesture.as_ref().is_some_and(|g| g.released) {
            let Some(next) = self.deferred.pop_front() else {
                break;
            };
            self.deliver(input, next.event, next.claimed, next.editable, next.shift);
        }
    }

    fn deliver(
        &mut self,
        input: &mut ViewportInput,
        event: ViewportEvent,
        claimed: bool,
        editable: bool,
        shift: bool,
    ) {
        let capture = self.capture(input, event, claimed, editable, shift);
        input.handle(event, claimed || capture);
        if capture {
            input.request_redraw();
        }
    }

    fn capture(
        &mut self,
        input: &ViewportInput,
        event: ViewportEvent,
        claimed: bool,
        editable: bool,
        shift: bool,
    ) -> bool {
        let Some(draft) = &mut self.draft else {
            return false;
        };
        match event {
            ViewportEvent::PointerPressed(PointerButton::Primary) => {
                if self.lettering.is_some()
                    || self.outline.active()
                    || claimed
                    || !editable
                    || draft.busy()
                    || self.links.busy()
                    || draft.tool != Tool::Select
                    || input.is_dragging()
                {
                    return false;
                }
                if self.gesture.is_some() {
                    return true;
                }
                let Some(press) = input
                    .pointer_position()
                    .filter(|&p| input.region().contains(p))
                else {
                    return false;
                };
                let Some(plane) = draft.frame() else {
                    return false;
                };
                let (x, y) = input.region().local(press);
                let hit = geometry::selection(
                    &draft.state,
                    input.camera(),
                    plane,
                    [f64::from(x), f64::from(y)],
                    shift,
                    &self.labels,
                );
                let on_arc = |point: SketchPointRef| {
                    draft.state.curves.iter().any(|c| {
                        c.id == point.curve && matches!(c.geometry, SketchGeometry::Arc { .. })
                    })
                };
                let (handle, anchor, carried) = match hit {
                    Some(Selection::Point(point)) => {
                        let carried = rules::coincident_with(&draft.state.constraints, point);
                        // Arcs alone have no free XY drag. A line or spline
                        // sharing the point has, even if an arc was drawn first.
                        if carried.iter().all(|&p| on_arc(p)) {
                            return false;
                        }
                        (
                            Handle::Point(point),
                            rules::position(&draft.state.curves, point).expect("selected handle"),
                            carried,
                        )
                    }
                    Some(Selection::Curve(id)) => {
                        let curve = draft
                            .state
                            .curves
                            .iter()
                            .find(|c| c.id == id)
                            .expect("selected curve");
                        let SketchGeometry::Circle { center, .. } = curve.geometry else {
                            return false;
                        };
                        (Handle::Rim(id), center, Vec::new())
                    }
                    Some(Selection::Constraint(_)) | None => return false,
                };
                self.gesture = Some(Gesture {
                    handle,
                    carried,
                    anchor,
                    press,
                    before: draft.state.clone(),
                    motion: Motion::Armed,
                    sample: None,
                    released: false,
                });
                self.snapping.held = None;
                true
            }
            ViewportEvent::PointerMoved { x, y } => {
                let Some(g) = &mut self.gesture else {
                    return false;
                };
                if !g.released
                    && (g.sample.is_some()
                        || !matches!(g.motion, Motion::Armed)
                        || !ViewportInput::within_click_slop(g.press, (x, y)))
                {
                    let (x, y) = input.region().local((x, y));
                    g.sample = Some([f64::from(x), f64::from(y)]);
                }
                true
            }
            ViewportEvent::PointerReleased(PointerButton::Primary) => {
                let Some(g) = &mut self.gesture else {
                    return false;
                };
                if matches!(g.motion, Motion::Armed) && g.sample.is_none() {
                    draft.select(Some(g.handle.selection()), shift);
                    self.gesture = None;
                } else if g.sample.is_none() && !g.waiting() && g.preview().is_none() {
                    self.gesture.take().expect("active gesture").finish(draft);
                } else {
                    g.released = true;
                }
                self.snapping.held = None;
                true
            }
            ViewportEvent::GestureCancelled => {
                let active = self.gesture.is_some();
                cancel(&mut self.gesture, draft);
                self.snapping.held = None;
                active
            }
            _ => false,
        }
    }

    pub(super) fn drag_frame(&mut self, camera: &Camera) -> bool {
        let (Some(draft), Some(g)) = (&mut self.draft, &mut self.gesture) else {
            return false;
        };
        if let Some(pixel) = g.sample.take() {
            if matches!(g.motion, Motion::Armed) {
                g.start(draft);
            }
            if let Some(plane) = draft.frame()
                && let Some(raw) = geometry::point_on_plane(camera, pixel, plane)
            {
                let object = geometry::snap(
                    geometry::targets_except(
                        g.preview().unwrap_or(&draft.state.curves),
                        &g.carried,
                    ),
                    camera,
                    plane,
                    pixel,
                );
                let guide = match g.handle {
                    Handle::Point(_) => Some(g.anchor),
                    Handle::Rim(_) => None,
                };
                let (target, snapped) = self.snapping.resolve(raw, object, guide, camera, plane);
                self.cursor = Some(target);
                self.snapped = snapped.then_some(target);
                self.status.clear();
                g.sample(draft, target);
            }
        }
        if let Motion::Worker(worker) = &mut g.motion {
            worker.poll(draft, camera, g.released);
        }
        if g.released && !g.waiting() {
            self.gesture.take().expect("released gesture").finish(draft);
            self.snapping.held = None;
        }
        true
    }
}

#[cfg(test)]
thread_local! {
    pub(super) static STARTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    pub(super) static SAMPLES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve_fixtures::{line, point};
    use ferritecad_document::{SketchConstraint, SketchConstraintRule};
    use ferritecad_types::StableEntityId;
    #[test]
    fn a_refused_sample_retains_the_last_solution_and_the_next_sample_recovers() {
        if !ferritecad_fixtures::native_dependencies(&[(
            ferritecad_eval::solver_available(),
            "PlaneGCS",
        )]) {
            return;
        }
        let mut draft = Draft::new("Line".into(), super::super::draft::planes(&[], &[]), None);
        let side = line([0., 0.], [10., 0.]);
        let a = SketchPointRef::new(side.id, SketchPointSelector::Start);
        let b = SketchPointRef::new(side.id, SketchPointSelector::End);
        draft.state.curves.push(side);
        draft.state.constraints.push(SketchConstraint {
            id: StableEntityId::new(),
            rule: SketchConstraintRule::Horizontal { a, b },
        });
        let mut g = Gesture {
            handle: Handle::Point(b),
            carried: vec![b],
            anchor: point(10., 0.),
            press: (4., 4.),
            before: draft.state.clone(),
            motion: Motion::Armed,
            sample: None,
            released: false,
        };
        g.start(&mut draft);
        g.sample(&mut draft, point(15., 3.));
        let last = draft.state.clone();
        assert_eq!(draft.message, "");
        g.sample(&mut draft, Point2 { x: f64::NAN, y: 4. });
        assert_eq!(
            draft.message,
            "constraint problem: Sketch \"Line\": Line 1 end has a coordinate that is not a number"
        );
        assert_eq!(draft.state, last);
        assert!(draft.undo.is_empty());
        g.sample(&mut draft, point(17., 5.));
        assert_eq!(draft.message, "");
        assert_ne!(draft.state, last);
    }
}
