// SPDX-License-Identifier: MIT
//! One saved-object form, painting its disposable drawing over the viewport.
mod background;
mod constraint_panel;
mod corners;
mod curve_tools;
mod draft;
mod drag;
mod geometry;
mod integration;
mod issues;
mod mirror;
mod offset;
mod paint;
mod patterns;
mod point_line;
mod prediction;
mod projections;
pub(crate) mod repairs;
mod rules;
pub(crate) use geometry::{curve_distance, projected, screen, trace};
pub(crate) use rules::handles;
mod profiles;
mod shapes;
mod snapping;
mod spline;
mod support;
#[cfg(test)]
pub(crate) use integration::apply_viewport_input;
pub(crate) use integration::{input_editable, sync};

#[cfg(test)]
pub(crate) mod tests;

use crate::sketch::accepted::Accepted;
use crate::sketch_facts::{SketchStart, Source};
use draft::{Draft, Pending, Plane, Tool};
use ferritecad_document::{DocumentVersion, ObjectPayload, Point2, SketchCurve};
use ferritecad_jobs::EditRequest;
use ferritecad_types::{ObjectId, StableEntityId};
use ferritecad_viewport::Camera;
use rules::Selection;
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub(crate) struct Editor {
    links: projections::Links,
    draft: Option<Draft>,
    pub(crate) resume: Option<crate::step_import::Resume>,
    source: PathBuf,
    version: Option<DocumentVersion>,
    pending: Option<EditRequest>,
    look: bool,
    repair: repairs::Cache,
    zoom_repair: Option<ferritecad_eval::ProfileMark>,
    gesture: Option<drag::Gesture>,
    deferred: std::collections::VecDeque<drag::Input>,
    snapping: snapping::Snapping,
    cursor: Option<Point2>,
    snapped: Option<Point2>,
    hovered: Option<Selection>,
    corners: corners::Corners,
    mirror: mirror::Mirror,
    offset_tool: offset::Tool,
    highlight: Option<ferritecad_document::SketchGeometry>,
    hide_icons: bool,
    labels: Vec<(StableEntityId, [[f64; 2]; 2])>,
    profiles: profiles::Fields,
    patterns: patterns::Fields,
    rectangle_fields: Option<[String; 2]>,
    value_field: Option<(StableEntityId, f64, String)>,
    status: String,
    can_apply: bool,
}

impl Editor {
    pub(crate) fn after_face(&mut self, next: crate::step_import::Next, body: ObjectId) {
        let draft = self.draft.as_mut().expect("started face sketch");
        if matches!(next, crate::step_import::Next::Hole) {
            draft.tool = Tool::Point;
        }
        self.resume = Some(crate::step_import::Resume::Drawing {
            next,
            body,
            sketch: draft.sketch,
        });
    }

    pub(crate) fn projection_panel(&self) -> bool {
        self.draft.as_ref().is_some_and(|draft| {
            draft.tool == Tool::Project || draft.state.curves.iter().any(|c| c.projection.is_some())
        })
    }

    pub(crate) fn draw_details(&self, ui: &mut egui::Ui) {
        let Some(draft) = &self.draft else { return };
        let state = &draft.state;
        let Some(&selection) = state.selected.last() else {
            return;
        };
        let labels = draft.labels();
        let (label, id) = match selection {
            Selection::Curve(id) => (labels.curve(id).to_owned(), id),
            Selection::Point(p) => (labels.point(p), p.curve),
            Selection::Constraint(id) => (labels.constraint(id).to_owned(), id),
        };
        ui.label(label);
        ui.collapsing("Identifiers", |ui| {
            ui.monospace(id.to_string());
        });
    }

    pub(crate) fn active(&self) -> bool {
        self.draft.is_some()
    }

    pub(crate) fn set_apply(&mut self, available: bool) {
        self.can_apply = available;
    }

    pub(crate) fn begin_with(
        &mut self,
        path: &Path,
        source: &Source,
        accepted: &Accepted,
        id: ObjectId,
    ) -> bool {
        if self.active() || !accepted.matches_version(source.version) {
            return false;
        }
        let Some(start) = source.sketch_start(id) else {
            return false;
        };
        let Some(object) = source.objects.iter().find(|o| o.id == id) else {
            return false;
        };
        let ObjectPayload::Sketch(stored) = &object.payload else {
            return false;
        };
        let mut diagnose = false;
        let (frame, curves, report, error) = match start {
            SketchStart::Built => {
                let Some(drawing) = accepted.presentation(source, id) else {
                    return false;
                };
                let curves = drawing
                    .curves()
                    .iter()
                    .zip(&stored.curves)
                    .map(|(c, original)| SketchCurve {
                        projection: original.projection.clone(),
                        id: c.id(),
                        construction: c.is_construction(),
                        geometry: c.geometry().clone(),
                    })
                    .collect();
                let report = source
                    .sketch_reports
                    .iter()
                    .find(|(key, _)| *key == id)
                    .map(|(_, report)| report.clone());
                (drawing.plane(), curves, report, None)
            }
            SketchStart::Stored(frame) => {
                if stored.has_projections() {
                    let error = ferritecad_types::CadError::input(
                        "This sketch did not rebuild. Showing the last saved projection positions for recovery only.",
                    );
                    (frame, stored.curves.clone(), None, Some(error))
                } else if background::expensive(stored.curves.len(), stored.constraints.len()) {
                    diagnose = true;
                    (frame, stored.curves.clone(), None, None)
                } else {
                    let (report, error) = match draft::solve_drawing(
                        stored,
                        id,
                        object.name.as_deref().unwrap_or("Sketch"),
                        source.sketch_units,
                    ) {
                        Ok(answer) => (answer.map(|(_, report)| report), None),
                        Err(reason) => (None, Some(reason)),
                    };
                    (frame, stored.curves.clone(), report, error)
                }
            }
        };
        let mut draft = Draft::new(
            object.name.clone().unwrap_or_else(|| "Sketch".into()),
            vec![Plane {
                id: stored.plane,
                name: source
                    .objects
                    .iter()
                    .find(|o| o.id == stored.plane)
                    .and_then(|o| o.name.clone())
                    .unwrap_or_else(|| "Datum plane".into()),
                frame: Some(frame),
                addition: None,
            }],
            None,
        );
        draft.sketch = id;
        draft.state.report = report;
        if let Some(error) = error {
            draft.state.conflict = issues::Diagnosis::from_error(&error);
            draft.message = error.to_string();
        }
        draft.state.constraints = stored.constraints.clone();
        draft.original = Some(stored.clone());
        draft.open_curves(curves);
        if diagnose {
            draft.units = source.sketch_units;
            draft.diagnose_later(stored.clone());
        }
        self.open(path, source, draft);
        true
    }

    pub(crate) fn begin_new(
        &mut self,
        path: &Path,
        source: &Source,
        plane: Option<ObjectId>,
    ) -> bool {
        if self.active() || source.refusal.is_some() {
            return false;
        }
        let planes = draft::planes(&source.objects, &source.datum_planes);
        if plane.is_some_and(|id| !planes.iter().any(|p| p.id == id)) {
            return false;
        }
        self.open(
            path,
            source,
            Draft::new(
                crate::object_names::next(&source.objects, "Sketch"),
                planes,
                plane,
            ),
        );
        true
    }

    fn open(&mut self, path: &Path, source: &Source, mut draft: Draft) {
        if draft.original.is_none() {
            draft.prepare_offsets(source);
        }
        draft
            .parameter_names
            .extend(source.objects.iter().filter_map(|o| match &o.payload {
                ObjectPayload::Parameter(p) => Some(p.name.clone()),
                _ => None,
            }));
        draft.units = source.sketch_units;
        draft.inputs = source.inputs();
        let version = source.version;
        *self = Self {
            snapping: snapping::Snapping {
                units: draft.units,
                ..Default::default()
            },
            links: projections::Links::new(source, &draft),
            draft: Some(draft),
            source: path.to_path_buf(),
            version: Some(version),
            look: true,
            ..Self::default()
        };
    }

    pub(crate) fn history(&mut self, undo: bool) {
        self.links.interrupt();
        self.offset_tool.reset();
        self.corners.first = None;
        self.mirror = Default::default();
        self.status.clear();
        self.highlight = None;
        if let Some(draft) = &mut self.draft {
            if self.gesture.is_some() {
                drag::cancel(&mut self.gesture, draft);
                self.snapping.held = None;
            } else {
                draft.history(undo);
            }
        }
    }

    pub(crate) fn take_request(&mut self) -> Option<EditRequest> {
        self.pending.take()
    }

    pub(crate) fn filter(&self) -> Option<Option<ObjectId>> {
        self.draft
            .as_ref()
            .map(|d| d.original.as_ref().map(|_| d.sketch))
    }

    pub(crate) fn look(&mut self, input: &mut ferritecad_ui::ViewportInput) {
        if let Some(mark) = self.zoom_repair.take()
            && let Some(plane) = self.draft.as_ref().and_then(Draft::frame)
        {
            repairs::zoom(input, plane, mark);
        }
        if !std::mem::take(&mut self.look) {
            return;
        }
        if let Some(plane) = self.draft.as_ref().and_then(Draft::frame) {
            let n = plane.normal();
            let y = plane.y_axis();
            input.look_along(
                [n.x as f32, n.y as f32, n.z as f32],
                [y.x as f32, y.y as f32, y.z as f32],
            );
        }
    }

    pub(crate) fn pointer(&mut self, camera: &Camera, at: [f64; 2], click: bool, shift: bool) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        if draft.busy() {
            return;
        }
        let Some(plane) = draft.frame() else {
            self.status = draft
                .distance()
                .err()
                .unwrap_or_else(|| "The selected plane is not built.".into());
            return;
        };
        self.highlight = None;
        let Some(point) = geometry::point_on_plane(camera, at, plane) else {
            self.cursor = None;
            self.offset_tool.clear_preview();
            self.snapped = None;
            self.status = geometry::EDGE_ON.into();
            return;
        };
        if draft.tool.curve_tool() {
            self.cursor = Some(point);
            self.snapped = None;
            self.snapping.held = None;
            self.hovered = None;
            self.status.clear();
            if draft.tool == Tool::Mirror {
                let pick = geometry::pick(&draft.state, camera, plane, at);
                self.hovered = pick.map(Selection::Curve);
                if click && let Err(reason) = self.mirror.click(draft, pick) {
                    draft.message = reason;
                }
            } else if draft.tool.corner() {
                match self.corners.point(draft, camera, plane, at, click) {
                    Ok(span) => self.highlight = span,
                    Err(reason) if click => draft.message = reason,
                    Err(reason) => self.status = reason,
                }
            } else if draft.tool == Tool::Offset {
                let pick = if self.offset_tool.picking() {
                    geometry::pick(&draft.state, camera, plane, at)
                } else {
                    None
                };
                if !click {
                    self.hovered = pick.map(Selection::Curve);
                }
                if let Err(reason) = self.offset_tool.point(draft, pick, point, click) {
                    if click {
                        draft.message = reason;
                    } else {
                        self.status = reason;
                    }
                }
            } else if let Some(id) = geometry::pick(&draft.state, camera, plane, at) {
                match draft.edit_at(id, point, click) {
                    Ok(span) => self.highlight = span,
                    Err(reason) if click => draft.message = reason,
                    Err(reason) => self.status = reason,
                }
            } else if click {
                draft.message = "Pick a line, circle or arc.".into();
            }
            return;
        }
        self.hovered = geometry::selection(
            &draft.state,
            camera,
            plane,
            at,
            click && shift,
            &self.labels,
        );
        let pending = match draft.pending {
            Some(Pending::Spline(ref points)) => points.clone(),
            Some(Pending::Line { first, last, .. }) => vec![first, last],
            Some(
                Pending::Circle(center) | Pending::Rectangle(center) | Pending::Profile(center),
            ) => vec![center],
            Some(Pending::Arc { first, second }) => std::iter::once(first).chain(second).collect(),
            None => Vec::new(),
        };
        let object = geometry::snap(
            geometry::targets(&draft.state.curves).chain(pending),
            camera,
            plane,
            at,
        );
        let anchor = match (draft.tool, &draft.pending) {
            (Tool::Line, Some(Pending::Line { last, .. })) => Some(*last),
            _ => None,
        };
        let (point, snapped) = self.snapping.resolve(point, object, anchor, camera, plane);
        self.snapped = snapped.then_some(point);
        self.cursor = Some(point);
        self.status.clear();
        if click {
            match draft.tool {
                Tool::Select => draft.select(self.hovered, shift),
                Tool::Slot | Tool::Polygon => self.profiles.click(draft, point),
                _ => draft.click(point),
            }
        }
    }

    pub(crate) fn clear_pointer(&mut self) {
        self.offset_tool.clear_preview();
        if self.draft.as_ref().is_some_and(|d| d.tool.curve_tool()) {
            self.status.clear();
        }
        self.highlight = None;
        self.snapping.held = None;
        self.cursor = None;
        self.snapped = None;
        self.hovered = None;
    }

    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        outcome: crate::sessions::Outcome<&str>,
    ) {
        let linked = self.projection_panel();
        let Some(draft) = &mut self.draft else {
            return;
        };
        let completed = draft.poll();
        let solving = draft.busy();
        if solving && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            draft.interrupt();
        }
        let mut finish = false;
        let mut cancel = false;
        ui.separator();
        if self.gesture.is_some()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            drag::cancel(&mut self.gesture, draft);
            self.snapping.held = None;
        }
        let waiting = self.links.busy();
        let panel_enabled =
            !running && self.gesture.is_none() && !waiting && !solving && completed.is_none();
        let previous_tool = draft.tool;
        // Keep two tool rows even with a redundant dimension shown at 768 pt.
        ui.horizontal(|ui| {
            ui.heading("Sketch drawing");
            ui.add_enabled_ui(panel_enabled, |ui| {
                ui.selectable_value(&mut draft.tool, Tool::Select, Tool::Select.label());
            });
            if ui
                .add_enabled(
                    panel_enabled,
                    egui::Button::selectable(draft.tool == Tool::Project, Tool::Project.label()),
                )
                .on_hover_text("Use an edge or vertex of the model in this sketch.")
                .clicked()
            {
                draft.tool = Tool::Project;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(&draft.name);
            ui.add_enabled_ui(panel_enabled, |ui| {
                if ui
                    .selectable_label(self.patterns.open, "Patterns")
                    .on_hover_text("Repeat points and curves or create a bolt circle.")
                    .clicked()
                {
                    draft.tool = Tool::Select;
                    self.patterns.open = !self.patterns.open;
                }
                for tool in [Tool::Slot, Tool::Polygon] {
                    ui.selectable_value(&mut draft.tool, tool, tool.label());
                }
                if ui
                    .selectable_label(!self.hide_icons, "Icons")
                    .on_hover_text("Show rule icons. Conflicts and redundant rules stay visible.")
                    .clicked()
                {
                    self.hide_icons = !self.hide_icons;
                    self.labels.clear();
                    self.hovered = None;
                }
            });
        });
        let mut ready = false;
        ui.add_enabled_ui(panel_enabled, |ui| {
            if draft.original.is_none() {
                ui.add_enabled_ui(
                    draft.state.curves.is_empty() && draft.pending.is_none(),
                    |ui| draft.choose_plane(ui, &mut self.look),
                );
            } else {
                ui.label(format!("Plane: {}", draft.planes[draft.plane].name));
            }
            ui.horizontal_wrapped(|ui| {
                // Keep the tool rows and the selected rule's details visible at 768 pt.
                ui.style_mut().override_font_id = Some(egui::FontId::proportional(12.));
                ui.spacing_mut().item_spacing.x = 2.;
                ui.spacing_mut().button_padding.x = 1.;
                for tool in [
                    Tool::Line,
                    Tool::Circle,
                    Tool::Rectangle,
                    Tool::Spline,
                    Tool::ThreePointArc,
                    Tool::CenterArc,
                    Tool::Point,
                    Tool::Trim,
                    Tool::Extend,
                    Tool::Offset,
                    Tool::Fillet,
                    Tool::Chamfer,
                    Tool::Mirror,
                ] {
                    if tool != Tool::Mirror && tool.curve_tool() && draft.selected_spline() {
                        ui.add_enabled(false, egui::Button::selectable(false, tool.label()))
                            .on_disabled_hover_text(format!(
                                "{} cannot use a spline. Clear the selection to edit other curves.",
                                tool.label()
                            ));
                        continue;
                    }
                    if tool == Tool::Offset && !ferritecad_eval::solver_available() {
                        ui.add_enabled(false, egui::Button::selectable(false, tool.label()))
                            .on_disabled_hover_text("Offset needs a sketch solver.");
                        continue;
                    }
                    ui.selectable_value(&mut draft.tool, tool, tool.label());
                }
            });
            if draft.tool != Tool::Select {
                self.patterns.open = false;
            }
            if draft.tool != previous_tool {
                self.links.interrupt();
                self.hovered = None;
                self.snapped = None;
                self.cursor = None;
                self.highlight = None;
                self.offset_tool.reset();
                self.corners.first = None;
                self.mirror = Default::default();
                self.status.clear();
                if draft.tool == Tool::Mirror {
                    self.mirror.start(draft);
                }
                if draft.tool.corner()
                    || matches!(
                        draft.tool,
                        Tool::Offset | Tool::Spline | Tool::Slot | Tool::Polygon
                    )
                {
                    draft.state.selected.clear();
                }
                draft.pending = None;
                draft.clear_message();
            }
            ui.horizontal(|ui| {
                egui::ComboBox::from_label("Grid")
                    .width(75.)
                    .selected_text(self.snapping.grid.name(draft.units.length_unit()))
                    .show_ui(ui, |ui| {
                        for (value, _) in crate::sketch::grid::Snap::CHOICES {
                            let label = value.name(draft.units.length_unit());
                            ui.selectable_value(&mut self.snapping.grid, value, label);
                        }
                    });
                egui::ComboBox::from_label("Guides")
                    .width(100.)
                    .selected_text(self.snapping.guides.label())
                    .show_ui(ui, |ui| {
                        for (value, label) in crate::sketch::guide::Mode::CHOICES {
                            ui.selectable_value(&mut self.snapping.guides, value, label);
                        }
                    });
            });
            let lost = self.links.panel(ui, draft);
            let placing = if draft.tool == Tool::Project {
                self.value_field = None;
                self.rectangle_fields = None;
                false
            } else if matches!(draft.tool, Tool::Slot | Tool::Polygon) {
                self.rectangle_fields = None;
                self.value_field = None;
                self.profiles.panel(ui, draft);
                draft.pending.is_some()
            } else if draft.tool == Tool::Spline {
                self.rectangle_fields = None;
                self.value_field = None;
                draft.spline_panel(ui, panel_enabled);
                draft.pending.is_some()
            } else if draft.tool == Tool::Select && self.patterns.open {
                self.rectangle_fields = None;
                self.value_field = None;
                self.patterns.panel(ui, draft)
            } else if draft.tool == Tool::Mirror {
                self.rectangle_fields = None;
                self.value_field = None;
                self.mirror.panel(ui)
            } else if draft.tool.corner() {
                self.rectangle_fields = None;
                self.value_field = None;
                self.corners.panel(ui, draft)
            } else if draft.tool == Tool::Offset {
                self.rectangle_fields = None;
                self.value_field = None;
                self.offset_tool.panel(ui, draft)
            } else if let Some(Pending::Rectangle(first)) = draft.pending {
                constraint_panel::rectangle(ui, draft, first, &mut self.rectangle_fields);
                true
            } else {
                self.rectangle_fields = None;
                if let Some(prompt) = draft.prompt() {
                    ui.label(prompt);
                }
                if draft.tool == Tool::Select
                    && let Some(mark) = self.repair.locate(&draft.state.curves)
                    && repairs::link(ui, mark, draft.units)
                {
                    self.zoom_repair = Some(mark);
                }
                constraint_panel::controls(ui, draft, &mut self.value_field);
                false
            };
            ui.horizontal(|ui| {
                if draft.tool == Tool::Project {
                    let picked = draft
                        .state
                        .selected
                        .last()
                        .and_then(|s| s.whole())
                        .and_then(|id| {
                            draft
                                .state
                                .curves
                                .iter()
                                .find(|c| c.id == id && c.projection.is_some())
                        });
                    let mut construction = picked.is_none_or(|c| c.construction);
                    if ui
                        .add_enabled(
                            picked.is_some(),
                            egui::Checkbox::new(&mut construction, "Construction"),
                        )
                        .changed()
                    {
                        draft.toggle();
                    }
                } else {
                    ui.checkbox(&mut draft.construction, "Construction");
                }
                if ui.button("Look at sketch").clicked() {
                    self.look = true;
                }
            });
            ui.horizontal_wrapped(|ui| {
                // Keep Undo and Redo in place when a spline point is deselected.
                let spline = draft.state.curves.iter().any(|c| {
                    matches!(
                        c.geometry,
                        ferritecad_document::SketchGeometry::Spline { .. }
                    )
                });
                let button = |text, width| {
                    let b = egui::Button::new(text);
                    if spline {
                        b.min_size(egui::vec2(width, 0.))
                    } else {
                        b
                    }
                };
                let label = if draft.selected_spline_point().is_some() {
                    "Delete point"
                } else {
                    "Delete"
                };
                if ui
                    .add_enabled(!draft.state.selected.is_empty(), button(label, 82.))
                    .clicked()
                {
                    self.offset_tool.reset();
                    self.corners.first = None;
                    self.mirror = Default::default();
                    self.links.interrupt();
                    draft.delete();
                }
                if let Some(label) = draft.spline_insert_label() {
                    if ui
                        .add(button(label, 88.))
                        .on_hover_text(
                            "Insert a point halfway through the span, then drag it into place.",
                        )
                        .clicked()
                    {
                        draft.edit_spline_point(true);
                    }
                } else if draft.tool != Tool::Project
                    && ui
                        .add_enabled(
                            draft.state.selected.iter().any(|s| s.whole().is_some()),
                            button("Construction", 88.),
                        )
                        .clicked()
                {
                    self.offset_tool.reset();
                    self.corners.first = None;
                    self.mirror = Default::default();
                    draft.toggle();
                }
                if ui
                    .add_enabled(
                        !draft.undo.is_empty() || matches!(draft.pending, Some(Pending::Spline(_))),
                        egui::Button::new("Undo"),
                    )
                    .clicked()
                {
                    self.offset_tool.reset();
                    self.corners.first = None;
                    self.mirror = Default::default();
                    self.status.clear();
                    self.links.interrupt();
                    draft.history(true);
                }
                if ui
                    .add_enabled(
                        !draft.redo.is_empty()
                            && !matches!(draft.pending, Some(Pending::Spline(_))),
                        egui::Button::new("Redo"),
                    )
                    .clicked()
                {
                    self.offset_tool.reset();
                    self.corners.first = None;
                    self.mirror = Default::default();
                    self.status.clear();
                    self.links.interrupt();
                    draft.history(false);
                }
            });
            // Raw keyboard events reach a disabled egui panel.
            if panel_enabled && !ui.ctx().egui_wants_keyboard_input() {
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                    self.highlight = None;
                    if draft.tool == Tool::Mirror && self.mirror.escape() {
                        self.status.clear();
                        draft.clear_message();
                    } else if self.corners.first.is_some()
                        || (draft.tool == Tool::Offset && !self.offset_tool.picking())
                    {
                        self.offset_tool.reset();
                        self.corners.first = None;
                        self.mirror = Default::default();
                        self.status.clear();
                        draft.message.clear();
                    } else {
                        self.links.interrupt();
                        draft.escape();
                    }
                }
                if !placing
                    && [egui::Key::Delete, egui::Key::Backspace]
                        .iter()
                        .any(|key| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, *key)))
                {
                    self.highlight = None;
                    self.offset_tool.reset();
                    self.corners.first = None;
                    self.mirror = Default::default();
                    self.links.interrupt();
                    draft.delete();
                }
            }
            let (added, removed, changed) = draft.counts();
            let count = draft.state.curves.len();
            let noun = if count == 1 { "curve" } else { "curves" };
            ui.label(format!(
                "{count} {noun}: {added} added, {removed} removed, {changed} changed"
            ));
            let (added, removed, changed) = draft.constraint_counts();
            let count = draft.state.constraints.len();
            let noun = if count == 1 {
                "constraint"
            } else {
                "constraints"
            };
            ui.label(format!(
                "{count} {noun}: {added} added, {removed} removed, {changed} changed"
            ));
            // A cut can move a rule from a removed curve to the piece that replaces it.
            let constraints = if draft.state.cut.is_some() {
                removed
            } else {
                draft.removed_constraints().len()
            };
            if constraints != 0 {
                let noun = if constraints == 1 {
                    "constraint"
                } else {
                    "constraints"
                };
                if draft.state.cut.is_some() {
                    ui.label(format!("Removes {constraints} saved {noun}."));
                } else {
                    ui.label(format!("Removes {constraints} {noun} of deleted curves."));
                }
            }
            ready = !lost && !placing && !self.links.replacing();
        });
        ui.add_enabled_ui(!running && self.gesture.is_none(), |ui| {
            ui.horizontal(|ui| {
                if draft.busy() {
                    if ui.button("Stop").clicked() {
                        draft.interrupt();
                    }
                } else {
                    finish = ui
                        .add_enabled(
                            self.can_apply
                                && !draft.busy()
                                && !waiting
                                && ready
                                && (draft.original.is_some() || draft.distance().is_ok())
                                && !matches!(draft.pending, Some(Pending::Arc { .. })),
                            egui::Button::new("Finish"),
                        )
                        .clicked();
                }
                cancel = ui.button("Cancel").clicked();
                if draft.busy() {
                    ui.spinner();
                    ui.label("Solving sketch…");
                }
            });
        });
        if waiting {
            ui.label("Reading model geometry…");
            if !self.links.recovering
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            {
                self.links.interrupt();
                draft.escape();
            }
        }
        if let Some(p) = self.cursor {
            let u = draft.units.length_unit();
            ui.label(format!(
                "{:.6}, {:.6} {u}",
                p.x / u.per_base_unit(),
                p.y / u.per_base_unit()
            ));
        }
        if !draft.tool.curve_tool() {
            if let Some(message) = draft.other_message()
                && (!linked || !message.is_empty())
            {
                ui.label(crate::quantity::refusal(message, draft.units));
            }
            if !linked || !self.status.is_empty() {
                ui.label(crate::quantity::refusal(&self.status, draft.units));
            }
        }
        if !linked || !outcome.text.is_empty() || outcome.details.is_some() {
            outcome.draw(ui, "");
        }
        if draft.busy() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        }
        if finish && draft.large() {
            draft.finish_later();
            ui.ctx().request_repaint();
            return;
        }
        if !cancel && (finish || completed.is_some()) {
            let changes = match completed.map_or_else(|| draft.changes(), Ok) {
                Ok(changes) => changes,
                Err(message) => {
                    draft.message = message;
                    return;
                }
            };
            if changes.is_empty() {
                cancel = true;
            } else {
                self.pending = Some(EditRequest {
                    destination: PathBuf::new(),
                    source: self.source.clone(),
                    expected: self.version.expect("an open form has a version"),
                    changes,
                });
            }
        }
        if cancel {
            *self = Self::default();
        }
    }
}
