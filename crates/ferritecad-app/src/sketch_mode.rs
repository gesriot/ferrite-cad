// SPDX-License-Identifier: MIT
//! One saved-object form, painting its disposable drawing over the viewport.
mod background;
mod constraint_panel;
mod corners;
mod curve_tools;
mod draft;
pub(crate) use draft::BasePlane;
mod drag;
mod entry;
mod framing;
mod geometry;
mod inference;
mod integration;
mod issues;
mod lettering;
mod mirror;
mod offset;
mod outline;
mod paint;
mod patterns;
mod point_line;
mod prediction;
mod projections;
pub(crate) mod repairs;
mod rules;
mod strip;
pub(crate) use geometry::{curve_distance, point_on_plane, projected, screen, trace};
pub(crate) use rules::handles;
pub(crate) use strip::{has_key, shortcuts};
mod profiles;
mod shapes;
mod snapping;
mod spline;
mod support;
mod tangent_circle;
mod ways;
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
    lettering: Option<lettering::Form>,
    outline: outline::Import,
    links: projections::Links,
    draft: Option<Draft>,
    pub(crate) resume: Option<crate::step_import::Resume>,
    follow: Option<crate::commands::bar::Tool>,
    has_solid: bool,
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
    sizes: entry::Fields,
    inline: Option<entry::Inline>,
    framing: framing::Start,
    value_field: Option<(StableEntityId, f64, String)>,
    status: String,
    can_apply: bool,
    inference: inference::Inference,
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

    /// Only a new sketch has an identity absent from the previous scene.
    pub(crate) fn follow(
        &self,
    ) -> Option<(
        ObjectId,
        crate::commands::bar::Tool,
        ferritecad_ui::Language,
    )> {
        let draft = self.draft.as_ref()?;
        Some((draft.sketch, self.follow?, draft.lang))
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
        ui.label(crate::language::messages::sketch(
            ferritecad_ui::Language::from_ui(ui),
            &label,
        ));
        if let Some(c) = state.constraints.iter().find(|c| c.id == id)
            && let ferritecad_document::SketchConstraintRule::Reference { measurement } = c.rule
            && let Ok((mut value, unit)) = measurement.display_value(
                &state.curves,
                draft.units.length_unit(),
                draft.units.angle_unit(),
            )
        {
            if state.diameters.contains(&id) {
                value *= 2.;
            }
            ui.label(format!("({value} {})", unit.symbol()));
        }
        let lang = ferritecad_ui::Language::from_ui(ui);
        ui.collapsing(crate::language::tr!(lang, "Identifiers"), |ui| {
            ui.monospace(id.to_string());
        });
    }

    pub(crate) fn active(&self) -> bool {
        self.draft.is_some()
    }

    #[cfg(test)]
    pub(crate) fn draft_names(&self) -> Option<(&str, &str)> {
        let draft = self.draft.as_ref()?;
        Some((&draft.name, draft.offset_name()))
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
        lang: ferritecad_ui::Language,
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
                    let error = ferritecad_types::CadError::input(crate::language::tr!(
                        lang,
                        "This sketch did not rebuild. Showing the last saved projection positions for recovery only."
                    ));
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
                    .unwrap_or_else(|| crate::language::tr!(lang, "Datum plane").into()),
                frame: Some(frame),
                addition: None,
            }],
            None,
        );
        draft.sketch = id;
        draft.state.report = report;
        if let Some(error) = error {
            draft.message = draft.units.error(&error);
            draft.state.conflict = issues::Diagnosis::from_error(&error, &draft.message);
        }
        draft.state.constraints = stored.constraints.clone();
        draft.original = Some(stored.clone());
        draft.open_curves(curves);
        if diagnose {
            draft.units = source.sketch_units;
            draft.diagnose_later(stored.clone());
        }
        self.open(path, source, draft, lang);
        true
    }

    pub(crate) fn begin_base(
        &mut self,
        path: &Path,
        source: &Source,
        base: BasePlane,
        lang: ferritecad_ui::Language,
    ) -> bool {
        self.begin_on(path, source, None, Some(base), lang)
    }

    pub(crate) fn begin_new(
        &mut self,
        path: &Path,
        source: &Source,
        plane: Option<ObjectId>,
        lang: ferritecad_ui::Language,
    ) -> bool {
        self.begin_on(path, source, plane, None, lang)
    }

    fn begin_on(
        &mut self,
        path: &Path,
        source: &Source,
        mut plane: Option<ObjectId>,
        base: Option<BasePlane>,
        lang: ferritecad_ui::Language,
    ) -> bool {
        if self.active() || source.refusal.is_some() {
            return false;
        }
        let planes = draft::planes(&source.objects, &source.datum_planes);
        if let Some(base) = base {
            let Some(id) = base.find(&source.objects, &planes) else {
                return false;
            };
            plane = Some(id);
        }
        if plane.is_some_and(|id| !planes.iter().any(|p| p.id == id)) {
            return false;
        }
        self.open(
            path,
            source,
            Draft::new(
                crate::object_names::next(&source.objects, "Sketch", lang),
                planes,
                plane,
            ),
            lang,
        );
        true
    }

    fn open(
        &mut self,
        path: &Path,
        source: &Source,
        mut draft: Draft,
        lang: ferritecad_ui::Language,
    ) {
        draft.lang = lang;
        if draft.original.is_none() {
            draft.prepare_offsets(source, lang);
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
            repair: repairs::Cache::new(source.open_path(draft.sketch)),
            links: projections::Links::new(source, &draft),
            has_solid: crate::feature_field::targets(source).next().is_some(),
            draft: Some(draft),
            source: path.to_path_buf(),
            version: Some(version),
            look: true,
            ..Self::default()
        };
    }

    pub(crate) fn history(&mut self, undo: bool) {
        if self.lettering.is_some() || self.outline.active() {
            return;
        }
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
        self.outline.track_zoom(input);
        if let Some(mark) = self.zoom_repair.take()
            && let Some(plane) = self.draft.as_ref().and_then(Draft::frame)
        {
            repairs::zoom(input, plane, mark);
        }
        if let Some(draft) = &self.draft {
            self.framing.update(input, draft, self.look);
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
            self.framing.oriented(input.camera());
        }
    }

    /// Points picked during a solve follow in their order.
    fn replay_clicks(&mut self) {
        while let Some(click) = self.draft.as_mut().and_then(Draft::next_click) {
            let free = std::mem::replace(&mut self.inference.disabled, click.free);
            self.pointer(&click.camera, click.at, true, click.shift);
            self.inference.disabled = free;
        }
    }

    pub(crate) fn pointer(&mut self, camera: &Camera, at: [f64; 2], click: bool, shift: bool) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        if self.lettering.is_some() {
            return;
        }
        if draft.busy() {
            if click {
                draft.keep_click(background::Click {
                    camera: *camera,
                    at,
                    shift,
                    free: self.inference.disabled,
                });
            }
            return;
        }
        let Some(plane) = draft.frame() else {
            self.status = draft.distance().err().unwrap_or_else(|| {
                crate::language::tr!(draft.lang, "The selected plane is not built.").into()
            });
            return;
        };
        self.highlight = None;
        let Some(point) = geometry::point_on_plane(camera, at, plane) else {
            self.cursor = None;
            self.offset_tool.clear_preview();
            self.snapped = None;
            self.status =
                crate::language::tr!(draft.lang, "The view is edge-on to the sketch plane.").into();
            return;
        };
        if self.outline.active() {
            self.outline_pointer(point, click);
            return;
        }
        if draft.tool.tangent_circle() {
            self.cursor = Some(point);
            self.snapped = None;
            self.status.clear();
            let pick = geometry::pick(&draft.state, camera, plane, at);
            self.hovered = pick.map(Selection::Curve);
            if click {
                draft.contact(pick, point);
            } else {
                self.highlight = draft.contact_preview(pick, point);
            }
            return;
        }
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
                draft.message =
                    crate::language::tr!(draft.lang, "Pick a line, circle or arc.").into();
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
            Some(Pending::Picks(ref points) | Pending::Spline(ref points)) => points.clone(),
            Some(Pending::Contacts(_)) => Vec::new(),
            Some(
                Pending::Line { first, last, .. } | Pending::RectangleEdge { first, end: last },
            ) => vec![first, last],
            Some(
                Pending::Circle(center) | Pending::Rectangle(center) | Pending::Profile(center),
            ) => vec![center],
            Some(Pending::Arc { first, second }) => std::iter::once(first).chain(second).collect(),
            None => Vec::new(),
        };
        let object = geometry::snap(
            geometry::targets(&draft.state.curves)
                .chain(pending)
                .chain([framing::ZERO]),
            camera,
            plane,
            at,
        );
        let anchor = match (draft.tool, &draft.pending) {
            (Tool::Line, Some(Pending::Line { last, .. })) => Some(*last),
            _ => None,
        };
        let object = object.or_else(|| {
            if self.snapping.grid == crate::sketch::grid::Snap::Off {
                framing::axis(camera, plane, at, point)
            } else {
                None
            }
        });
        let (point, snapped) = self.snapping.resolve(point, object, anchor, camera, plane);
        self.inference.at = Some(at);
        let resolved = self.inference.resolve(
            draft,
            camera,
            plane,
            point,
            self.snapping.grid != crate::sketch::grid::Snap::Off && self.snapping.held.is_none(),
        );
        let snapped = snapped || resolved != point;
        let point = resolved;
        self.snapped = snapped.then_some(point);
        self.cursor = Some(point);
        self.status.clear();
        if click {
            self.sizes = entry::Fields::default();
            self.inline = None;
            if draft.pending.is_none() {
                draft.pin_first = point == framing::ZERO
                    && draft.state.curves.is_empty()
                    && !self.inference.disabled;
            }
            match draft.tool {
                Tool::Text => self.lettering = Some(lettering::Form::new(point, draft, None)),
                Tool::Select => draft.select(self.hovered, shift),
                Tool::Slot | Tool::Polygon => self.profiles.click(draft, point),
                _ => self.inference.click(draft, point),
            }
        }
    }

    pub(crate) fn clear_pointer(&mut self) {
        self.inference.clear();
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

    #[cfg(test)]
    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        outcome: crate::sessions::Outcome<&str>,
    ) {
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 48.), egui::Sense::hover());
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(rect));
        self.draw_with_strip(ui, Some(&mut row), running, outcome);
    }

    pub(crate) fn draw_with_strip(
        &mut self,
        ui: &mut egui::Ui,
        mut strip: Option<&mut egui::Ui>,
        running: bool,
        outcome: crate::sessions::Outcome<&str>,
    ) {
        if self.outline.active() {
            self.outline_form(ui, strip, running);
            return;
        }
        if self.lettering.is_some() {
            self.text_form(ui, strip, running, outcome);
            return;
        }
        let linked = self.projection_panel();
        let Some(draft) = &mut self.draft else {
            return;
        };
        let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
        if escape {
            self.follow = None;
        }
        let completed = draft.poll();
        self.replay_clicks();
        let draft = self.draft.as_mut().expect("polled above");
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
        let lang = ferritecad_ui::Language::from_ui(ui);
        draft.lang = lang;
        let waiting = self.links.busy();
        let blocked = if running {
            Some(crate::language::tr!(
                lang,
                "Wait for the current operation to finish."
            ))
        } else if self.gesture.is_some() {
            Some(crate::language::tr!(
                lang,
                "Release the sketch handle first."
            ))
        } else {
            None
        };
        let paused = blocked.or(if waiting {
            Some(crate::language::tr!(lang, "Wait for model geometry."))
        } else if solving || completed.is_some() {
            Some(crate::language::tr!(
                lang,
                "Wait for the sketch solve to finish."
            ))
        } else {
            None
        });
        let panel_enabled = paused.is_none();
        if panel_enabled
            && matches!(draft.tool, Tool::Line | Tool::TangentArc)
            && matches!(draft.pending, Some(Pending::Line { sides: Some(_), .. }))
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space))
        {
            draft.toggle_arc();
            self.sizes = entry::Fields::default();
        }
        let next = if strip.is_some() && self.resume.is_none() && draft.original.is_none() {
            match crate::ribbon::keys::pending(ui.ctx()) {
                Some('e') => Some(crate::commands::bar::Tool::Extrude),
                Some('h') => Some(crate::commands::bar::Tool::Hole),
                _ => None,
            }
        } else {
            None
        };
        let previous_tool = draft.tool;
        use strip::Action;
        let action = strip.as_deref_mut().and_then(|row| {
            strip::commands(row, draft, !self.hide_icons, self.patterns.open, paused)
        });
        match action {
            Some(Action::Pick(tool)) => draft.tool = tool,
            Some(Action::Patterns) => {
                draft.tool = Tool::Select;
                self.patterns.open = !self.patterns.open;
            }
            Some(Action::Icons) => {
                self.hide_icons = !self.hide_icons;
                self.labels.clear();
                self.hovered = None;
            }
            _ => {}
        }
        ui.heading(crate::language::tr!(lang, "Sketch drawing"));
        ui.horizontal_wrapped(|ui| {
            ui.label(&draft.name);
            if ui
                .add_enabled(
                    panel_enabled && draft.frame().is_some() && draft.pending.is_none(),
                    egui::Button::new(crate::language::tr!(lang, "Import outline…")),
                )
                .on_hover_text(crate::language::tr!(lang, "Insert a DXF or SVG file"))
                .clicked()
            {
                self.outline.browse = true;
            }
        });
        let mut ready = false;
        ui.add_enabled_ui(panel_enabled, |ui| {
            if draft.original.is_none() {
                ui.add_enabled_ui(
                    draft.state.curves.is_empty() && draft.pending.is_none(),
                    |ui| draft.choose_plane(ui, &mut self.look),
                );
            } else {
                ui.label(crate::language::phrases::plane_label(
                    lang,
                    &draft.planes[draft.plane].name,
                ));
            }
            if draft.tool != Tool::Select {
                self.patterns.open = false;
            }
            if draft.tool != previous_tool {
                self.inline = None;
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
                if draft.tool == Tool::TangentArc {
                    draft.begin_tangent();
                }
            }
            use crate::sketch::grid::Snap;
            if !self.snapping.initialized {
                if self.snapping.grid == Snap::Auto {
                    self.snapping.grid = Snap::preference(ui.ctx());
                }
                self.snapping.initialized = true;
            }
            let unit = draft.units.length_unit();
            ui.horizontal(|ui| {
                ui.label(ferritecad_ui::Text::new("Grid", "Сетка").get(lang));
                egui::ComboBox::from_id_salt("grid")
                    .width(75.)
                    .selected_text(self.snapping.grid.display(unit, lang))
                    .show_ui(ui, |ui| {
                        for value in
                            std::iter::once(Snap::Auto).chain(Snap::CHOICES.map(|(v, _)| v))
                        {
                            if ui
                                .selectable_value(
                                    &mut self.snapping.grid,
                                    value,
                                    value.display(unit, lang),
                                )
                                .clicked()
                            {
                                value.remember(ui.ctx());
                            }
                        }
                    });
                if self.snapping.grid == Snap::Auto
                    && let Some(step) = self.snapping.automatic
                {
                    ui.small(crate::language::phrases::sketch_grid_step(lang, step, unit));
                }
            });
            ui.horizontal(|ui| {
                ui.label(crate::language::tr!(lang, "Guides"));
                egui::ComboBox::from_id_salt("guides")
                    .width(120.)
                    .selected_text(self.snapping.guides.display(lang))
                    .show_ui(ui, |ui| {
                        for (value, _) in crate::sketch::guide::Mode::CHOICES {
                            ui.selectable_value(
                                &mut self.snapping.guides,
                                value,
                                value.display(lang),
                            );
                        }
                    });
            });
            let lost = self.links.panel(ui, draft);
            if self.sizes.panel(ui, draft, self.cursor) {
                self.framing.entered = true;
            }
            let placing = if draft.tool == Tool::Project {
                self.value_field = None;
                false
            } else if matches!(draft.tool, Tool::Slot | Tool::Polygon) {
                self.value_field = None;
                self.profiles.panel(ui, draft);
                draft.pending.is_some()
            } else if draft.tool == Tool::Text {
                ui.label(crate::language::tr!(
                    lang,
                    "Click a baseline point, then type on the sketch."
                ));
                false
            } else if draft.tool == Tool::Spline {
                self.value_field = None;
                draft.spline_panel(ui, panel_enabled);
                draft.pending.is_some()
            } else if draft.tool == Tool::Select && self.patterns.open {
                self.value_field = None;
                self.patterns.panel(ui, draft)
            } else if draft.tool == Tool::Mirror {
                self.value_field = None;
                self.mirror.panel(ui, draft)
            } else if draft.tool.corner() {
                self.value_field = None;
                self.corners.panel(ui, draft)
            } else if draft.tool == Tool::Offset {
                self.value_field = None;
                self.offset_tool.panel(ui, draft)
            } else if let Some(Pending::Rectangle(_) | Pending::RectangleEdge { .. }) =
                draft.pending
            {
                if let Some(prompt) = draft.prompt(lang) {
                    ui.label(prompt);
                }
                true
            } else {
                if let Some(prompt) = draft.prompt(lang) {
                    ui.label(prompt);
                }
                if draft.tool == Tool::Select
                    && let Some(mark) = self.repair.locate(&draft.state.curves)
                    && repairs::link(ui, mark, draft.units)
                {
                    self.zoom_repair = Some(mark);
                }
                if let Some(Action::Rule(button)) = action
                    && let Ok(rule) = button.rule(
                        &draft.state.curves,
                        &draft.state.selected,
                        ferritecad_eval::solver_available(),
                        lang,
                    )
                {
                    draft.add_rule(rule, button);
                }
                if strip::reference(ui, draft, action == Some(Action::Reference)) {
                    self.value_field = None;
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
                            egui::Checkbox::new(
                                &mut construction,
                                crate::language::tr!(lang, "Construction"),
                            ),
                        )
                        .changed()
                    {
                        draft.toggle();
                    }
                } else {
                    ui.checkbox(
                        &mut draft.construction,
                        crate::language::tr!(lang, "Construction"),
                    );
                }
            });
            match action {
                Some(Action::Look) => self.look = true,
                Some(Action::Convert) if draft.spline_insert_label().is_some() => {
                    draft.edit_spline_point(true)
                }
                Some(edit @ (Action::Delete | Action::Convert | Action::Undo | Action::Redo)) => {
                    self.offset_tool.reset();
                    self.corners.first = None;
                    self.mirror = Default::default();
                    if edit == Action::Convert {
                        draft.toggle();
                    } else {
                        self.links.interrupt();
                        if edit == Action::Delete {
                            draft.delete();
                        } else {
                            self.status.clear();
                            draft.history(edit == Action::Undo);
                        }
                    }
                }
                _ => {}
            }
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
            ui.label(crate::language::phrases::sketch_curves_summary(
                lang, count, added, removed, changed,
            ));
            let (added, removed, changed) = draft.constraint_counts();
            let count = draft.state.constraints.len();
            ui.label(crate::language::phrases::sketch_constraints_summary(
                lang, count, added, removed, changed,
            ));
            // A cut can move a rule from a removed curve to the piece that replaces it.
            let constraints = if draft.state.cut.is_some() {
                removed
            } else {
                draft.removed_constraints().len()
            };
            if constraints != 0 {
                if draft.state.cut.is_some() {
                    ui.label(crate::language::phrases::sketch_removes_saved_constraints(
                        lang,
                        constraints,
                    ));
                } else {
                    ui.label(
                        crate::language::phrases::sketch_removes_deleted_curve_constraints(
                            lang,
                            constraints,
                        ),
                    );
                }
            }
            ready = !lost && !placing && !self.links.replacing();
        });
        let incomplete = if !self.can_apply {
            Some(crate::language::tr!(
                lang,
                "Finish the current operation before applying this sketch."
            ))
        } else if waiting || !ready || matches!(draft.pending, Some(Pending::Arc { .. })) {
            Some(crate::language::tr!(
                lang,
                "Finish placing geometry and resolve any lost projections."
            ))
        } else if draft.original.is_none() && draft.distance().is_err() {
            Some(crate::language::tr!(lang, "Enter a valid plane offset."))
        } else {
            None
        };
        if let Some(row) = strip {
            let (submit, discard) = strip::completion(row, draft.busy(), blocked, incomplete);
            if submit && draft.busy() {
                draft.interrupt();
            } else {
                finish = submit;
            }
            cancel = discard;
            if submit {
                self.follow = None;
            } else if !cancel
                && !escape
                && panel_enabled
                && incomplete.is_none()
                && ui.is_enabled()
                && let Some(tool) = next
            {
                match draft.check_next(tool, self.has_solid, lang) {
                    Ok(()) => {
                        finish = true;
                        self.follow = Some(tool);
                    }
                    Err(reason) => draft.message = reason,
                }
            }
        }
        if draft.busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::language::tr!(lang, "Solving sketch…"));
            });
        }
        if waiting {
            ui.label(crate::language::tr!(lang, "Reading model geometry…"));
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
                ui.label(crate::language::messages::diagnostic(lang, message).as_ref());
            }
            if !linked || !self.status.is_empty() {
                ui.label(&self.status);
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
                    self.follow = None;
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

impl Draft {
    fn check_next(
        &self,
        tool: crate::commands::bar::Tool,
        has_solid: bool,
        lang: ferritecad_ui::Language,
    ) -> Result<(), String> {
        use crate::commands::bar::Tool as Feature;
        use crate::language::tr;
        use ferritecad_document::{Sketch, SketchGeometry};
        // A bolt circle can consist entirely of generated points.
        let copies = Sketch::pattern_copies(&self.state.curves, &self.state.constraints)
            .map_err(|error| error.to_string())?;
        let mut geometry = self
            .state
            .curves
            .iter()
            .chain(&copies)
            .filter(|curve| !curve.construction);
        let point = |curve: &SketchCurve| matches!(curve.geometry, SketchGeometry::Point { .. });
        match tool {
            Feature::Hole if !has_solid => {
                Err(tr!(lang, "Hole needs a body with a built solid.").into())
            }
            Feature::Hole if !geometry.any(point) => {
                Err(tr!(lang, "Place a point before opening Hole.").into())
            }
            Feature::Extrude if !geometry.any(|curve| !point(curve)) => {
                Err(tr!(lang, "Draw a profile before opening Extrude.").into())
            }
            _ => Ok(()),
        }
    }
}
