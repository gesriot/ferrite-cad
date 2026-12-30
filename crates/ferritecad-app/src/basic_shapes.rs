// SPDX-License-Identifier: MIT
//! Place an editable primitive using the same operation preview as a sweep.
use crate::{
    operation::{Action, Panel, message},
    quantity::{Inputs, shown},
    sketch::{Preview, grid::Snap},
    sketch_facts::Source,
};
use ferritecad_document::{DocumentVersion, EditChange, Point2, SolidOperation};
use ferritecad_jobs::{
    EditRequest,
    basic_shapes::{Plan, Shape, Support},
};
use ferritecad_kernel::SketchPlane;
use ferritecad_types::Result;
use std::path::{Path, PathBuf};

#[derive(Debug)]
struct Form {
    plan: Plan,
    frame: SketchPlane,
    label: String,
    operation: SolidOperation,
    path: PathBuf,
    version: DocumentVersion,
    inputs: Inputs,
    fields: Vec<String>,
    at: Point2,
    grid: Snap,
    edge_on: bool,
    first_view: bool,
}

impl Form {
    fn changes(&self) -> Result<Vec<EditChange>> {
        let dimensions = self
            .fields
            .iter()
            .map(|text| self.inputs.value(text, self.inputs.length(), None))
            .collect::<Result<Vec<_>>>()?;
        self.plan.changes(self.at, &dimensions, self.operation)
    }

    fn fields(&mut self, ui: &mut egui::Ui) {
        ui.label(&self.label);
        if matches!(self.plan.support, Support::Face { .. }) {
            ui.horizontal_wrapped(|ui| {
                ui.radio_value(&mut self.operation, SolidOperation::NewBody, "New body");
                ui.radio_value(&mut self.operation, SolidOperation::Add, "Add");
                ui.radio_value(&mut self.operation, SolidOperation::Cut, "Cut");
            });
        }
        let unit = self.inputs.length();
        for ((label, _), value) in self.plan.shape.dimensions().iter().zip(&mut self.fields) {
            ui.horizontal(|ui| {
                ui.label(format!("{label} ({unit})"));
                ui.add(
                    egui::TextEdit::singleline(value)
                        .desired_width(86.)
                        .id_salt(*label),
                );
            });
        }
        let anchor = if self.plan.shape == Shape::Box {
            "corner"
        } else {
            "centre"
        };
        ui.label(format!("Click to place the {anchor} at a new point."));
        ui.label(format!(
            "X {}   Y {}",
            self.inputs.units.length(self.at.x),
            self.inputs.units.length(self.at.y)
        ));
        ui.horizontal(|ui| {
            egui::ComboBox::from_label("Snap")
                .width(66.)
                .selected_text(self.grid.name(unit))
                .show_ui(ui, |ui| {
                    for (value, _) in Snap::CHOICES {
                        ui.selectable_value(&mut self.grid, value, value.name(unit));
                    }
                });
            if ui.button("Origin").clicked() {
                self.at = Point2::ORIGIN;
                self.edge_on = false;
            }
        });
        if self.edge_on {
            ui.label("Turn the view to see the plane before placing the shape.");
        }
    }
}

#[derive(Debug, Default)]
pub(crate) struct Editor {
    form: Option<Box<Form>>,
    pub(crate) pending: Option<EditRequest>,
    pub(crate) can_apply: bool,
}

impl Editor {
    pub(crate) fn active(&self) -> bool {
        self.form.is_some()
    }

    pub(crate) fn begin(
        &mut self,
        path: &Path,
        source: &Source,
        shape: Shape,
        support: Support,
        frame: SketchPlane,
    ) -> bool {
        if self.active() {
            return false;
        }
        let inputs = source.inputs();
        let fields = shape
            .dimensions()
            .iter()
            .map(|(_, value)| shown(*value, inputs.length()))
            .collect();
        let label = match support {
            Support::XY => "XY plane".to_owned(),
            Support::Plane(id) => source.object_name(id).to_owned(),
            Support::Face { body, .. } => format!("Face of {}", source.object_name(body)),
        };
        self.form = Some(Box::new(Form {
            plan: Plan::new(shape, support),
            frame,
            label,
            path: path.into(),
            version: source.version,
            inputs,
            fields,
            at: Point2::ORIGIN,
            operation: SolidOperation::NewBody,
            grid: Snap::One,
            edge_on: false,
            first_view: source.objects.is_empty(),
        }));
        true
    }

    /// A blank document starts edge-on to XY, with no extents to frame.
    /// Leave the camera alone after opening or when adding to an existing model.
    pub(crate) fn initial_view(&mut self, input: &mut ferritecad_ui::ViewportInput) -> Result<()> {
        if let Some(form) = self.form.as_mut()
            && std::mem::take(&mut form.first_view)
        {
            input.handle(
                ferritecad_ui::ViewportEvent::Look(ferritecad_viewport::StandardView::Isometric),
                false,
            );
            let bounds = match form.plan.shape {
                Shape::Box => ([0.; 3], [40., 30., 20.]),
                Shape::Cylinder | Shape::Cone => ([-10., -10., 0.], [10., 10., 20.]),
                Shape::Sphere => ([-10.; 3], [10.; 3]),
                Shape::Torus => ([-20., -20., -5.], [20., 20., 5.]),
            };
            input.frame(bounds)?;
        }
        Ok(())
    }

    pub(crate) fn place(&mut self, camera: &ferritecad_viewport::Camera, pixel: [f64; 2]) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        let Some(p) = crate::sketch_mode::point_on_plane(camera, pixel, form.frame) else {
            form.edge_on = true;
            return;
        };
        form.edge_on = false;
        let scale = form.inputs.length().per_base_unit();
        let snap = |v: f64| form.grid.round(v / scale) * scale;
        form.at = Point2 {
            x: snap(p.x),
            y: snap(p.y),
        };
    }

    pub(crate) fn select_created(&self, source: &Source, nav: &mut ferritecad_ui::ModelNavigation) {
        if let Some(form) = &self.form
            && let Some(row) = source
                .model_tree
                .rows
                .iter()
                .find(|r| r.id.0 == form.plan.body)
        {
            crate::commands::select_row(source, nav, row.id);
            nav.picture = false;
        }
    }

    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        outcome: crate::sessions::Outcome<&str>,
        preview: &mut Preview,
    ) {
        let Some(form) = self.form.as_mut() else {
            return;
        };
        let panel = Panel::fields(ui, form.plan.shape.name(), running, |ui| form.fields(ui));
        let changes = form.changes();
        match panel.finish(
            ui,
            preview,
            form.version,
            &changes,
            self.can_apply && changes.is_ok(),
            |ui| {
                let problem = changes
                    .as_ref()
                    .err()
                    .map(|e| crate::quantity::refusal(&e.to_string(), form.inputs.units));
                message(ui, problem.as_deref(), Some(&outcome));
            },
        ) {
            Action::Apply => {
                if let Ok(changes) = changes {
                    self.pending = Some(EditRequest {
                        source: form.path.clone(),
                        expected: form.version,
                        changes,
                        destination: PathBuf::new(),
                    });
                }
            }
            Action::Cancel => *self = Self::default(),
            Action::None => {}
        }
    }
}

#[cfg(test)]
mod tests;
