// SPDX-License-Identifier: MIT
use ferritecad_scene::SketchConflict;
use ferritecad_types::ObjectId;

use crate::{ConstraintWords, sketch_facts::Source};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Conflict {
    pub(crate) sketch: ObjectId,
    identifier: String,
    name: Option<String>,
    constraints: Vec<ConstraintWords>,
    pub(crate) summary: String,
}

pub(crate) fn attach(source: &mut Source, conflicts: &[SketchConflict]) {
    let conflicts = conflicts
        .iter()
        .map(|conflict| {
            let name = source
                .objects
                .iter()
                .find(|o| o.id == conflict.sketch())
                .and_then(|o| o.name.clone());
            let constraints: Vec<_> = conflict
                .constraints()
                .iter()
                .map(|c| ConstraintWords {
                    identifier: c.id().to_string(),
                    says: c.label().to_owned(),
                })
                .collect();
            Conflict {
                sketch: conflict.sketch(),
                identifier: conflict.sketch().to_string(),
                name,
                constraints,
                summary: conflict
                    .constraints()
                    .iter()
                    .map(|c| c.label())
                    .collect::<Vec<_>>()
                    .join("; "),
            }
        })
        .collect::<Vec<_>>();
    notes(&mut source.model_tree, &conflicts);
    source.conflicts = conflicts;
}

/// Checkpoint-only changes retain the facts of the same evaluated picture.
pub(crate) fn follow(previous: Option<&mut Source>, next: &mut Source) {
    if let Some(previous) = previous {
        let conflicts = std::mem::take(&mut previous.conflicts);
        notes(&mut next.model_tree, &conflicts);
        next.conflicts = conflicts;
    }
}

fn notes(tree: &mut ferritecad_document::ModelTree, conflicts: &[Conflict]) {
    for conflict in conflicts {
        for row in &mut tree.rows {
            if row.id.0 == conflict.sketch {
                let name = conflict.name.as_deref().unwrap_or("Unnamed sketch");
                row.name = format!("⚠ {name}");
                row.note = format!("Constraint conflict: {}", conflict.summary);
            }
        }
    }
}

pub(crate) fn panel(
    ui: &mut egui::Ui,
    solved: &[ferritecad_ui::SolvedSketch<'_>],
    source: Option<&Source>,
) {
    let lang = ferritecad_ui::Language::from_ui(ui);
    let unnamed = crate::language::tr!(lang, "Unnamed sketch");
    let conflicts = source.map_or(&[][..], |s| s.conflicts.as_slice());
    let rules: Vec<Vec<_>> = conflicts
        .iter()
        .map(|c| {
            c.constraints
                .iter()
                .map(|rule| ferritecad_ui::ConflictingRule {
                    identifier: &rule.identifier,
                    says: &rule.says,
                })
                .collect()
        })
        .collect();
    let rows: Vec<_> = conflicts
        .iter()
        .zip(&rules)
        .map(|(conflict, rules)| ferritecad_ui::ConflictedSketch {
            name: conflict.name.as_deref().unwrap_or(unnamed),
            object: &conflict.identifier,
            constraints: rules,
        })
        .collect();
    ferritecad_ui::sketch_solves_panel(ui, solved, &rows);
}
