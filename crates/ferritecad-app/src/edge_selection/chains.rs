// SPDX-License-Identifier: MIT
//! Expand a viewport gesture on the accepted picture, then discard geometry.
//! Only individual, exactly resolved names enter a feature draft.
mod topology;
use super::*;
use ferritecad_scene::SceneItem;
use ferritecad_viewport::{Camera, FacePickId, PixelRect, Visibility};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Tangent,
    Loop,
    All,
}

#[derive(Debug, Clone)]
pub(super) struct Batch {
    body: ObjectId,
    version: DocumentVersion,
    kind: Kind,
    items: Vec<(Marked, PickedEntity)>,
}

impl Batch {
    fn read<P>(
        scene: &crate::LiveScene<P>,
        snapshot: &RenderSnapshot,
        marks: Vec<Marked>,
    ) -> Option<Self> {
        let (kind, i) = match *marks.first()? {
            Marked::Edge(e) => (Kind::Edge, snapshot.definition_of_edge(e)?),
            Marked::Face(f) => (Kind::Face, snapshot.definition_of_face(f)?),
            _ => return None,
        };
        let SceneItem::Body(body) = scene.catalogue.get(i)?.item else {
            return None;
        };
        if !scene.visibility.shows(i, snapshot) {
            return None;
        }
        let items = marks
            .into_iter()
            .map(|mark| {
                let names = match mark {
                    Marked::Edge(e)
                        if kind == Kind::Edge && snapshot.definition_of_edge(e) == Some(i) =>
                    {
                        scene.edges.of(e, snapshot)
                    }
                    Marked::Face(f)
                        if kind == Kind::Face && snapshot.definition_of_face(f) == Some(i) =>
                    {
                        scene.faces.of(f, snapshot)
                    }
                    _ => return None,
                };
                let [name] = names else { return None };
                Some((mark, kind.reference(name)))
            })
            .collect::<Option<_>>()?;
        Some(Self {
            body,
            version: scene.edit_source.as_ref()?.version,
            kind,
            items,
        })
    }

    fn toggle(&mut self, other: Self) {
        if self.body != other.body || self.kind != other.kind || self.version != other.version {
            *self = other;
            return;
        }
        let all = other
            .items
            .iter()
            .all(|(m, _)| self.items.iter().any(|(s, _)| s == m));
        if all {
            self.items
                .retain(|(m, _)| !other.items.iter().any(|(s, _)| s == m));
        } else {
            for entry in other.items {
                if !self.items.iter().any(|(m, _)| *m == entry.0) {
                    self.items.push(entry);
                }
            }
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Chains {
    last: Option<(Instant, Marked, egui::Pos2)>,
    selected: Option<Batch>,
    expanded: bool,
    options: Vec<(ferritecad_ui::Text, Option<Batch>)>,
    popup: Option<egui::Pos2>,
}

impl Chains {
    fn double(&mut self, mark: Marked, at: egui::Pos2, now: Instant) -> bool {
        let previous = self.last.take();
        if matches!(mark, Marked::Edge(_)) {
            if let Some((then, other, point)) = previous
                && mark == other
                && at.distance(point) <= 5.
                && now.duration_since(then) <= Duration::from_millis(400)
            {
                return true;
            }
            self.last = Some((now, mark, at));
        }
        false
    }

    fn groups<P>(
        &mut self,
        scene: &crate::LiveScene<P>,
        snapshot: &RenderSnapshot,
        mark: Marked,
        face: FacePickId,
        double: bool,
    ) {
        use crate::language::text;
        self.options.clear();
        let mut add = |label, marks| {
            self.options
                .push((label, Batch::read(scene, snapshot, marks)))
        };
        match mark {
            Marked::Edge(edge) => {
                let Some(i) = snapshot.definition_of_edge(edge) else {
                    return;
                };
                let topo = topology::Topology::new(snapshot, i);
                add(
                    text!("Tangent chain"),
                    topo.edges(edge, face, Group::Tangent),
                );
                if !double && snapshot.edge_bounds_face(edge, face) {
                    add(text!("Face loop"), topo.edges(edge, face, Group::Loop));
                    add(
                        text!("All edges of face"),
                        topo.edges(edge, face, Group::All),
                    );
                }
            }
            Marked::Face(seed) => {
                let Some(i) = snapshot.definition_of_face(seed) else {
                    return;
                };
                let topo = topology::Topology::new(snapshot, i);
                add(text!("Tangent faces"), topo.tangent_faces(seed));
                let mesh = &snapshot.meshes()[i];
                let ordinal = (seed.to_raw() - mesh.pick_bases()[0] - 1) as usize;
                if let Some(group) = details::groups(mesh)
                    .into_iter()
                    .find(|g| g.recessed && g.faces.contains(&ordinal))
                {
                    let faces = group
                        .faces
                        .into_iter()
                        .map(|j| Marked::Face(snapshot.face_of(i, j).expect("face of this mesh")))
                        .collect();
                    add(text!("Same hole or pocket"), faces);
                }
            }
            _ => {}
        }
    }

    #[cfg(test)]
    pub(crate) fn check_recess(
        &mut self,
        picture: ferritecad_scene::LoadedScene,
        expected: &[EntityReference],
    ) {
        let snapshot = &picture.snapshot;
        let mut scene = crate::LiveScene::new(
            None,
            (),
            picture.catalogue,
            picture.faces,
            picture.edges,
            picture.vertices,
            crate::Visibility::new(snapshot),
            vec![],
        );
        scene.edit_source = picture.edit_source.map(Into::into);
        let mut found = 0;
        let mut checked = 0;
        for i in 0..snapshot.face_count() {
            let Some(face) = snapshot.face_of(0, i) else {
                continue;
            };
            let [name] = scene.faces.of(face, snapshot) else {
                continue;
            };
            checked += 1;
            self.groups(&scene, snapshot, Marked::Face(face), face, false);
            let actual = self
                .options
                .iter()
                .find(|(label, _)| label.en == "Same hole or pocket");
            if expected
                .iter()
                .any(|e| e.meaning == Kind::Face.meaning(name))
            {
                found += 1;
                let batch = actual
                    .and_then(|(_, b)| b.as_ref())
                    .expect("complete recess");
                assert_eq!(batch.items.len(), expected.len());
                for (_, item) in &batch.items {
                    assert!(expected.iter().any(|e| e.meaning == item.reference.meaning));
                }
            } else {
                assert!(actual.is_none(), "support face {i} offered as a recess");
            }
        }
        assert_eq!(found, expected.len());
        assert!(checked > found, "a support face was checked");
        self.options.clear();
    }

    fn buttons(&mut self, ui: &mut egui::Ui) -> Option<Batch> {
        let lang = ferritecad_ui::Language::from_ui(ui);
        let mut selected = None;
        for (label, batch) in &mut self.options {
            let response = ui.add_enabled(batch.is_some(), egui::Button::new(label.get(lang)));
            if response
                .on_disabled_hover_text(crate::language::tr!(
                    lang,
                    "Some members have no unique name."
                ))
                .clicked()
            {
                selected = batch.take();
            }
        }
        selected
    }

    pub(crate) fn paint(
        &self,
        ctx: &egui::Context,
        camera: &Camera,
        region: PixelRect,
        snapshot: &RenderSnapshot,
        visible: &Visibility,
        plane: Option<ferritecad_viewport::SectionPlane>,
    ) {
        if let Some(batch) = &self.selected
            && self.expanded
        {
            let marks: Vec<_> = batch.items.iter().map(|(m, _)| *m).collect();
            paint::paint_marks(
                ctx,
                camera,
                region,
                snapshot,
                visible,
                plane,
                (&marks, None, &BTreeMap::new()),
            );
        }
    }
}

impl crate::sketch::Editor {
    pub(crate) fn group_click(
        &mut self,
        scene: &crate::LiveScene<crate::PreparedSnapshot>,
        (mark, face): (Marked, FacePickId),
        at: egui::Pos2,
        context: bool,
        shift: bool,
    ) -> bool {
        // Repeated wall clicks place a hook, even inside the double-click interval.
        if !context && self.shells.placing_hook() {
            self.chains.last = None;
            return false;
        }
        let form = self.picker().is_some();
        if self.active() && !form {
            // The first click can supply the input that opens an edge list.
            // Keep the gesture across that transition, without expanding yet.
            self.chains.last =
                (!context && matches!(mark, Marked::Edge(_))).then(|| (Instant::now(), mark, at));
            return false;
        }
        let snapshot = scene.prepared.snapshot();
        let chains = &mut self.chains;
        if context {
            if !shift && !form {
                chains.selected = None;
                chains.expanded = false;
            }
            chains.last = None;
            chains.groups(scene, snapshot, mark, face, false);
            if form && !chains.options.is_empty() {
                chains.popup = Some(at);
            }
            return form;
        }
        let double = chains.double(mark, at, Instant::now());
        let next = if double {
            chains.groups(scene, snapshot, mark, face, true);
            chains.options.pop().and_then(|(_, batch)| batch)
        } else if !form {
            Batch::read(scene, snapshot, vec![mark])
        } else {
            return false;
        };
        if let Some(picker) = self.picker() {
            if let Some(group) = next {
                picker.queue(group, shift.then_some(mark));
            }
            return true;
        }
        self.chains.expanded = double || shift;
        if shift
            && let Some(previous) = &mut self.chains.selected
            && let Some(batch) = next.clone()
        {
            if double {
                // The first click already toggled the seed.
                let mut rest = batch;
                rest.items.retain(|entry| entry.0 != mark);
                previous.toggle(rest);
            } else {
                previous.toggle(batch);
            }
            return false;
        }
        self.chains.selected = next;
        false
    }

    pub(crate) fn group_menu(&mut self, ui: &mut egui::Ui) -> bool {
        if let Some(batch) = self.chains.buttons(ui) {
            self.chains.expanded = true;
            if ui.input(|i| i.modifiers.shift)
                && let Some(old) = &mut self.chains.selected
            {
                old.toggle(batch)
            } else {
                self.chains.selected = Some(batch);
            }
            ui.ctx().request_repaint();
            return true;
        }
        false
    }

    pub(crate) fn form_groups(&mut self, ctx: &egui::Context) {
        let Some(at) = self.chains.popup else { return };
        if self.picker().is_none() {
            self.chains.popup = None;
            return;
        }
        let mut chosen = None;
        let area = egui::Area::new(egui::Id::new("pick more"))
            .fixed_pos(at)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    chosen = self.chains.buttons(ui);
                })
            });
        if chosen.is_some()
            || area.response.clicked_elsewhere()
            || ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            self.chains.popup = None;
            ctx.request_repaint();
        }
        if let Some(batch) = chosen
            && let Some(picker) = self.picker()
        {
            picker.queue(
                batch,
                ctx.input(|i| i.modifiers.shift).then_some(Marked::Nothing),
            );
        }
    }

    // Only the command seeded from this selection may adopt the set.
    pub(crate) fn adopt_group(&mut self, scene: &crate::workspace::Scene<'_>) {
        let expanded = std::mem::take(&mut self.chains.expanded);
        let Some(batch) = self.chains.selected.take() else {
            return;
        };
        let [seed] = scene.selection_names else {
            return;
        };
        if let Some(picker) = self.picker()
            && batch.kind == picker.primary
            && batch.body == picker.body
            && expanded
            && matches!(
                (batch.kind, seed.kind),
                (Kind::Edge, ferritecad_kernel::SubShapeKind::Edge)
                    | (Kind::Face, ferritecad_kernel::SubShapeKind::Face)
            )
        {
            picker.queue(batch, None);
        }
    }
}

impl Picker {
    fn queue(&mut self, batch: Batch, toggle: Option<Marked>) {
        if self.primary != batch.kind || self.body != batch.body || self.version != batch.version {
            let reason = crate::language::tr!(self.lang, "Choose geometry on the current body.");
            self.receive(self.primary, Err(reason.into()));
        } else {
            self.groups.push((batch, toggle));
        }
    }

    pub(super) fn expand(
        &mut self,
        kind: Kind,
        entries: &mut Vec<PickedEntity>,
        refusal: &mut Option<String>,
    ) -> bool {
        let mut changed = false;
        if kind != self.primary {
            return false;
        }
        for (group, mode) in self.groups.drain(..) {
            if self.stale
                || self.view_only
                || self.blocked.is_some()
                || group
                    .items
                    .iter()
                    .any(|(m, item)| self.names.get(&item.reference.meaning) != Some(m))
            {
                *refusal = Some(Self::stale_msg(self.lang).into());
                continue;
            }
            let contains = |item: &PickedEntity| {
                entries
                    .iter()
                    .any(|e| e.reference.meaning == item.reference.meaning)
            };
            let remove = match mode {
                Some(Marked::Nothing) => group.items.iter().all(|(_, v)| contains(v)),
                Some(seed) => group.items.iter().any(|(m, v)| *m == seed && !contains(v)),
                None => false,
            };
            if mode.is_none() {
                entries.clear();
            }
            for (_, item) in group.items {
                if let Some(i) = entries
                    .iter()
                    .position(|e| e.reference.meaning == item.reference.meaning)
                {
                    if remove {
                        entries.remove(i);
                    }
                } else if !remove {
                    entries.push(item);
                }
            }
            *refusal = None;
            changed = true;
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn double_click_across_opening_fillet_expands_the_rim_and_clear_removes_it() {
        use crate::fillets::tests::{click, frame, painted, session_apply::fixture};
        use crate::sessions::tests::add_fillet::form_picking::live_scene;
        if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
            return;
        }
        let Some(mut gpu) = crate::feature_input::tests::renderer() else {
            return;
        };
        let (_root, path, source) = fixture(4);
        let scene = live_scene(&mut gpu, &path);
        let snapshot = scene.prepared.snapshot();
        let topo = topology::Topology::new(snapshot, 0);
        let edge = (0..snapshot.edge_count())
            .filter_map(|i| snapshot.edge_of(0, i))
            .find(|&e| topo.edges(e, FacePickId::NOTHING, Group::Tangent).len() == 8)
            .expect("rounded rim");
        let hit = (Marked::Edge(edge), FacePickId::NOTHING);
        let point = egui::pos2(300., 200.);
        let seed = Kind::Edge.reference(
            Kind::Edge
                .unique(
                    scene.edges.of(edge, snapshot),
                    ferritecad_ui::Language::English,
                )
                .expect("name"),
        );
        let mut editor = crate::sketch::Editor::default();
        assert!(!editor.group_click(&scene, hit, point, false, false));
        assert!(editor.fillets.begin_selected(
            &path,
            &source,
            source.fillet_bodies[0].body,
            Some(seed)
        ));
        editor
            .picker()
            .expect("form")
            .bind(&scene, Some(source.version));
        editor.chains.last.as_mut().expect("first click").0 = Instant::now();
        assert!(editor.group_click(&scene, hit, point, false, false));
        let ctx = egui::Context::default();
        frame(&ctx, &mut editor.fillets, false);
        assert!(painted(
            &frame(&ctx, &mut editor.fillets, false),
            "8 selected"
        ));
        for count in ["7 selected", "8 selected"] {
            editor
                .picker()
                .expect("form")
                .click(&scene, Some(source.version), hit.0);
            assert!(painted(&frame(&ctx, &mut editor.fillets, false), count));
        }
        click(&ctx, &mut editor.fillets, "Clear");
        assert!(painted(
            &frame(&ctx, &mut editor.fillets, false),
            "0 selected"
        ));
    }

    #[test]
    fn only_a_second_nearby_click_on_the_same_edge_expands() {
        let mark = Marked::Edge(ferritecad_viewport::EdgePickId::NOTHING);
        let now = Instant::now();
        let at = egui::pos2(4., 8.);
        let mut c = Chains::default();
        assert!(!c.double(mark, at, now));
        assert!(c.double(mark, at, now + Duration::from_millis(220)));
        assert!(!c.double(mark, at, now + Duration::from_millis(250)));
        assert!(!c.double(mark, at, now + Duration::from_millis(700)));
        assert!(!c.double(mark, egui::pos2(20., 20.), now + Duration::from_millis(710)));
    }
}
