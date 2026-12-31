// SPDX-License-Identifier: MIT
//! Lazy SQLite persistence for optional assemblies and embedded external `.fcad` snapshots.

use std::collections::BTreeSet;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use ferritecad_types::{CadError, ContentHash, ImportedSourceId, Result};
use rusqlite::{OptionalExtension, params};

use super::{Document, DocumentWriter};
use crate::assembly::{
    Assembly, ComponentSource, ExternalSourceStatus, MAX_ASSEMBLY_PAYLOAD_BYTES,
    MAX_EXTERNAL_SOURCE_BYTES,
};

static SCRATCH_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Read-only view of an embedded `.fcad` component snapshot with RAII scratch cleanup.
#[derive(Debug)]
pub struct EmbeddedPartDocument {
    document: Option<Document>,
    scratch: PathBuf,
}

impl Deref for EmbeddedPartDocument {
    type Target = Document;

    fn deref(&self) -> &Self::Target {
        self.document
            .as_ref()
            .expect("embedded document live until drop")
    }
}

impl Drop for EmbeddedPartDocument {
    fn drop(&mut self) {
        if let Some(doc) = self.document.take() {
            let _ = doc.close();
        }
        let _ = std::fs::remove_file(&self.scratch);
        let mut journal = self.scratch.as_os_str().to_os_string();
        journal.push("-journal");
        let _ = std::fs::remove_file(PathBuf::from(journal));
    }
}

impl Document {
    /// Reads the optional assembly payload, returning `None` when no assembly table exists.
    pub fn assembly(&self) -> Result<Option<Assembly>> {
        let error = |e| CadError::io("reading assembly", e);
        let exists: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='assembly')",
                [],
                |r| r.get(0),
            )
            .map_err(error)?;
        if !exists {
            return Ok(None);
        }
        let row: Option<(Vec<u8>, Vec<u8>)> = self
            .conn
            .query_row(
                "SELECT payload, payload_hash FROM assembly WHERE id = 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(error)?;
        let Some((bytes, hash)) = row else {
            return Ok(None);
        };
        if bytes.len() > MAX_ASSEMBLY_PAYLOAD_BYTES {
            return Err(CadError::input("Assembly payload exceeds 16 MiB."));
        }
        if hash != ContentHash::of_bytes(&bytes).as_bytes() {
            return Err(CadError::input("Assembly checksum mismatch."));
        }
        let mut reader = bytes.as_slice();
        let assembly: Assembly = ciborium::from_reader(&mut reader)
            .map_err(|e| CadError::input_because("decoding assembly", e))?;
        if !reader.is_empty() {
            return Err(CadError::input("Trailing bytes after assembly."));
        }
        Ok(Some(assembly))
    }

    /// Reads and verifies the exact embedded `.fcad` bytes for an external component source.
    pub fn assembly_source_bytes(
        &self,
        source: ImportedSourceId,
        expected_hash: ContentHash,
        expected_len: u64,
    ) -> Result<Vec<u8>> {
        let error = |e| CadError::io(format!("reading assembly source {source}"), e);
        let exists: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='assembly_sources')",
                [],
                |r| r.get(0),
            )
            .map_err(error)?;
        if !exists {
            return Err(CadError::input(format!(
                "assembly source {source} is missing from this document"
            )));
        }
        let row: Option<(Vec<u8>, Vec<u8>, i64)> = self
            .conn
            .query_row(
                "SELECT bytes, content_hash, byte_len FROM assembly_sources WHERE id = ?1",
                params![source.to_bytes().as_slice()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(error)?;
        let (bytes, stored_hash, byte_len) = row.ok_or_else(|| {
            CadError::input(format!(
                "assembly source {source} is not stored in this document"
            ))
        })?;
        let byte_len = u64::try_from(byte_len).map_err(|_| {
            CadError::input(format!("assembly source {source} has negative byte length"))
        })?;
        if bytes.len() as u64 != byte_len || byte_len != expected_len {
            return Err(CadError::input(format!(
                "assembly source {source} length mismatch: stored {}, expected {expected_len}",
                bytes.len()
            )));
        }
        let stored_hash = ContentHash::from_slice(&stored_hash)?;
        let actual_hash = ContentHash::of_bytes(&bytes);
        if actual_hash != stored_hash || stored_hash != expected_hash {
            return Err(CadError::input(format!(
                "assembly source {source} checksum mismatch"
            )));
        }
        Ok(bytes)
    }

    /// Verifies that every external assembly component's source row exists and matches its hash,
    /// and that no orphaned rows remain in `assembly_sources`.
    pub(crate) fn check_assembly_sources(&self, assembly: Option<&Assembly>) -> Result<()> {
        let error = |e| CadError::io("checking assembly sources", e);
        let exists: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='assembly_sources')",
                [],
                |r| r.get(0),
            )
            .map_err(error)?;
        let mut referenced = BTreeSet::new();
        if let Some(assembly) = assembly {
            for comp in &assembly.components {
                if let ComponentSource::ExternalPart {
                    source,
                    source_hash,
                    source_byte_len,
                    ..
                } = &comp.source
                {
                    let _ = self.assembly_source_bytes(*source, *source_hash, *source_byte_len)?;
                    referenced.insert(*source);
                }
            }
        }
        if !exists {
            return Ok(());
        }
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM assembly_sources")
            .map_err(error)?;
        let rows = stmt
            .query_map([], |r| r.get::<_, Vec<u8>>(0))
            .map_err(error)?;
        for row in rows {
            let id = ImportedSourceId::from_slice(&row.map_err(error)?)?;
            if !referenced.contains(&id) {
                return Err(CadError::input(format!(
                    "assembly_sources contains unreferenced snapshot {id}"
                )));
            }
        }
        Ok(())
    }

    /// Opens an embedded external `.fcad` snapshot read-only via a private scratch file.
    pub fn open_assembly_source(
        &self,
        source: ImportedSourceId,
        expected_hash: ContentHash,
        expected_len: u64,
    ) -> Result<EmbeddedPartDocument> {
        let bytes = self.assembly_source_bytes(source, expected_hash, expected_len)?;
        open_bytes_read_only(&bytes)
    }

    /// Checks whether a sibling external `.fcad` file beside this document changed on disk.
    ///
    /// Never fails opening: a missing or unreadable sibling simply reports `MissingOnDisk`.
    pub fn external_source_status(
        &self,
        source_name: Option<&str>,
        source_hash: ContentHash,
    ) -> ExternalSourceStatus {
        let Some(name) = source_name.filter(|s| !s.is_empty()) else {
            return ExternalSourceStatus::MissingOnDisk;
        };
        let Some(dir) = self.path().parent() else {
            return ExternalSourceStatus::MissingOnDisk;
        };
        let candidate = dir.join(name);
        let Ok(meta) = std::fs::metadata(&candidate) else {
            return ExternalSourceStatus::MissingOnDisk;
        };
        if !meta.is_file() || meta.len() > MAX_EXTERNAL_SOURCE_BYTES as u64 {
            return ExternalSourceStatus::MissingOnDisk;
        }
        let Ok(bytes) = std::fs::read(&candidate) else {
            return ExternalSourceStatus::MissingOnDisk;
        };
        if ContentHash::of_bytes(&bytes) == source_hash {
            ExternalSourceStatus::Current
        } else {
            ExternalSourceStatus::ChangedOnDisk
        }
    }
}

/// Opens an in-memory `.fcad` byte buffer read-only via a private temporary file.
pub fn open_bytes_read_only(bytes: &[u8]) -> Result<EmbeddedPartDocument> {
    if bytes.is_empty() || bytes.len() > MAX_EXTERNAL_SOURCE_BYTES {
        return Err(CadError::input(format!(
            "external part size {} bytes is out of range",
            bytes.len()
        )));
    }
    let dir = std::env::temp_dir();
    let pid = std::process::id();
    let mut scratch = PathBuf::new();
    let mut file = None;
    for _ in 0..64 {
        let seq = SCRATCH_COUNTER.fetch_add(1, Ordering::Relaxed);
        let candidate = dir.join(format!("fcad-asm-src-{pid}-{seq}.fcad"));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(f) => {
                scratch = candidate;
                file = Some(f);
                break;
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(CadError::io("creating embedded part scratch file", err));
            }
        }
    }
    let mut file = file.ok_or_else(|| {
        CadError::io(
            "creating embedded part scratch file",
            "could not allocate a unique scratch file name",
        )
    })?;
    use std::io::Write;
    if let Err(err) = file.write_all(bytes).and_then(|()| file.flush()) {
        drop(file);
        let _ = std::fs::remove_file(&scratch);
        return Err(CadError::io("writing embedded part scratch file", err));
    }
    drop(file);
    match Document::open_read_only(&scratch) {
        Ok(document) => Ok(EmbeddedPartDocument {
            document: Some(document),
            scratch,
        }),
        Err(err) => {
            let _ = std::fs::remove_file(&scratch);
            Err(err)
        }
    }
}

impl DocumentWriter<'_> {
    /// Stores an external `.fcad` snapshot, reusing an existing row if bytes match.
    pub(crate) fn put_assembly_source(&mut self, bytes: &[u8]) -> Result<ImportedSourceId> {
        if bytes.is_empty() || bytes.len() > MAX_EXTERNAL_SOURCE_BYTES {
            return Err(CadError::input(format!(
                "external part size {} bytes exceeds the 64 MiB limit",
                bytes.len()
            )));
        }
        let hash = ContentHash::of_bytes(bytes);
        let byte_len = i64::try_from(bytes.len())
            .map_err(|_| CadError::input("external part byte length overflow"))?;
        self.tx
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS assembly_sources (
                    id           BLOB    PRIMARY KEY NOT NULL CHECK (length(id) = 16),
                    bytes        BLOB    NOT NULL,
                    content_hash BLOB    NOT NULL CHECK (length(content_hash) = 32),
                    byte_len     INTEGER NOT NULL CHECK (byte_len > 0),
                    CHECK (length(bytes) = byte_len)
                ) STRICT;
                CREATE UNIQUE INDEX IF NOT EXISTS assembly_sources_by_hash
                    ON assembly_sources(content_hash);",
            )
            .map_err(|e| CadError::io("creating assembly_sources table", e))?;
        let existing: Option<(Vec<u8>, Vec<u8>, i64)> = self
            .tx
            .query_row(
                "SELECT id, bytes, byte_len FROM assembly_sources WHERE content_hash = ?1",
                params![hash.as_bytes().as_slice()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(|e| CadError::io("looking up assembly source", e))?;
        if let Some((id, stored, stored_len)) = existing {
            if stored_len != byte_len || stored.as_slice() != bytes {
                return Err(CadError::input(
                    "assembly source hash collision or corrupt stored row",
                ));
            }
            return ImportedSourceId::from_slice(&id);
        }
        let id = ImportedSourceId::new();
        self.tx
            .execute(
                "INSERT INTO assembly_sources (id, bytes, content_hash, byte_len)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    id.to_bytes().as_slice(),
                    bytes,
                    hash.as_bytes().as_slice(),
                    byte_len,
                ],
            )
            .map_err(|e| CadError::io("writing assembly source bytes", e))?;
        Ok(id)
    }

    /// Saves the assembly payload row and reclaims any unreferenced external snapshots.
    pub(crate) fn set_assembly(&mut self, assembly: &Assembly) -> Result<()> {
        let mut bytes = Vec::new();
        ciborium::into_writer(assembly, &mut bytes)
            .map_err(|e| CadError::input_because("encoding assembly", e))?;
        if bytes.len() > MAX_ASSEMBLY_PAYLOAD_BYTES {
            return Err(CadError::input("Assembly payload exceeds 16 MiB."));
        }
        self.tx
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS assembly (
                    id           INTEGER PRIMARY KEY CHECK (id = 1),
                    payload      BLOB    NOT NULL,
                    payload_hash BLOB    NOT NULL CHECK (length(payload_hash) = 32)
                ) STRICT;",
            )
            .map_err(|e| CadError::io("creating assembly table", e))?;
        self.tx
            .execute(
                "INSERT INTO assembly (id, payload, payload_hash) VALUES (1, ?1, ?2)
                 ON CONFLICT(id) DO UPDATE SET payload = ?1, payload_hash = ?2",
                params![bytes, ContentHash::of_bytes(&bytes).as_bytes().as_slice()],
            )
            .map_err(|e| CadError::io("saving assembly", e))?;
        self.reclaim_assembly_sources(&assembly.referenced_external_sources())?;
        Ok(())
    }

    /// Drops the optional `assembly` and `assembly_sources` tables completely.
    pub(crate) fn remove_assembly(&mut self) -> Result<()> {
        self.tx
            .execute_batch(
                "DROP TABLE IF EXISTS assembly;
                 DROP TABLE IF EXISTS assembly_sources;",
            )
            .map_err(|e| CadError::io("removing assembly tables", e))
    }

    fn reclaim_assembly_sources(&mut self, keep: &BTreeSet<ImportedSourceId>) -> Result<()> {
        let exists: bool = self
            .tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='assembly_sources')",
                [],
                |r| r.get(0),
            )
            .map_err(|e| CadError::io("checking assembly_sources", e))?;
        if !exists {
            return Ok(());
        }
        if keep.is_empty() {
            self.tx
                .execute_batch("DROP TABLE IF EXISTS assembly_sources;")
                .map_err(|e| CadError::io("dropping empty assembly_sources", e))?;
            return Ok(());
        }
        let existing: Vec<Vec<u8>> = {
            let mut stmt = self
                .tx
                .prepare("SELECT id FROM assembly_sources")
                .map_err(|e| CadError::io("listing assembly_sources", e))?;
            let rows = stmt
                .query_map([], |r| r.get::<_, Vec<u8>>(0))
                .map_err(|e| CadError::io("reading assembly_sources", e))?;
            let mut ids = Vec::new();
            for r in rows {
                ids.push(r.map_err(|e| CadError::io("reading assembly_sources row", e))?);
            }
            ids
        };
        for raw in existing {
            let id = ImportedSourceId::from_slice(&raw)?;
            if !keep.contains(&id) {
                self.tx
                    .execute(
                        "DELETE FROM assembly_sources WHERE id = ?1",
                        params![raw.as_slice()],
                    )
                    .map_err(|e| CadError::io("reclaiming assembly source", e))?;
            }
        }
        Ok(())
    }
}
