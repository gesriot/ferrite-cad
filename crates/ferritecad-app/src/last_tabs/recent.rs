// SPDX-License-Identifier: MIT
//! Recent documents are independent of the tabs offered for restoration.
//! Only a successful Open or Save adds an entry. Neither private working
//! copies nor a dismissed file dialog can put a file on the list.

use super::{Folder, MAX_BYTES, MAX_PATH_HEX, PLATFORM, decode, encode};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{SystemTime, UNIX_EPOCH};

const FILE: &str = "recent-files";
const LIMIT: usize = 10;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) path: PathBuf,
    pub(crate) used_ms: u64,
}

#[derive(Clone, Debug)]
enum Change {
    Used(Entry),
    Missing(PathBuf),
}

impl Change {
    fn apply(&self, entries: &mut Vec<Entry>) {
        match self {
            Self::Used(new) => {
                entries.retain(|entry| entry.path != new.path);
                entries.insert(0, new.clone());
                entries.truncate(LIMIT);
            }
            Self::Missing(path) => entries.retain(|entry| entry.path != *path),
        }
    }
}

fn read(bytes: &[u8]) -> Option<Vec<Entry>> {
    let mut lines = std::str::from_utf8(bytes)
        .ok()?
        .strip_suffix('\n')?
        .split('\n');
    let header = lines.next()?.strip_prefix("v1 ")?;
    let (platform, count) = header.split_once(' ')?;
    let count = count.parse::<usize>().ok()?;
    if platform != PLATFORM || count > LIMIT {
        return None;
    }
    let mut entries = Vec::new();
    for _ in 0..count {
        let (ms, hex) = lines.next()?.split_once(' ')?;
        if hex.len() > MAX_PATH_HEX {
            return None;
        }
        let path = decode(hex)?;
        if entries.iter().any(|e: &Entry| e.path == path) {
            return None;
        }
        entries.push(Entry {
            path,
            used_ms: ms.parse().ok()?,
        });
    }
    lines.next().is_none().then_some(entries)
}

fn load(folder: &Folder) -> super::Outcome<Vec<Entry>> {
    match folder.read_file(folder.root.join(FILE), None) {
        Ok(Some(bytes)) => Ok(read(&bytes).unwrap_or_default()),
        Ok(None) | Err(super::LastTabsError::TooLarge(_)) => Ok(Vec::new()),
        Err(error) => Err(error),
    }
}

fn persist(folder: &Folder, change: Change) -> super::Outcome<()> {
    // Another window may have published since this one started.
    let mut entries = load(folder)?;
    change.apply(&mut entries);
    let mut bytes = format!("v1 {PLATFORM} {}\n", entries.len());
    for entry in entries {
        let path = encode(&entry.path);
        if path.len() > MAX_PATH_HEX {
            return Err(super::LastTabsError::Refused(
                "Path too long for recent files".into(),
            ));
        }
        bytes.push_str(&format!("{} {path}\n", entry.used_ms));
    }
    if bytes.len() as u64 > MAX_BYTES {
        return Err(super::LastTabsError::TooLarge(bytes.len() as u64));
    }
    folder.publish_setting(FILE, bytes.as_bytes())
}

#[derive(Default)]
pub(crate) struct Recent {
    pub(crate) entries: Vec<Entry>,
    writer: Option<(mpsc::Sender<Change>, std::thread::JoinHandle<()>)>,
}

impl Recent {
    pub(crate) fn new(folder: Option<Folder>) -> Self {
        let Some(folder) = folder else {
            return Self::default();
        };
        let entries = load(&folder).unwrap_or_default();
        let (send, receive) = mpsc::channel();
        let worker = std::thread::spawn(move || {
            for change in receive {
                if let Err(error) = persist(&folder, change) {
                    crate::journal::report(format_args!("Could not update recent files – {error}"));
                }
            }
        });
        Self {
            entries,
            writer: Some((send, worker)),
        }
    }

    fn change(&mut self, change: Change) {
        change.apply(&mut self.entries);
        if let Some((send, _)) = &self.writer {
            let _ = send.send(change);
        }
    }

    /// The folder of the newest entry that still exists.
    pub(crate) fn folder(&self) -> Option<PathBuf> {
        self.entries
            .iter()
            .filter_map(|entry| entry.path.parent())
            .find(|folder| folder.is_dir())
            .map(Path::to_owned)
    }

    pub(crate) fn remember(&mut self, path: Option<&Path>) {
        if let Some(path) = path.and_then(|path| std::path::absolute(path).ok()) {
            let used_ms = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |time| time.as_millis() as u64);
            self.change(Change::Used(Entry { path, used_ms }));
        }
    }

    pub(crate) fn choose(
        &mut self,
        path: PathBuf,
        lang: ferritecad_ui::Language,
    ) -> Result<PathBuf, crate::language::Localized> {
        // Permission and transient I/O errors belong to the normal Open path.
        if matches!(path.try_exists(), Ok(false)) {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let message = crate::language::Localized::pair(
                format!("{name} was moved or deleted. Removed from recent files."),
                format!("Файл «{name}» перемещён или удалён и убран из недавних."),
            );
            let _ = lang;
            self.change(Change::Missing(path));
            Err(message)
        } else {
            Ok(path)
        }
    }
}

impl Drop for Recent {
    fn drop(&mut self) {
        if let Some((send, worker)) = self.writer.take() {
            drop(send);
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn ten_then_eleven_files_and_a_repeat_survive_a_restart() {
        let root = tempfile::tempdir().expect("folder");
        let folder = Folder::at(root.path()).expect("folder");
        let mut recent = Recent::new(Some(folder.clone()));
        let files: Vec<_> = (0..11)
            .map(|i| root.path().join(format!("Деталь {i}.fcad")))
            .collect();
        for path in &files[..10] {
            recent.remember(Some(path));
        }
        assert_eq!(recent.entries.len(), 10);
        assert_eq!(recent.entries[9].path, files[0]);
        recent.remember(Some(&files[10]));
        assert_eq!(recent.entries[9].path, files[1]);
        recent.remember(Some(&files[4]));
        recent.remember(None);
        assert_eq!(recent.entries.len(), 10);
        assert_eq!(recent.entries[0].path, files[4]);
        assert_eq!(recent.entries[1].path, files[10]);
        let expected = recent.entries.clone();
        drop(recent);
        assert_eq!(load(&folder).expect("reload"), expected);
    }

    #[test]
    fn dialogs_start_where_the_newest_reachable_document_is() {
        let root = tempfile::tempdir().expect("folder");
        let mut recent = Recent::new(None);
        assert_eq!(recent.folder(), None);
        let parts = root.path().join("parts");
        let gone = root.path().join("gone");
        for folder in [&parts, &gone] {
            std::fs::create_dir(folder).expect("folder");
            recent.remember(Some(&folder.join("part.fcad")));
        }
        assert_eq!(recent.folder().as_deref(), Some(gone.as_path()));
        std::fs::remove_dir(&gone).expect("remove");
        assert_eq!(recent.folder().as_deref(), Some(parts.as_path()));
    }

    #[test]
    fn missing_file_names_only_that_entry_and_preserves_its_neighbors() {
        let root = tempfile::tempdir().expect("folder");
        let folder = Folder::at(root.path()).expect("folder");
        let mut recent = Recent::new(Some(folder.clone()));
        let paths = ["kept.fcad", "renamed.fcad", "deleted.fcad"].map(|p| root.path().join(p));
        for path in &paths {
            fs::write(path, b"file").expect("write");
            recent.remember(Some(path));
        }
        fs::rename(&paths[1], root.path().join("moved.fcad")).expect("rename");
        fs::remove_file(&paths[2]).expect("delete");
        for (index, path) in paths[1..].iter().enumerate() {
            let reason = recent
                .choose(path.clone(), ferritecad_ui::Language::English)
                .expect_err("missing");
            assert!(reason.contains(path.file_name().expect("name").to_str().expect("text")));
            assert_eq!(recent.entries.len(), 2 - index);
        }
        assert_eq!(
            recent.choose(paths[0].clone(), ferritecad_ui::Language::English),
            Ok(paths[0].clone())
        );
        drop(recent);
        let entries = load(&folder).expect("reload");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, paths[0]);
    }

    #[test]
    fn damage_is_repaired_and_future_versions_are_left_alone() {
        let root = tempfile::tempdir().expect("folder");
        let folder = Folder::at(root.path()).expect("folder");
        let path = root.path().join(FILE);
        let model = root.path().join("model.fcad");
        let future = b"v299 future contents\n";
        for bytes in [
            vec![255; 32],
            format!("v1 {PLATFORM} 1\n2 00\n").into_bytes(),
            vec![0; MAX_BYTES as usize + 1],
            future.to_vec(),
        ] {
            fs::write(&path, &bytes).expect("bad data");
            let mut recent = Recent::new(Some(folder.clone()));
            assert!(recent.entries.is_empty());
            recent.remember(Some(&model));
            drop(recent);
            if bytes == future {
                assert_eq!(fs::read(&path).expect("unchanged"), future);
            } else {
                assert_eq!(load(&folder).expect("repaired")[0].path, model);
            }
        }
        assert!(folder.read().expect("last tabs").is_none());
    }
}
