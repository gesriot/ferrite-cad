// SPDX-License-Identifier: MIT
//! Bounded worker shutdown and immediate process termination.

use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Total wall-clock budget spent waiting for cancelled background threads
/// after the user confirms exit and the window is hidden.
pub(crate) const EXIT_WAIT_LIMIT: Duration = Duration::from_secs(2);

/// Any background thread handle that can be polled without blocking and joined
/// once finished.
pub(crate) trait WorkerHandle: Send {
    fn is_finished(&self) -> bool;
    fn join_finished(self: Box<Self>);
}

impl<T: Send + 'static> WorkerHandle for JoinHandle<T> {
    fn is_finished(&self) -> bool {
        JoinHandle::is_finished(self)
    }

    fn join_finished(self: Box<Self>) {
        let _ = (*self).join();
    }
}

/// Summary of a bounded worker shutdown pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ShutdownOutcome {
    pub(crate) joined_workers: usize,
    pub(crate) abandoned_workers: usize,
    pub(crate) recovery_finished: bool,
}

impl ShutdownOutcome {
    pub(crate) fn has_live_threads(self) -> bool {
        self.abandoned_workers > 0 || !self.recovery_finished
    }
}

/// Poll cancelled workers until all finish or `budget` elapses.
///
/// The recovery worker is tracked separately so pending `Ending::Retire`
/// removals finish before process termination. Finished handles are joined;
/// handles that outlive `budget` are detached without blocking so the caller
/// can remove this process's temporary directories and terminate immediately.
pub(crate) fn wait_bounded(
    mut workers: Vec<Box<dyn WorkerHandle>>,
    mut recovery_worker: Option<JoinHandle<()>>,
    budget: Duration,
) -> ShutdownOutcome {
    let deadline = Instant::now() + budget;
    let mut joined_workers = 0;
    let mut recovery_finished = recovery_worker.is_none();

    loop {
        let mut i = 0;
        while i < workers.len() {
            if workers[i].is_finished() {
                let handle = workers.swap_remove(i);
                handle.join_finished();
                joined_workers += 1;
            } else {
                i += 1;
            }
        }
        if let Some(worker) = recovery_worker.as_ref()
            && worker.is_finished()
        {
            if let Some(worker) = recovery_worker.take() {
                let _ = worker.join();
            }
            recovery_finished = true;
        }
        if workers.is_empty() && recovery_finished {
            break;
        }
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        let remaining = deadline.saturating_duration_since(now);
        std::thread::sleep(remaining.min(Duration::from_millis(10)));
    }

    let abandoned_workers = workers.len();
    drop(workers);
    drop(recovery_worker);

    ShutdownOutcome {
        joined_workers,
        abandoned_workers,
        recovery_finished,
    }
}

/// Clean up process-owned temporary directories and terminate immediately when
/// any background thread outlived the bounded wait.
pub(crate) fn finish_exit(outcome: ShutdownOutcome) {
    if outcome.has_live_threads() {
        ferritecad_jobs::remove_owned_temporary_dirs();
        ferritecad_occt::exit_immediately(0);
    }
}
