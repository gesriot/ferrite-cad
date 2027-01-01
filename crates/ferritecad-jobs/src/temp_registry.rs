// SPDX-License-Identifier: MIT
//! Process-local registry of temporary directories created by this process.
//!
//! When the viewer exits without waiting for a stuck worker thread, `Drop` does
//! not run for values still on that thread's stack. Removing only the paths
//! registered here cleans this process's own `ferritecad-session-*` and
//! `.ferritecad-*.partial` directories without ever touching another window's.

use std::collections::HashSet;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

#[derive(Default)]
struct Registry {
    sessions: HashSet<PathBuf>,
    partials: HashSet<PathBuf>,
}

impl Registry {
    fn register_session(&mut self, path: PathBuf) {
        self.sessions.insert(path);
    }

    fn unregister_session(&mut self, path: &Path) {
        self.sessions.remove(path);
    }

    fn register_partial(&mut self, directory: PathBuf) {
        self.partials.insert(directory);
    }

    fn unregister_partial(&mut self, directory: &Path) {
        self.partials.remove(directory);
    }

    fn take_all(&mut self) -> (HashSet<PathBuf>, HashSet<PathBuf>) {
        (
            std::mem::take(&mut self.sessions),
            std::mem::take(&mut self.partials),
        )
    }
}

static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();

fn lock() -> std::sync::MutexGuard<'static, Registry> {
    REGISTRY
        .get_or_init(|| Mutex::new(Registry::default()))
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub(crate) fn register_session(path: PathBuf) {
    lock().register_session(path);
}

pub(crate) fn unregister_session(path: &Path) {
    lock().unregister_session(path);
}

pub(crate) fn register_partial(directory: PathBuf) {
    lock().register_partial(directory);
}

pub(crate) fn unregister_partial(directory: &Path) {
    lock().unregister_partial(directory);
}

pub(crate) fn clean_partial_directory(directory: &Path) {
    let payload = directory.join("payload");
    let _ = std::fs::remove_file(&payload);
    for suffix in ["-journal", "-wal", "-shm"] {
        let mut sidecar = payload.as_os_str().to_owned();
        sidecar.push(OsStr::new(suffix));
        let _ = std::fs::remove_file(PathBuf::from(sidecar));
    }
    let _ = std::fs::remove_dir(directory);
}

fn remove_dirs(sessions: HashSet<PathBuf>, partials: HashSet<PathBuf>) {
    for path in sessions {
        let _ = std::fs::remove_dir_all(&path);
    }
    for dir in partials {
        clean_partial_directory(&dir);
    }
}

/// Remove every `ferritecad-session-*` and `.ferritecad-*.partial` directory
/// still owned by this process. Directories created by other processes are
/// never inspected or touched.
pub fn remove_owned_temporary_dirs() {
    let (sessions, partials) = lock().take_all();
    remove_dirs(sessions, partials);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleanup_removes_only_registered_directories_and_leaves_foreign_ones() {
        let root = tempfile::tempdir().expect("temp root");
        let own_session = root.path().join("ferritecad-session-own");
        let other_session = root.path().join("ferritecad-session-other");
        let own_partial = root.path().join(".ferritecad-own.partial");
        let other_partial = root.path().join(".ferritecad-other.partial");
        for dir in [&own_session, &other_session, &own_partial, &other_partial] {
            std::fs::create_dir(dir).expect("dir");
            std::fs::write(dir.join("payload"), b"data").expect("file");
        }
        let mut registry = Registry::default();
        registry.register_session(own_session.clone());
        registry.register_partial(own_partial.clone());

        let (sessions, partials) = registry.take_all();
        remove_dirs(sessions, partials);

        assert!(!own_session.exists(), "own session directory removed");
        assert!(!own_partial.exists(), "own partial directory removed");
        assert!(
            other_session.join("payload").exists(),
            "foreign session directory untouched"
        );
        assert!(
            other_partial.join("payload").exists(),
            "foreign partial directory untouched"
        );
    }
}
