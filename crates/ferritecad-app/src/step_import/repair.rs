// SPDX-License-Identifier: MIT
//! Resolve lost references on the revised input. An edge choice always belongs
//! to the result immediately before its consumer, never to the displayed tip.
use super::*;
use ferritecad_document::{
    Document, EntityKind, EntityReference, ObjectPayload, ReferenceMeaning, Selection,
};
use ferritecad_eval::RebuildResult;
use ferritecad_kernel::{GeometryKernel, OperationContext, SubShapeKind};

#[derive(Default, Debug)]
pub(super) struct Review {
    units: ferritecad_document::SketchUnits,
    pub(super) lost: Vec<Lost>,
    pub(super) other: Vec<String>,
}

#[derive(Debug)]
pub(super) struct Lost {
    object: ObjectId,
    name: String,
    edges: Vec<EntityReference>,
    search: String,
    pub(super) missing: Vec<(usize, Option<usize>)>,
    pub(super) options: Vec<(String, EntityReference)>,
}

impl Review {
    pub(super) fn ready(&self) -> bool {
        self.lost
            .iter()
            .all(|lost| lost.missing.iter().all(|(_, pick)| pick.is_some()))
    }

    pub(super) fn append(&self, changes: &mut Vec<EditChange>) -> Result<()> {
        for lost in &self.lost {
            let mut edges = lost.edges.clone();
            for &(index, choice) in &lost.missing {
                let Some((_, edge)) = choice.and_then(|i| lost.options.get(i)) else {
                    return Err(CadError::input("Choose a replacement edge."));
                };
                edges[index] = *edge;
            }
            changes.push(EditChange::SetEdges {
                object: lost.object,
                edges,
            });
        }
        Ok(())
    }

    pub(super) fn fields(&mut self, ui: &mut egui::Ui) {
        if !self.lost.is_empty() {
            ui.separator();
            ui.strong("Lost references");
            ui.label(format!(
                "Choose a new edge on the revised input. Endpoints are in {}.",
                self.units.length_unit()
            ));
        }
        for lost in &mut self.lost {
            ui.add(
                egui::TextEdit::singleline(&mut lost.search)
                    .hint_text("Find edge…")
                    .desired_width(f32::INFINITY),
            );
            let filter = lost.search.to_lowercase();
            for (index, choice) in &mut lost.missing {
                ui.label(format!("{} · edge {}", lost.name, *index + 1))
                    .on_hover_text(lost.edges[*index].id.to_string());
                let selected = choice
                    .and_then(|i| lost.options.get(i))
                    .map_or("Select edge…", |(s, _)| s.as_str());
                egui::ComboBox::from_id_salt((lost.object, *index))
                    .width(ui.available_width())
                    .truncate()
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        for (i, (label, _)) in lost.options.iter().enumerate() {
                            if filter.is_empty() || label.to_lowercase().contains(&filter) {
                                ui.selectable_value(choice, Some(i), label);
                            }
                        }
                    });
            }
        }
        for text in &self.other {
            ui.label(text);
        }
    }
}

pub(super) fn review(
    doc: &Document,
    change: &EditChange,
    kernel: &mut dyn GeometryKernel,
    context: &OperationContext,
) -> Result<Review> {
    context.check_cancelled()?;
    // No model can be inspected after a refused Apply. Keep the unaccepted
    // rebuild in a private directory with the same lifetime as this read.
    let sandbox = ferritecad_jobs::DocumentSession::create_in(
        &std::env::temp_dir(),
        Default::default(),
        |path| {
            doc.snapshot_to(path)?;
            let mut copy = Document::open(path)?;
            copy.write_changes(std::slice::from_ref(change))?;
            copy.close()
        },
    )?;
    let revised = Document::open_read_only(sandbox.current().path())?;
    let built = ferritecad_eval::rebuild_cold(&revised, kernel, context)?;
    let result = losses(&revised, &built, kernel, context);
    built.release_all(kernel);
    result
}

fn losses(
    doc: &Document,
    built: &RebuildResult,
    kernel: &mut dyn GeometryKernel,
    context: &OperationContext,
) -> Result<Review> {
    let mut review = Review {
        units: doc.meta().into(),
        ..Default::default()
    };
    let objects = doc.objects()?;
    let topology = built.topology();
    for failure in built.report().failed {
        context.check_cancelled()?;
        let Some(row) = objects.iter().find(|r| r.id == failure.id) else {
            continue;
        };
        let name = row.name.as_deref().unwrap_or(&failure.kind);
        let mut collect = |previous, edges: &[EntityReference]| -> Result<bool> {
            let missing: Vec<_> = edges
                .iter()
                .enumerate()
                .filter_map(|(i, edge)| {
                    topology
                        .resolve(
                            EntityKind::Edge,
                            row.id,
                            previous,
                            std::slice::from_ref(edge),
                        )
                        .is_err()
                        .then_some((i, None))
                })
                .collect();
            let Some(input) = topology.feature(previous).filter(|_| !missing.is_empty()) else {
                return Ok(false);
            };
            let mut options = Vec::new();
            for handle in input.topology.entities(SubShapeKind::Edge) {
                context.check_cancelled()?;
                let Some(&meaning) = input.entities.get(&handle) else {
                    continue;
                };
                let Some(producer) = topology.producer(&meaning.digest) else {
                    continue;
                };
                if input.resolve(meaning).ok() != Some(handle) {
                    continue;
                }
                let edge = EntityReference::new(ReferenceMeaning {
                    producer,
                    digest: meaning.digest,
                    kind: EntityKind::Edge,
                    selection: Selection::One,
                });
                let mut label = format!("Edge {}", options.len() + 1);
                if let Ok(analytic) = kernel.analytic_edge(handle)
                    && let [Ok(p), Ok(q)] = analytic.ends.map(|v| kernel.vertex_point(v))
                {
                    let point = |p: ferritecad_types::Point3| {
                        [p.x, p.y, p.z]
                            .map(|v| {
                                format!("{:.3}", v / review.units.length_unit().per_base_unit())
                                    .trim_end_matches('0')
                                    .trim_end_matches('.')
                                    .to_owned()
                            })
                            .join(", ")
                    };
                    label.push_str(&format!(" · ({}) to ({})", point(p), point(q)));
                }
                options.push((label, edge));
            }
            review.lost.push(Lost {
                object: row.id,
                name: name.to_owned(),
                edges: edges.to_vec(),
                missing,
                options,
                search: String::new(),
            });
            Ok(true)
        };
        let repairable = match &row.payload {
            ObjectPayload::Fillet(f) => collect(f.previous, &f.edges)?,
            ObjectPayload::Chamfer(c) => collect(c.previous, &c.edges)?,
            _ => false,
        };
        if !repairable {
            review.other.push(format!("{} – {}", name, failure.message));
        }
    }
    Ok(review)
}
