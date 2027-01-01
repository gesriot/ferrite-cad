// SPDX-License-Identifier: MIT
//! All cancellation requests precede the one wait, including recovery writes.

use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const EXIT_WAIT_LIMIT: Duration = Duration::from_secs(2);

pub(crate) type Workers = Vec<Box<dyn WorkerHandle>>;

pub(crate) trait WorkerHandle {
    fn finished(&self) -> bool;
}

impl<T> WorkerHandle for JoinHandle<T> {
    fn finished(&self) -> bool {
        self.is_finished()
    }
}

// No join here, even after is_finished: a thread can still be running
// thread-local destructors. Keep the handles alive until the deadline.
pub(crate) fn wait_bounded(workers: &Workers, deadline: Instant) -> bool {
    while workers.iter().any(|worker| !worker.finished()) {
        let Some(left) = deadline.checked_duration_since(Instant::now()) else {
            return false;
        };
        std::thread::sleep(left.min(Duration::from_millis(10)));
    }
    true
}

impl crate::App {
    pub(crate) fn shutdown(&mut self) -> ! {
        if let Some(live) = &mut self.live {
            live.window.set_visible(false);
            live.normal_bounds.remember(
                &live.egui,
                self.tabs.saved_views(&self.sessions, &self.input),
            );
            live.feature_input.clear();
        }
        crate::journal::record_exit(format_args!("the event loop ended"));
        let deadline = Instant::now() + EXIT_WAIT_LIMIT;
        let mut workers = Workers::new();
        self.sessions.shutdown(&mut workers);
        self.tabs.shutdown(&mut workers);
        self.creates.cancel_and_take_workers(&mut workers);
        self.creates
            .sketch
            .cancel_workers_for_shutdown(&mut workers);
        if let Some(form) = &mut self.drawing
            && let Some(worker) = form.cancel_and_take_worker()
        {
            workers.push(worker);
        }
        for load in self.loads.running.drain(..) {
            load.cancel.cancel();
            workers.push(Box::new(load.worker));
        }
        self.exports.shutdown(&mut workers);
        for worker in self.recoveries.take_workers() {
            workers.push(Box::new(worker));
        }
        if let Some(writer) = self.recent.stop() {
            workers.push(Box::new(writer));
        }
        wait_bounded(&workers, deadline);
        ferritecad_jobs::remove_owned_temporary_dirs();
        // Even a completed load can have a live evaluator in the event
        // queue. Never race native static destructors with those threads.
        ferritecad_occt::exit_immediately(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_deadline_even_if_a_kernel_worker_ignores_cancellation() {
        let (send, receive) = std::sync::mpsc::channel::<()>();
        let stuck = std::thread::spawn(move || receive.recv_timeout(Duration::from_secs(4)));
        let workers: Workers = vec![Box::new(stuck), Box::new(std::thread::spawn(|| {}))];
        let start = Instant::now();
        assert!(!wait_bounded(&workers, start + EXIT_WAIT_LIMIT));
        assert!(start.elapsed() < Duration::from_millis(2600));
        drop(send);
        assert!(wait_bounded(
            &workers,
            Instant::now() + Duration::from_secs(1)
        ));
    }
}
