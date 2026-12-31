// SPDX-License-Identifier: MIT
//! The native drag is created, sampled and destroyed on one thread. Never
//! move a native pointer between threads, even at the end of the gesture.
use super::{Camera, Draft, Gesture, Handle, Motion, Point2, geometry};
use ferritecad_document::SketchCurve;
use ferritecad_kernel::CancelToken;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

#[derive(Debug)]
pub(super) struct Worker {
    send: Sender<Request>,
    answers: Receiver<Sample>,
    stop: CancelToken,
    running: bool,
    latest: Option<Point2>,
    preview: Option<(Point2, Vec<SketchCurve>)>,
    confirming: bool,
}

#[derive(Debug)]
enum Request {
    Move(Point2),
    Confirm(Point2, Vec<SketchCurve>),
}

enum Sample {
    Preview(Point2, Vec<SketchCurve>),
    Exact(Vec<SketchCurve>),
    Refused(String),
}

// Use the actual camera in physical pixels, including all centres and
// endpoints. Include the rim too, since a radius can change independently.
fn close_enough(a: &[SketchCurve], b: &[SketchCurve], draft: &Draft, camera: &Camera) -> bool {
    let Some(plane) = draft.frame() else {
        return false;
    };
    let near = |p, q| match (
        geometry::screen(camera, plane, p),
        geometry::screen(camera, plane, q),
    ) {
        (Some([x, y]), Some([u, v])) => (x - u).hypot(y - v) <= 0.5,
        _ => false,
    };
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            if a.id != b.id {
                return false;
            }
            let handles = super::rules::handles;
            if !handles(a)
                .into_iter()
                .zip(handles(b))
                .all(|((i, p), (j, q))| i == j && near(p, q))
            {
                return false;
            }
            use ferritecad_document::SketchGeometry::{Arc, Circle};
            let polar = |curve: &SketchCurve, t: f64| match curve.geometry {
                Circle { center, radius } => {
                    Some(geometry::polar(center, radius, t * std::f64::consts::TAU))
                }
                Arc {
                    center,
                    radius,
                    start_angle,
                    end_angle,
                } => Some(geometry::polar(
                    center,
                    radius,
                    start_angle + t * (end_angle - start_angle),
                )),
                _ => None,
            };
            !matches!(a.geometry, Circle { .. } | Arc { .. })
                || (0..=32).all(|i| {
                    let t = f64::from(i) / 32.;
                    polar(a, t)
                        .zip(polar(b, t))
                        .is_some_and(|(p, q)| near(p, q))
                })
        })
}

impl Gesture {
    fn compute(&mut self, copy: &mut Draft, request: Request) -> Sample {
        let target = match request {
            Request::Move(target) => {
                if !copy.exact_drag
                    && let Motion::Constrained(drag) = &self.motion
                    && let Some(sketch) = drag.preview(target)
                {
                    return Sample::Preview(target, sketch.curves);
                }
                target
            }
            Request::Confirm(target, shown) => {
                if let Motion::Constrained(drag) = &self.motion
                    && let Some(solved) = drag.confirm(&shown, target, copy.units)
                {
                    return Sample::Exact(solved.curves);
                }
                copy.state.curves = shown;
                self.start(copy);
                if !matches!(self.motion, Motion::Constrained(_)) {
                    return Sample::Refused(copy.message.clone());
                }
                target
            }
        };
        self.sample(copy, target);
        if copy.message.is_empty() {
            Sample::Exact(copy.state.curves.clone())
        } else {
            Sample::Refused(copy.message.clone())
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

impl Worker {
    pub(super) fn start(draft: &Draft, handle: Handle, anchor: Point2) -> std::io::Result<Self> {
        let (send, receive) = mpsc::channel();
        let (reply, answers) = mpsc::channel();
        let stop = CancelToken::new();
        let mut copy = draft.snapshot(stop.clone());
        let cancelled = stop.clone();
        std::thread::Builder::new()
            .name("sketch drag".into())
            .spawn(move || {
                let mut gesture = Gesture {
                    handle,
                    carried: Vec::new(),
                    anchor,
                    before: Default::default(),
                    press: (0., 0.),
                    motion: Motion::Armed,
                    sample: None,
                    released: false,
                };
                gesture.start(&mut copy);
                for request in receive {
                    if cancelled.is_cancelled() {
                        break;
                    }
                    let sample = gesture.compute(&mut copy, request);
                    if reply.send(sample).is_err() {
                        break;
                    }
                }
            })?;
        Ok(Self {
            send,
            answers,
            stop,
            running: false,
            latest: None,
            preview: None,
            confirming: false,
        })
    }

    pub(super) fn request(&mut self, target: Point2) {
        self.latest = Some(target);
    }

    pub(super) fn waiting(&self) -> bool {
        self.running || self.latest.is_some()
    }

    pub(super) fn shown(&self) -> Option<&[SketchCurve]> {
        self.preview.as_ref().map(|(_, curves)| curves.as_slice())
    }

    pub(super) fn poll(&mut self, draft: &mut Draft, camera: &Camera, released: bool) {
        if self.running {
            match self.answers.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(_) => {
                    self.preview = None;
                    draft.message =
                        crate::language::tr!(draft.lang, "The sketch solver stopped.").into();
                }
                Ok(_) if self.latest.is_some() => {}
                Ok(Sample::Preview(target, curves)) => {
                    self.preview = Some((target, curves));
                    draft.clear_message();
                }
                Ok(Sample::Exact(curves)) => {
                    if self.confirming
                        && !self
                            .shown()
                            .is_some_and(|shown| close_enough(shown, &curves, draft, camera))
                    {
                        draft.exact_drag = true;
                        draft.message = crate::language::tr!(
                            draft.lang,
                            "The solver moved the drawing on release. Drag again with exact solving."
                        )
                        .into();
                    } else {
                        draft.state.curves = curves;
                        if !self.confirming {
                            draft.clear_message();
                        }
                    }
                    self.preview = None;
                }
                Ok(Sample::Refused(message)) => {
                    if self.confirming {
                        self.preview = None;
                        draft.exact_drag = true;
                    }
                    draft.message = message;
                }
            }
            self.running = false;
        }
        let request = if let Some(target) = self.latest.take() {
            Request::Move(target)
        } else if released && let Some((target, curves)) = &self.preview {
            self.confirming = true;
            Request::Confirm(*target, curves.clone())
        } else {
            return;
        };
        self.running = self.send.send(request).is_ok();
        if !self.running {
            self.preview = None;
            draft.message = crate::language::tr!(draft.lang, "The sketch solver stopped.").into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::curve_fixtures::{line, point};

    fn fixture() -> (Draft, Camera) {
        let planes = crate::sketch_mode::draft::planes(&[], &[]);
        let mut draft = Draft::new("Sketch".into(), planes, None);
        draft.state.curves.push(line([0., 0.], [0.2, 0.]));
        let mut camera = Camera::new();
        camera.resize(988, 768);
        camera.look_along([0., 0., 1.], [0., 1., 0.]);
        (draft, camera)
    }

    #[test]
    fn only_a_confirmed_sample_can_enter_the_draft_and_a_jump_disables_preview() {
        for shift in [0.0001, 0.001] {
            let (mut draft, camera) = fixture();
            let original = draft.state.curves.clone();
            let mut shown = original.clone();
            let target = point(0.1, 0.);
            let mut solved = original.clone();
            // The held point reached its target. The far end is what jumps.
            for (c, x) in [(&mut shown, 0.2), (&mut solved, 0.2 + shift)] {
                c[0].geometry = ferritecad_document::SketchGeometry::Line {
                    start: target,
                    end: point(x, 0.),
                };
            }
            let (send, requests) = mpsc::channel();
            let (reply, answers) = mpsc::channel();
            let mut worker = Worker {
                send,
                answers,
                stop: CancelToken::new(),
                running: true,
                latest: None,
                preview: None,
                confirming: false,
            };
            reply
                .send(Sample::Preview(target, shown.clone()))
                .expect("live");
            worker.poll(&mut draft, &camera, false);
            assert_eq!(worker.shown(), Some(shown.as_slice()));
            assert_eq!(draft.state.curves, original);
            worker.poll(&mut draft, &camera, true);
            assert!(worker.waiting());
            assert!(
                matches!(requests.try_recv(),Ok(Request::Confirm(p,v)) if p==target && v==shown)
            );
            assert_eq!(draft.state.curves, original);
            reply.send(Sample::Exact(solved.clone())).expect("live");
            worker.poll(&mut draft, &camera, true);
            assert!(!worker.waiting());
            assert!(worker.shown().is_none());
            if shift < 0.001 {
                assert_eq!(draft.state.curves, solved);
                assert!(!draft.exact_drag);
            } else {
                assert_eq!(draft.state.curves, original);
                assert!(draft.exact_drag);
                assert!(!draft.message.is_empty());
            }
        }
    }

    #[test]
    fn a_grid_of_slots_reaches_the_pointer_and_releases_without_moving() {
        if !ferritecad_eval::solver_available() {
            return;
        }
        let (mut draft, camera) = fixture();
        draft.state.curves.clear();
        for i in 0..4 {
            let y = f64::from(i);
            let slot = ferritecad_document::SketchProfile::slot(point(0., y), point(1., y), 0.2)
                .expect("slot");
            draft.state.curves.extend(slot.curves);
            draft.state.constraints.extend(slot.constraints);
        }
        let handle = Handle::Point(ferritecad_document::SketchPointRef::new(
            draft.state.curves[0].id,
            ferritecad_document::SketchPointSelector::Start,
        ));
        let original = draft.state.clone();
        let mut worker = Worker::start(&draft, handle, point(0., -0.1)).expect("start");
        let target = point(0.1, -0.05);
        worker.request(target);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let mut settle = |released| {
            loop {
                worker.poll(&mut draft, &camera, released);
                if !worker.waiting() {
                    break;
                }
                assert!(std::time::Instant::now() < deadline);
                std::thread::yield_now();
            }
            (worker.shown().map(<[_]>::to_vec), draft.state.clone())
        };
        let (shown, state) = settle(false);
        let shown = shown.expect("reachable slot");
        assert_eq!(state, original);
        let (after, state) = settle(true);
        assert!(after.is_none());
        assert_ne!(state, original);
        assert!(close_enough(&shown, &state.curves, &draft, &camera));
        assert!(
            matches!(state.curves[0].geometry,ferritecad_document::SketchGeometry::Line{start,..}
            if (start.x-target.x).hypot(start.y-target.y)<1e-6)
        );
    }

    #[test]
    fn an_answer_to_a_superseded_drag_sample_is_never_displayed() {
        let mut draft = Draft::new("Sketch".into(), vec![], None);
        let (send, targets) = mpsc::channel();
        let (reply, answers) = mpsc::channel();
        let mut worker = Worker {
            send,
            answers,
            stop: CancelToken::new(),
            running: false,
            latest: None,
            preview: None,
            confirming: false,
        };
        let point = |x| Point2::new(x, 0.).expect("finite");
        worker.request(point(1.));
        worker.poll(&mut draft, &Camera::new(), false);
        assert!(matches!(targets.try_recv().expect("first"),Request::Move(p) if p==point(1.)));
        worker.request(point(2.));
        worker.request(point(3.));
        reply
            .send(Sample::Refused("obsolete".into()))
            .expect("active gesture");
        worker.poll(&mut draft, &Camera::new(), false);
        assert!(draft.message.is_empty());
        assert!(matches!(targets.try_recv().expect("latest"),Request::Move(p) if p==point(3.)));
        reply
            .send(Sample::Refused("current".into()))
            .expect("active gesture");
        worker.poll(&mut draft, &Camera::new(), false);
        assert!(!worker.waiting());
        assert_eq!(draft.message, "current");
    }
}
