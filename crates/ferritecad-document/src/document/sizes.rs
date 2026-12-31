// SPDX-License-Identifier: MIT
//! Optional part sizes. Only the active values enter the model graph.
use super::{Document, DocumentWriter};
use crate::{ObjectKind, ObjectPayload, ObjectRecord};
use ferritecad_types::{CadError, ContentHash, ObjectId, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

mod csv;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SizeRow {
    pub name: String,
    /// An empty string inherits the original input, including its spelling.
    pub cells: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SizeTable {
    pub id: ObjectId,
    pub active: String,
    pub columns: Vec<ObjectId>,
    pub rows: Vec<SizeRow>,
    /// Recaptured by the transaction, never trusted from an edit request.
    #[serde(default)]
    pub(crate) base: Vec<String>,
}

pub(crate) fn input(payload: &ObjectPayload, suppressed: bool) -> Result<&str> {
    match payload {
        ObjectPayload::Parameter(p) => Ok(&p.expression.source),
        p if p.kind().is_some_and(ObjectKind::is_feature) => {
            Ok(if suppressed { "false" } else { "true" })
        }
        _ => Err(CadError::input("Choose a parameter or a history feature.")),
    }
}

impl SizeTable {
    pub fn from_parameters(objects: &[ObjectRecord], name: &str) -> Self {
        let mut table = Self {
            id: ObjectId::new(),
            active: name.into(),
            columns: vec![],
            rows: vec![SizeRow {
                name: name.into(),
                cells: vec![],
            }],
            base: vec![],
        };
        for o in objects {
            if let ObjectPayload::Parameter(p) = &o.payload {
                table.columns.push(o.id);
                table.base.push(p.expression.source.clone());
                table.rows[0].cells.push(String::new());
            }
        }
        table
    }

    pub fn base(&self, column: usize) -> Option<&str> {
        self.base.get(column).map(String::as_str)
    }

    pub fn column(&self, id: ObjectId) -> Option<usize> {
        self.columns.iter().position(|&c| c == id)
    }

    pub fn add_column(&mut self, o: &ObjectRecord) -> Result<()> {
        if self.column(o.id).is_some() {
            return Err(CadError::input("This column is already in Sizes."));
        }
        self.base.push(input(&o.payload, o.suppressed)?.into());
        self.columns.push(o.id);
        for row in &mut self.rows {
            row.cells.push(String::new());
        }
        Ok(())
    }

    pub fn remove_column(&mut self, column: usize) {
        self.columns.remove(column);
        self.base.remove(column);
        for row in &mut self.rows {
            row.cells.remove(column);
        }
    }

    pub fn selected(&self, name: &str) -> Result<crate::EditChange> {
        if !self.rows.iter().any(|r| r.name == name) {
            return Err(CadError::input(format!("Unknown size ‘{name}’.")));
        }
        let mut table = self.clone();
        table.active = name.into();
        Ok(crate::EditChange::SetSizes(Box::new(table)))
    }

    pub(crate) fn checked_index(&self) -> Result<usize> {
        let mut seen = BTreeSet::new();
        for (i, c) in self.columns.iter().enumerate() {
            if !seen.insert(c) {
                return Err(cell_error(1, i + 2, "duplicate column"));
            }
        }
        let mut names = BTreeSet::new();
        for (i, r) in self.rows.iter().enumerate() {
            if r.name.trim().is_empty()
                || r.name.contains(char::is_control)
                || !names.insert(&r.name)
            {
                return Err(cell_error(
                    i + 2,
                    1,
                    "enter a unique, single-line size name",
                ));
            }
            if r.cells.len() != self.columns.len() {
                return Err(cell_error(
                    i + 2,
                    2 + r.cells.len().min(self.columns.len()),
                    "wrong number of cells",
                ));
            }
        }
        self.rows
            .iter()
            .position(|r| r.name == self.active)
            .ok_or_else(|| cell_error(2, 1, "choose an existing active size"))
    }

    pub(crate) fn effective(&self, row: usize, column: usize) -> &str {
        let cell = &self.rows[row].cells[column];
        if cell.is_empty() {
            &self.base[column]
        } else {
            cell
        }
    }

    pub(super) fn check_model(&self, objects: &[ObjectRecord]) -> Result<()> {
        let row = self.checked_index()?;
        if self.columns.len() != self.base.len() {
            return Err(CadError::input("Missing size defaults."));
        }
        for (i, id) in self.columns.iter().enumerate() {
            let o = objects
                .iter()
                .find(|o| o.id == *id)
                .ok_or_else(|| cell_error(1, i + 2, "size column object is missing"))?;
            if self.effective(row, i) != input(&o.payload, o.suppressed)? {
                return Err(cell_error(
                    row + 2,
                    i + 2,
                    format!("size ‘{}’ disagrees with {id}", self.active),
                ));
            }
        }
        Ok(())
    }
}

pub(crate) fn cell_error(row: usize, col: usize, reason: impl std::fmt::Display) -> CadError {
    CadError::input(format!("Sizes row {row}, column {col}: {reason}"))
}

impl Document {
    pub fn sizes(&self) -> Result<Option<SizeTable>> {
        let error = |e| CadError::io("reading part sizes", e);
        let exists: bool = self
            .conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE name='part_sizes')",
                [],
                |r| r.get(0),
            )
            .map_err(error)?;
        if !exists {
            return Ok(None);
        }
        let (bytes, hash): (Vec<u8>, Vec<u8>) = self
            .conn
            .query_row(
                "SELECT payload, payload_hash FROM part_sizes
                 WHERE id=1 AND length(payload)<=16777216",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(error)?;
        if hash != ContentHash::of_bytes(&bytes).as_bytes() {
            return Err(CadError::input("Part sizes checksum mismatch."));
        }
        let mut reader = bytes.as_slice();
        let table: SizeTable = ciborium::from_reader(&mut reader)
            .map_err(|e| CadError::input_because("decoding part sizes", e))?;
        if !reader.is_empty() {
            return Err(CadError::input("Trailing bytes after part sizes."));
        }
        Ok(Some(table))
    }
}

impl DocumentWriter<'_> {
    pub(crate) fn remove_sizes(&mut self) -> Result<()> {
        self.tx
            .execute_batch("DROP TABLE IF EXISTS part_sizes")
            .map_err(|e| CadError::io("removing part sizes", e))
    }

    pub(crate) fn set_sizes(&mut self, table: &SizeTable) -> Result<()> {
        let mut bytes = Vec::new();
        ciborium::into_writer(table, &mut bytes)
            .map_err(|e| CadError::input_because("encoding part sizes", e))?;
        if bytes.len() > 16 * 1024 * 1024 {
            return Err(CadError::input("Part sizes exceed 16 MiB."));
        }
        self.tx
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS part_sizes (
            id INTEGER PRIMARY KEY CHECK(id=1), payload BLOB NOT NULL,
            payload_hash BLOB NOT NULL CHECK(length(payload_hash)=32)) STRICT;",
            )
            .map_err(|e| CadError::io("creating part sizes", e))?;
        self.tx
            .execute(
                "INSERT INTO part_sizes VALUES (1,?1,?2)
            ON CONFLICT(id) DO UPDATE SET payload=?1, payload_hash=?2",
                rusqlite::params![bytes, ContentHash::of_bytes(&bytes).as_bytes().as_slice()],
            )
            .map_err(|e| CadError::io("saving part sizes", e))?;
        Ok(())
    }
}
