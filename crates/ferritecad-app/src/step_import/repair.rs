// SPDX-License-Identifier: MIT
//! Resolve lost references on the revised input. An edge choice always belongs
//! to the result immediately before its consumer, never to the displayed tip.
use super::*;
use crate::edge_selection::{Kind, Picker};
use ferritecad_document::{
    Document, EntityKind, EntityReference, ObjectPayload, ReferenceMeaning, Selection,
};
use ferritecad_eval::RebuildResult;
use ferritecad_kernel::{GeometryKernel, OperationContext, SubShapeKind};
use ferritecad_viewport::RenderSnapshot;
use std::sync::Arc;

#[derive(Default, Debug)]
pub(crate) struct Review {
    units: ferritecad_document::SketchUnits,
    pub(crate) picture: Option<Picture>,
    pub(crate) picker: Option<Picker>,
    active: (usize, usize),
    issue: Option<crate::language::Localized>,
    pub(super) lost: Vec<Lost>,
    pub(super) other: Vec<crate::language::Localized>,
}

/// Only the packed picture and its names survive the private rebuild.
#[derive(Debug)]
pub(crate) struct Picture {
    pub(crate) snapshot: Arc<RenderSnapshot>,
    pub(crate) catalogue: Vec<ferritecad_scene::CatalogueEntry>,
    pub(crate) edges: ferritecad_scene::EdgeNames,
    pub(crate) faces: ferritecad_scene::FaceNames,
    pub(crate) vertices: ferritecad_scene::VertexNames,
    pub(crate) keys: Vec<Option<ferritecad_types::ContentHash>>,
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

fn picture_issue(error: &CadError) -> crate::language::Localized {
    crate::language::Localized::pair(
        format!("Use the edge list. Cannot show the revised input: {error}"),
        format!(
            "Выберите ребро из списка. Не удалось показать новый источник: {}",
            crate::language::messages::error(ferritecad_ui::Language::Russian, error)
        ),
    )
}

impl Review {
    pub(crate) fn no_picture(&mut self, error: CadError) {
        self.picture = None;
        self.picker = None;
        self.issue = Some(picture_issue(&error));
    }

    pub(crate) fn bind(&mut self, source: &crate::sketch_facts::Source) {
        let Some(lost) = self.lost.get(self.active.0) else {
            return;
        };
        if let Some(body) = source.body_of(lost.object)
            && self.picker.as_ref().is_none_or(|p| p.body() != body)
        {
            self.picker = Some(Picker::new(source.version, body, Kind::Edge));
        }
    }

    fn pick(&mut self, ui: &mut egui::Ui) {
        let Some(picker) = &mut self.picker else {
            return;
        };
        picker.begin_frame();
        picker.status(ui);
        let (row, slot) = self.active;
        let lost = &mut self.lost[row];
        for click in picker.input(ui, Kind::Edge) {
            match click {
                Err(reason) => self.issue = Some(reason.into()),
                Ok(item) => {
                    let key = item.reference.meaning;
                    let Some(i) = lost
                        .options
                        .iter()
                        .position(|(_, edge)| edge.meaning == key)
                    else {
                        self.issue = Some(crate::language::Localized::pair(
                            "Choose an edge of the revised input.",
                            "Выберите ребро на новой детали.",
                        ));
                        continue;
                    };
                    lost.missing[slot].1 = Some(i);
                    self.issue = None;
                }
            }
        }
        if let Some(choice) = lost.missing[slot].1 {
            picker.mark(lost.options[choice].1.meaning);
        }
    }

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
        let lang = ferritecad_ui::Language::from_ui(ui);
        if !self.lost.is_empty() {
            ui.separator();
            ui.strong(crate::language::tr!(lang, "Lost references"));
            self.pick(ui);
            self.replacement(ui);
        }
        if let Some(issue) = &self.issue {
            ui.label(issue.as_str(lang));
        }
        for text in &self.other {
            ui.label(text.as_str(lang));
        }
    }

    fn replacement(&mut self, ui: &mut egui::Ui) {
        let lang = ferritecad_ui::Language::from_ui(ui);
        let edge_word = ferritecad_ui::Text::new("edge", "ребро").get(lang);
        let title = |l: &Lost, i: usize| format!("{} · {edge_word} {}", l.name, l.missing[i].0 + 1);
        let (row, slot) = self.active;
        let name = title(&self.lost[row], slot);
        let count = self.lost.iter().map(|l| l.missing.len()).sum::<usize>();
        if count > 1 {
            egui::ComboBox::from_id_salt("lost references")
                .width(ui.available_width())
                .truncate()
                .selected_text(name)
                .show_ui(ui, |ui| {
                    for (r, l) in self.lost.iter().enumerate() {
                        for (i, (index, choice)) in l.missing.iter().enumerate() {
                            let status = if choice.is_some() {
                                ferritecad_ui::Text::new("picked", "выбрано").get(lang)
                            } else {
                                ferritecad_ui::Text::new("missing", "нет").get(lang)
                            };
                            ui.selectable_value(
                                &mut self.active,
                                (r, i),
                                format!("{} · {status}", title(l, i)),
                            )
                            .on_hover_text(l.edges[*index].id.to_string());
                        }
                    }
                });
            if (row, slot) != self.active {
                self.picker = None;
                self.issue = None;
            }
        } else {
            let item = &self.lost[row];
            ui.label(name)
                .on_hover_text(item.edges[item.missing[slot].0].id.to_string());
        }
        let lost = &mut self.lost[self.active.0];
        let (index, choice) = &mut lost.missing[self.active.1];
        let revised =
            ferritecad_ui::Text::new("Revised input · endpoints", "Новый источник · концы")
                .get(lang);
        ui.label(format!("{revised} ({})", self.units.length_unit()));
        ui.add(
            egui::TextEdit::singleline(&mut lost.search)
                .hint_text(crate::language::tr!(lang, "Find edge…"))
                .desired_width(f32::INFINITY),
        );
        let filter = lost.search.to_lowercase();
        let select_edge = ferritecad_ui::Text::new("Select edge…", "Выбрать ребро…").get(lang);
        let edge_label = |label: &str| match lang {
            ferritecad_ui::Language::English => label.to_owned(),
            ferritecad_ui::Language::Russian => label
                .replacen("Edge ", "Ребро ", 1)
                .replace(") to (", ") – ("),
        };
        let selected = choice
            .and_then(|i| lost.options.get(i))
            .map_or_else(|| select_edge.to_owned(), |(s, _)| edge_label(s));
        egui::ComboBox::from_id_salt((lost.object, *index))
            .width(ui.available_width())
            .truncate()
            .selected_text(selected)
            .show_ui(ui, |ui| {
                for (i, (label, _)) in lost.options.iter().enumerate() {
                    let label = edge_label(label);
                    if (filter.is_empty() || label.to_lowercase().contains(&filter))
                        && ui.selectable_value(choice, Some(i), label).changed()
                    {
                        self.issue = None;
                    }
                }
            });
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
            review
                .other
                .push(crate::language::Localized::from_phrase(|lang| {
                    format!(
                        "{} – {}",
                        name,
                        crate::language::messages::diagnostic(lang, &failure.message)
                    )
                }));
        }
    }
    if !review.lost.is_empty() {
        // A failed consumer leaves its predecessor visible. Capture that
        // picture while the name map and kernel handles still agree.
        let loaded = ferritecad_scene::snapshot_from_rebuild(
            doc,
            built,
            kernel,
            |k, bytes| {
                let (wire, session) = k.transfer_step(bytes)?;
                ferritecad_exchange::decode(&wire, session)
            },
            &Default::default(),
            context,
        );
        context.check_cancelled()?;
        match loaded {
            Ok(s) => {
                review.picture = Some(Picture {
                    snapshot: s.snapshot.into(),
                    catalogue: s.catalogue,
                    faces: s.faces,
                    edges: s.edges,
                    vertices: s.vertices,
                    keys: s.mesh_keys,
                })
            }
            Err(e) => review.issue = Some(picture_issue(&e)),
        }
    }
    Ok(review)
}
