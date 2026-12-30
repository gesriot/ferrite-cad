// SPDX-License-Identifier: MIT
use super::*;
use crate::{
    SizeTable,
    document::sizes::{cell_error, input},
    formula::Formula,
};

impl Document {
    /// Check a spreadsheet against the current part without writing a transaction.
    pub fn validate_sizes(&self, table: &SizeTable) -> Result<()> {
        Candidate::read(self)?.set_sizes(table.clone())
    }
}

impl Candidate {
    /// Ordinary edits and materialisation of a row share these two setters.
    pub(crate) fn set_parameter(&mut self, id: ObjectId, text: &str) -> Result<()> {
        self.parameter_mut(id)?.expression.source = text.into();
        Ok(())
    }

    pub(crate) fn record_input(&mut self, id: ObjectId) -> Result<()> {
        if let Some(table) = &mut self.sizes
            && let Some(i) = table.column(id)
        {
            let o = &self.objects[&id];
            let row = table.checked_index()?;
            table.rows[row].cells[i] = input(&o.payload, o.suppressed)?.into();
            self.sizes_dirty = true;
        }
        Ok(())
    }

    fn apply_input(&mut self, id: ObjectId, value: &str) -> Result<()> {
        let o = self
            .objects
            .get(&id)
            .ok_or_else(|| CadError::input(format!("Unknown column {id}")))?;
        if input(&o.payload, o.suppressed)? == value {
            return Ok(());
        }
        if matches!(o.payload, ObjectPayload::Parameter(_)) {
            self.set_parameter(id, value)
        } else {
            self.set_suppressed(
                id,
                !value
                    .parse::<bool>()
                    .map_err(|_| CadError::input("Use true or false for Enabled."))?,
            )
        }
    }

    pub(crate) fn remove_sizes(&mut self, id: ObjectId) -> Result<()> {
        if self.sizes.as_ref().is_none_or(|t| t.id != id) {
            return Err(CadError::input("This size table is no longer present."));
        }
        // The ordinary objects already hold every active expression and suppression.
        self.sizes = None;
        self.sizes_dirty = true;
        Ok(())
    }

    pub(crate) fn set_sizes(&mut self, mut table: SizeTable) -> Result<()> {
        let row = table.checked_index()?;
        let old = self.sizes.take();
        if let Some(previous) = &old {
            table.id = previous.id;
            for (i, &id) in previous.columns.iter().enumerate() {
                if table.column(id).is_none() {
                    self.apply_input(id, &previous.base[i])?;
                }
            }
        }
        table.base.clear();
        for (i, &id) in table.columns.iter().enumerate() {
            let o = self
                .objects
                .get(&id)
                .ok_or_else(|| cell_error(1, i + 2, "unknown object"))?;
            let current = input(&o.payload, o.suppressed).map_err(|e| cell_error(1, i + 2, e))?;
            let base = old
                .as_ref()
                .and_then(|t| t.column(id).and_then(|c| t.base(c)))
                .unwrap_or(current);
            table.base.push(base.into());
        }
        // Switching a saved row only evaluates that row through prepare_edits.
        if old
            .as_ref()
            .is_none_or(|t| t.columns != table.columns || t.rows != table.rows)
        {
            self.check_cells(&table)?;
        }
        for (i, &id) in table.columns.iter().enumerate() {
            self.apply_input(id, table.effective(row, i))?;
        }
        self.sizes = Some(table);
        self.sizes_dirty = true;
        Ok(())
    }

    // Only parameter inputs are checked here. A dimensionally valid size may
    // still fail a modelling operation, which belongs to the rebuild job.
    fn check_cells(&self, table: &SizeTable) -> Result<()> {
        let mut params: BTreeMap<_, _> = self
            .objects
            .iter()
            .filter(|(_, r)| matches!(r.payload, ObjectPayload::Parameter(_)))
            .map(|(&id, r)| (id, r.payload.clone()))
            .collect();
        let nodes: Vec<_> = params.keys().copied().collect();
        for (r, row) in table.rows.iter().enumerate() {
            for (i, &id) in table.columns.iter().enumerate() {
                let text = table.effective(r, i);
                if let Some(ObjectPayload::Parameter(p)) = params.get_mut(&id) {
                    p.expression.source = text.into();
                } else if text.parse::<bool>().is_err() {
                    return Err(cell_error(r + 2, i + 2, "use true or false for Enabled"));
                }
            }
            let at = |id: ObjectId, e: CadError| {
                let col = table.column(id).map_or(1, |i| i + 2);
                // Expression validation wraps its cause with the object's ID.
                // A spreadsheet already has a location and a parameter heading.
                let cause = std::error::Error::source(&e)
                    .and_then(|s| s.downcast_ref::<CadError>())
                    .unwrap_or(&e);
                let reason = match cause {
                    CadError::Input { message, .. } => message.to_string(),
                    other => other.to_string(),
                };
                let name = match &self.objects[&id].payload {
                    ObjectPayload::Parameter(p) => &p.name,
                    _ => unreachable!("only parameters are evaluated here"),
                };
                cell_error(r + 2, col, format!("size ‘{}’, {name}: {reason}", row.name))
            };
            let edges =
                crate::parameters::located_references(params.iter().map(|(&id, p)| (id, p)), at)?;
            let order = crate::graph::order_with_cycle(
                &nodes,
                &edges.into_iter().collect::<Vec<_>>(),
                |remaining| {
                    let col = table
                        .columns
                        .iter()
                        .position(|id| remaining.contains_key(id))
                        .map_or(1, |i| i + 2);
                    let names = remaining
                        .keys()
                        .filter_map(|id| match &params[id] {
                            ObjectPayload::Parameter(p) => Some(p.name.as_str()),
                            _ => None,
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!(
                        "Sizes row {}, column {col}: size ‘{}’ has a parameter cycle involving {names}",
                        r + 2,
                        row.name
                    )
                },
            )?;
            let mut values = ParameterValues::default();
            for id in order {
                values
                    .update(id, params.get_mut(&id).expect("parameter node"))
                    .map_err(|err| at(id, err))?;
            }
        }
        Ok(())
    }

    pub(crate) fn rename_size_inputs(&mut self, old: &str, new: &str) -> Result<()> {
        if let Some(t) = &mut self.sizes {
            for (i, id) in t.columns.iter().enumerate() {
                if matches!(self.objects[id].payload, ObjectPayload::Parameter(_)) {
                    for text in std::iter::once(&mut t.base[i])
                        .chain(t.rows.iter_mut().map(|row| &mut row.cells[i]))
                    {
                        if !text.is_empty()
                            && let Some(s) = Formula::parse(text)?.renamed(old, new)
                        {
                            *text = s;
                            self.sizes_dirty = true;
                        }
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) fn write_sizes(&self, writer: &mut DocumentWriter<'_>) -> Result<()> {
        if let Some(t) = &self.sizes {
            if !self.removed.is_empty() {
                for (i, id) in t.columns.iter().enumerate() {
                    let o = self.objects.get(id).ok_or_else(|| {
                        cell_error(
                            1,
                            i + 2,
                            "remove this size column before deleting its object",
                        )
                    })?;
                    if matches!(o.payload, ObjectPayload::Parameter(_)) {
                        for text in std::iter::once(&t.base[i])
                            .chain(t.rows.iter().map(|row| &row.cells[i]))
                            .filter(|s| !s.is_empty())
                        {
                            for (name, _) in Formula::parse(text)?.names() {
                                let exists = self.objects.values().any(|o| {
                                    matches!(&o.payload, ObjectPayload::Parameter(p) if p.name == name)
                                });
                                if !exists {
                                    return Err(cell_error(
                                        1,
                                        i + 2,
                                        format!("sizes still use parameter {name}"),
                                    ));
                                }
                            }
                        }
                    }
                }
            }
            if self.sizes_dirty {
                writer.set_sizes(t)?;
            }
        } else if self.sizes_dirty {
            writer.remove_sizes()?;
        }
        Ok(())
    }
}
