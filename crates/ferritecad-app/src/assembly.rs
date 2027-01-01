// SPDX-License-Identifier: MIT
//! Tab-owned assembly tools. A pick carries both a durable occurrence and a
//! name in its component. No placement is ever turned into a history feature.
mod panel;
pub(crate) use panel::{bar, source_note};
mod view;

use crate::{
    language::{Language, tr},
    sketch_facts::Source,
};
use ferritecad_document::{
    Assembly, AssemblyEdit as Edit, AssemblyInstance, AssemblyMate, ComponentSource, EditChange,
    EntityKind, EntityReference, MateAnchor, MateEnd, MateKind, MateLimits, ObjectPayload,
    ReferenceMeaning,
};
use ferritecad_jobs::EditRequest;
use ferritecad_scene::Selection;
use ferritecad_types::{ObjectId, OccurrenceId, Transform, Vec3};
use ferritecad_ui::{ModelKey, ModelNavigation};
use ferritecad_viewport::RenderSnapshot;
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub(crate) struct Editor {
    pub tab: bool,
    pub can_apply: bool,
    pub pending: Option<EditRequest>,
    pub browse: bool,
    file: Option<PathBuf>,
    update: Option<(ObjectId, ObjectId)>,
    mode: Mode,
    selected: Option<OccurrenceId>,
    picked: Option<OccurrenceId>,
    editing: Option<OccurrenceId>,
    basis: Transform,
    error: Option<String>,
    step: f64,
    drag: Option<(usize, f64)>,
}

#[derive(Debug, Default)]
enum Mode {
    #[default]
    Idle,
    Insert,
    Move,
    Mate(Box<Pair>),
}

#[derive(Debug)]
struct Pair {
    id: ObjectId,
    first: Option<MateEnd>,
    over: Option<MateEnd>,
    kind: MateKind,
    flipped: bool,
    offset: f64,
    angle: f64,
    linear: Option<MateLimits>,
    angular: Option<MateLimits>,
    slide: [f64; 2],
    // Repeat the second end of a successful mate on a fresh instance.
    repeat: Option<ObjectId>,
    next: OccurrenceId,
    replace: bool,
}

impl Default for Pair {
    fn default() -> Self {
        Self {
            id: ObjectId::new(),
            first: None,
            over: None,
            kind: MateKind::Rigid,
            flipped: false,
            offset: 0.,
            angle: 0.,
            linear: None,
            angular: None,
            slide: [0.; 2],
            repeat: None,
            next: OccurrenceId::new(),
            replace: false,
        }
    }
}

fn change(edit: Edit) -> EditChange {
    EditChange::Assembly(Box::new(edit))
}

fn row(asm: &Assembly, id: OccurrenceId) -> ModelKey {
    (
        ObjectId::from_bytes(id.to_bytes()).expect("occurrence UUID"),
        Some(asm.id),
        None,
    )
}

fn instance(asm: &Assembly, key: ModelKey) -> Option<&AssemblyInstance> {
    asm.instances.iter().find(|i| row(asm, i.id) == key)
}

fn placed(
    id: OccurrenceId,
    component: ObjectId,
    placement: Transform,
    grounded: bool,
) -> EditChange {
    change(Edit::AddInstance {
        id,
        component,
        name: None,
        placement,
        grounded,
        visible: true,
    })
}

fn move_instance(
    instance: OccurrenceId,
    placement: Transform,
    grounded: Option<bool>,
) -> EditChange {
    change(Edit::MoveInstance {
        instance,
        placement: Some(placement),
        delta: None,
        grounded,
        visible: None,
        name: None,
    })
}

fn end(id: OccurrenceId, selection: &Selection, seat: bool) -> Option<MateEnd> {
    let (names, kind) = match selection {
        Selection::Face(f) => (f.meanings(), EntityKind::Face),
        Selection::Edge(e) => (e.meanings(), EntityKind::Edge),
        Selection::Vertex(v) => (v.meanings(), EntityKind::Vertex),
        _ => return None,
    };
    let [name] = names else { return None };
    let entity = EntityReference::new(ReferenceMeaning {
        producer: name.producer,
        digest: name.digest,
        kind,
        selection: ferritecad_document::Selection::One,
    });
    let anchor = match selection {
        Selection::Vertex(_) => MateAnchor::Point { entity },
        Selection::Face(f) if f.sketch_plane().is_some() => MateAnchor::Face { entity },
        Selection::Face(f) if seat && f.seat().is_some() => {
            MateAnchor::CircleCenter { entity: f.seat()? }
        }
        Selection::Edge(e) if e.circular_anchor() => MateAnchor::CircleCenter { entity },
        _ => MateAnchor::Axis { entity },
    };
    Some(MateEnd {
        instance: id,
        anchor,
    })
}

impl Pair {
    fn seating(&self) -> bool {
        self.repeat.is_none()
            && self.kind == MateKind::Rigid
            && self
                .first
                .is_some_and(|end| matches!(end.anchor, MateAnchor::CircleCenter { .. }))
    }
    fn changes(&self, asm: &Assembly, target: MateEnd) -> Option<Vec<EditChange>> {
        let mut changes = Vec::new();
        let (first, second) = if let Some(component) = self.repeat {
            let template = self.first?;
            changes.push(placed(self.next, component, Transform::IDENTITY, false));
            (
                target,
                MateEnd {
                    instance: self.next,
                    anchor: template.anchor,
                },
            )
        } else {
            (self.first?, target)
        };
        if first.instance == second.instance {
            return None;
        }
        let linear_limits = self.linear.filter(|_| self.kind.allows_linear_limits());
        let angular_limits = self.angular.filter(|_| self.kind.allows_angular_limits());
        let [x, y] = if self.kind == MateKind::Planar {
            self.slide
        } else {
            [0.; 2]
        };
        if self.replace {
            changes.push(change(Edit::UpdateMate {
                mate: self.id,
                first: Some(first),
                second: Some(second),
                kind: Some(self.kind),
                flipped: Some(self.flipped),
                name: None,
                offset_mm: Some(self.offset),
                angle_rad: Some(self.angle.to_radians()),
                slide_x_mm: Some(x),
                slide_y_mm: Some(y),
                angular_limits: Some(angular_limits),
                linear_limits: Some(linear_limits),
            }));
        } else {
            let a = asm.instance(first.instance)?;
            let b = if let Some(c) = self.repeat {
                &asm.component(c)?.name
            } else {
                &asm.instance(second.instance)?.name
            };
            changes.push(change(Edit::AddMate {
                mate: Box::new(AssemblyMate {
                    id: self.id,
                    name: format!("{} – {} · {}", a.name, b, asm.mates.len() + 1),
                    first,
                    second,
                    kind: self.kind,
                    flipped: self.flipped,
                    offset_mm: self.offset,
                    slide_x_mm: x,
                    slide_y_mm: y,
                    angle_rad: self.angle.to_radians(),
                    linear_limits,
                    angular_limits,
                }),
            }));
        }
        Some(changes)
    }
}

impl Editor {
    pub fn active(&self) -> bool {
        !matches!(self.mode, Mode::Idle) || self.file.is_some()
    }
    pub fn mating(&self) -> bool {
        matches!(self.mode, Mode::Mate(_))
    }
    pub fn chosen(&mut self, path: PathBuf) {
        self.file = Some(path);
    }
    pub fn cancel(&mut self) {
        self.mode = Mode::Idle;
        self.error = None;
        self.file = None;
        self.browse = false;
        self.pending = None;
        self.drag = None;
        self.update = None;
    }

    pub fn arrived(&mut self, source: Option<&Source>, nav: &mut ModelNavigation) {
        let Some(asm) = source.and_then(|s| s.assembly.as_ref()) else {
            *self = Self {
                tab: self.tab,
                ..Default::default()
            };
            return;
        };
        self.cancel();
        self.picked = None;
        self.editing = self
            .editing
            .filter(|id| asm.instance(*id).is_some_and(|i| i.visible));
        self.selected = self.selected.filter(|id| asm.instance(*id).is_some());
        if let Some(id) = self.selected
            && self.tab
        {
            nav.picture = false;
            nav.selected = Some(row(asm, id));
            nav.collapsed.remove(&(asm.id, None, None));
        }
    }

    fn submit(&mut self, source: &Source, path: &Path, changes: Vec<EditChange>) {
        if !self.can_apply || changes.is_empty() {
            return;
        }
        self.pending = Some(EditRequest {
            source: path.into(),
            destination: PathBuf::new(),
            expected: source.version,
            changes,
        });
        self.error = None;
    }

    fn add(
        &mut self,
        source: &Source,
        path: &Path,
        component: ObjectId,
        mut changes: Vec<EditChange>,
    ) {
        let id = OccurrenceId::new();
        let ground = source
            .assembly
            .as_ref()
            .is_none_or(|a| a.instances.is_empty());
        // Leave the first instance where it was built. Stage the next part
        // beside the current model so both picks are accessible.
        let x = if ground {
            0.
        } else {
            source
                .bounds
                .map_or(20., |(lo, hi)| f64::from(hi[0] - lo[0]) + 10.)
        };
        let Ok(t) = Transform::from_translation(Vec3 { x, y: 0., z: 0. }) else {
            return;
        };
        changes.push(placed(id, component, t, ground));
        self.selected = Some(id);
        self.submit(source, path, changes);
    }

    fn insert_body(&mut self, source: &Source, path: &Path, body: ObjectId) {
        let existing = source.assembly.as_ref().and_then(|a| {
            a.components
                .iter()
                .find(|c| matches!(c.source, ComponentSource::LocalBody { body: b } if b == body))
        });
        if let Some(c) = existing {
            self.add(source, path, c.id, vec![])
        } else {
            let id = ObjectId::new();
            self.add(
                source,
                path,
                id,
                vec![change(Edit::AddLocalComponent {
                    id,
                    body,
                    name: Some(source.object_name(body).into()),
                })],
            );
        }
    }

    fn insert_step(&mut self, source: &Source, path: &Path, import: ObjectId, key: &str) {
        let existing = source.assembly.as_ref().and_then(|a| {
            a.components.iter().find(|c| {
                matches!(&c.source, ComponentSource::StepDefinition { import: i, definition_key, .. }
                    if *i == import && definition_key == key)
            })
        });
        if let Some(c) = existing {
            self.add(source, path, c.id, vec![])
        } else {
            let id = ObjectId::new();
            self.add(
                source,
                path,
                id,
                vec![change(Edit::AddStepComponent {
                    id,
                    import,
                    definition_key: key.to_owned(),
                    name: None,
                })],
            );
        }
    }

    fn insert_file(
        &mut self,
        source: &Source,
        path: &Path,
        file: &Path,
        update: Option<(ObjectId, ObjectId)>,
    ) {
        let part = match ferritecad_jobs::prepare_external_part(file, update.map(|(_, b)| b)) {
            Ok(part) => Box::new(part),
            Err(e) => {
                self.error = Some(e.to_string());
                return;
            }
        };
        if let Some((component, _)) = update {
            self.submit(
                source,
                path,
                vec![change(Edit::UpdateExternalComponent { component, part })],
            );
        } else if let Some(c) = source.assembly.as_ref().and_then(|a| {
            a.components.iter().find(|c| {
                matches!(c.source, ComponentSource::ExternalPart { source_hash, body, .. }
                    if source_hash == part.source_hash && body == part.body)
            })
        }) {
            self.add(source, path, c.id, vec![]);
        } else {
            let id = ObjectId::new();
            self.add(
                source,
                path,
                id,
                vec![change(Edit::AddExternalComponent {
                    id,
                    part,
                    name: None,
                })],
            );
        }
    }

    pub fn hover(&mut self, id: Option<OccurrenceId>, selection: &Selection) -> bool {
        let Mode::Mate(pair) = &mut self.mode else {
            return false;
        };
        let next = id.and_then(|id| end(id, selection, pair.seating()));
        let changed = next != pair.over;
        pair.over = next;
        changed
    }

    pub fn pick<P>(
        &mut self,
        scene: &crate::LiveScene<P>,
        draw: Option<usize>,
        selection: &Selection,
        snapshot: &RenderSnapshot,
        nav: &mut ModelNavigation,
        ctx: &egui::Context,
    ) -> bool {
        let (Some(source), Some(path)) = (&scene.edit_source, &scene.document) else {
            return false;
        };
        let id = draw.and_then(|d| scene.faces.occurrence(d, snapshot));
        let double = ctx.input(|i| {
            i.pointer
                .button_double_clicked(egui::PointerButton::Primary)
        });
        let lang = Language::of(ctx);
        let Some(asm) = source.assembly.as_ref() else {
            return false;
        };
        let inst = id.and_then(|id| asm.instance(id));
        self.picked = inst.map(|i| i.id);
        if let Mode::Mate(pair) = &mut self.mode {
            let Some(target) = self
                .picked
                .and_then(|id| end(id, selection, pair.seating()))
            else {
                self.error = Some(
                    tr!(
                        lang,
                        "Choose one named face, edge or vertex on an instance."
                    )
                    .into(),
                );
                return true;
            };
            self.error = None;
            if pair.first.is_none() {
                pair.first = Some(target);
                pair.over = None;
            } else if let Some(changes) = pair.changes(asm, target) {
                self.selected = Some(if pair.repeat.is_some() {
                    pair.next
                } else {
                    target.instance
                });
                self.submit(source, path, changes);
            } else {
                self.error = Some(tr!(lang, "Pick a different instance.").into());
            }
            return true;
        }
        let Some(i) = inst else { return false };
        self.selected = Some(i.id);
        if double {
            self.editing = Some(i.id);
        }
        if self.tab || double {
            crate::commands::select_row(source, nav, row(asm, i.id));
            nav.picture = true;
            return true;
        }
        false
    }
}
