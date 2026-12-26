// SPDX-License-Identifier: MIT
//! The native drag is created, sampled and destroyed on one thread. Never
//! move a native pointer between threads, even at the end of the gesture.
use super::{Draft, Gesture, Handle, Motion, Point2};
use ferritecad_document::SketchCurve;
use ferritecad_kernel::CancelToken;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

#[derive(Debug)]
pub(super) struct Worker {
    send: Sender<Point2>,
    answers: Receiver<Sample>,
    stop: CancelToken,
    running: bool,
    latest: Option<Point2>,
}

struct Sample {
    curves: Option<Vec<SketchCurve>>,
    message: String,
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
                for target in receive {
                    if cancelled.is_cancelled() {
                        break;
                    }
                    gesture.sample(&mut copy, target);
                    let sample = Sample {
                        curves: copy.message.is_empty().then(|| copy.state.curves.clone()),
                        message: copy.message.clone(),
                    };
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
        })
    }

    pub(super) fn request(&mut self, target: Point2) {
        self.latest = Some(target);
    }

    pub(super) fn waiting(&self) -> bool {
        self.running || self.latest.is_some()
    }

    pub(super) fn poll(&mut self, draft: &mut Draft) {
        if self.running {
            match self.answers.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(_) => draft.message = "The sketch solver stopped.".into(),
                Ok(sample) if self.latest.is_none() => {
                    if let Some(curves) = sample.curves {
                        draft.state.curves = curves;
                        draft.clear_message();
                    }
                    draft.message = sample.message;
                }
                Ok(_) => {}
            }
            self.running = false;
        }
        if let Some(target) = self.latest.take() {
            self.running = self.send.send(target).is_ok();
            if !self.running {
                draft.message = "The sketch solver stopped.".into();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        };
        let point = |x| Point2::new(x, 0.).expect("finite");
        worker.request(point(1.));
        worker.poll(&mut draft);
        assert_eq!(targets.try_recv().expect("first"), point(1.));
        worker.request(point(2.));
        worker.request(point(3.));
        reply
            .send(Sample {
                curves: None,
                message: "obsolete".into(),
            })
            .expect("active gesture");
        worker.poll(&mut draft);
        assert!(draft.message.is_empty());
        assert_eq!(targets.try_recv().expect("latest"), point(3.));
        reply
            .send(Sample {
                curves: None,
                message: "current".into(),
            })
            .expect("active gesture");
        worker.poll(&mut draft);
        assert!(!worker.waiting());
        assert_eq!(draft.message, "current");
    }
}
