// SPDX-License-Identifier: MIT
use super::*;
use std::collections::BTreeMap;

// Tree suffixes such as "#2" depend on order. Never use one as an identity.
fn feature_names(objects: &[ObjectRecord]) -> BTreeMap<String, Option<ObjectId>> {
    let mut names = BTreeMap::new();
    for o in objects {
        let label = o.payload.tree_label(o.name.as_deref());
        let feature = o.payload.kind().is_some_and(ObjectKind::is_feature);
        names
            .entry(format!("{} enabled", label.trim()))
            .and_modify(|id| *id = None)
            .or_insert(feature.then_some(o.id));
    }
    names
}

impl SizeTable {
    /// Resolve column labels in the destination document. The edit transaction
    /// checks every expression against its row before committing the table.
    pub fn from_csv(text: &str, objects: &[ObjectRecord], previous: Option<&Self>) -> Result<Self> {
        let text = text.strip_prefix('\u{feff}').unwrap_or(text);
        // The first column is Size. Later quoted labels may contain either separator.
        let delimiter = text
            .lines()
            .next()
            .and_then(|s| s.chars().find(|c| matches!(c, ',' | ';')))
            .unwrap_or(',');
        let mut records = parse(text, delimiter)?;
        while records.len() > 1
            && records
                .last()
                .is_some_and(|row| row.iter().all(|s| s.trim().is_empty()))
        {
            records.pop();
        }
        let mut records = records.into_iter();
        let header = records
            .next()
            .ok_or_else(|| cell_error(1, 1, "missing header"))?;
        if !header[0].trim().eq_ignore_ascii_case("size") {
            return Err(cell_error(1, 1, "expected Size"));
        }
        let mut t = Self::from_parameters(&[], "");
        t.rows.clear();
        let names = feature_names(objects);
        let mut features = Vec::new();
        for (i, column) in header.iter().enumerate().skip(1) {
            let name = column.trim();
            let named = match names.get(name) {
                Some(None) => {
                    return Err(cell_error(
                        1,
                        i + 1,
                        format!("ambiguous or invalid feature ‘{name}’, use enabled:UUID"),
                    ));
                }
                other => other.copied().flatten(),
            };
            let found = objects
                .iter()
                .find(|o| match &o.payload {
                    ObjectPayload::Parameter(p) => p.name == name,
                    p if p.kind().is_some_and(ObjectKind::is_feature) => {
                        named == Some(o.id)
                            || name
                                .strip_prefix("enabled:")
                                .is_some_and(|s| s == o.id.to_string())
                    }
                    _ => false,
                })
                .ok_or_else(|| cell_error(1, i + 1, format!("unknown column ‘{name}’")))?;
            if named.is_some() || name.starts_with("enabled:") {
                features.push(i - 1);
            }
            t.add_column(found).map_err(|e| cell_error(1, i + 1, e))?;
            if let Some(base) = previous.and_then(|p| p.column(found.id).and_then(|j| p.base(j))) {
                t.base[i - 1] = base.into();
            }
        }
        for record in records {
            let mut fields = record.into_iter();
            let name = fields.next().expect("a record always has a field");
            let mut cells: Vec<_> = fields.map(|s| s.replace(',', ".")).collect();
            for &i in &features {
                if let Some(value) = cells.get_mut(i) {
                    value.make_ascii_lowercase();
                }
            }
            t.rows.push(SizeRow { name, cells });
        }
        t.active = previous
            .map(|p| p.active.clone())
            .filter(|a| t.rows.iter().any(|r| &r.name == a))
            .or_else(|| t.rows.first().map(|r| r.name.clone()))
            .unwrap_or_default();
        t.checked_index()?;
        Ok(t)
    }

    pub fn to_csv(&self, objects: &[ObjectRecord], semicolon: bool) -> Result<String> {
        self.checked_index()?;
        let sep = if semicolon { ';' } else { ',' };
        let mut text = String::new();
        let mut record = |fields: Vec<String>| {
            for (i, s) in fields.into_iter().enumerate() {
                if i > 0 {
                    text.push(sep);
                }
                if s.contains([sep, '"', '\r', '\n']) {
                    text.push('"');
                    text.push_str(&s.replace('"', "\"\""));
                    text.push('"');
                } else {
                    text.push_str(&s);
                }
            }
            text.push_str("\r\n");
        };
        let mut header = vec!["Size".into()];
        let names = feature_names(objects);
        for (i, id) in self.columns.iter().enumerate() {
            let o = objects
                .iter()
                .find(|o| o.id == *id)
                .ok_or_else(|| cell_error(1, i + 2, "unknown column"))?;
            header.push(match &o.payload {
                ObjectPayload::Parameter(p) => p.name.clone(),
                _ => {
                    let label =
                        format!("{} enabled", o.payload.tree_label(o.name.as_deref()).trim());
                    if names.get(&label) == Some(&Some(*id)) {
                        label
                    } else {
                        format!("enabled:{id}")
                    }
                }
            });
        }
        record(header);
        for row in &self.rows {
            record(
                std::iter::once(row.name.clone())
                    .chain(row.cells.iter().map(|c| {
                        if semicolon {
                            c.replace('.', ",")
                        } else {
                            c.clone()
                        }
                    }))
                    .collect(),
            );
        }
        Ok(text)
    }
}

/// A quoted field may contain separators, newlines and doubled quotes.
fn parse(text: &str, sep: char) -> Result<Vec<Vec<String>>> {
    let mut chars = text.chars().peekable();
    let mut rows = Vec::new();
    let mut row = Vec::new();
    while chars.peek().is_some() || !row.is_empty() {
        let mut cell = String::new();
        let invalid = |reason: &str| cell_error(rows.len() + 1, row.len() + 1, reason);
        if chars.next_if_eq(&'"').is_some() {
            loop {
                match chars.next() {
                    Some('"') if chars.next_if_eq(&'"').is_some() => cell.push('"'),
                    Some('"') => break,
                    Some(c) => cell.push(c),
                    None => return Err(invalid("unclosed quote")),
                }
            }
        } else {
            while let Some(c) = chars.next_if(|&c| c != sep && !matches!(c, '\n' | '\r')) {
                if c == '"' {
                    return Err(invalid("unexpected quote"));
                }
                cell.push(c);
            }
        }
        let end = match chars.next() {
            Some(c) if c == sep => false,
            Some('\r') => {
                chars.next_if_eq(&'\n');
                true
            }
            Some('\n') | None => true,
            _ => return Err(invalid("unexpected text after quote")),
        };
        row.push(cell);
        if end {
            rows.push(std::mem::take(&mut row));
        }
    }
    Ok(rows)
}
