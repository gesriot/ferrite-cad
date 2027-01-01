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
    position: [String; 2],
    initial: (SolidOperation, Vec<String>, [String; 2]),
    centre: Option<Point2>,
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
        let coordinate = |i: usize| {
            self.inputs
                .value(&self.position[i], self.inputs.length(), None)
        };
        self.plan.placed(
            [coordinate(0)?, coordinate(1)?],
            &dimensions,
            self.operation,
        )
    }

    fn place(&mut self, at: Point2) {
        self.position = [at.x, at.y].map(|v| shown(v, self.inputs.length()));
        self.centre = None;
    }

    fn centre_on_face(&mut self) {
        let Some(mut at) = self.centre else { return };
        if self.plan.shape == Shape::Box {
            let size = |i: usize| {
                self.inputs
                    .value(&self.fields[i], self.inputs.length(), None)
            };
            let (Ok(x), Ok(y)) = (size(0), size(1)) else {
                return;
            };
            at.x -= x.value() / 2.;
            at.y -= y.value() / 2.;
        }
        self.position = [at.x, at.y].map(|v| shown(v, self.inputs.length()));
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
        let field = |ui: &mut egui::Ui, label: &str, value: &mut String| {
            ui.horizontal(|ui| {
                ui.add_sized([108., 18.], egui::Label::new(format!("{label} ({unit})")));
                ui.add(ferritecad_ui::number(
                    egui::TextEdit::singleline(value)
                        .desired_width(86.)
                        .id_salt(label),
                ))
                .changed()
            })
            .inner
        };
        let mut resized = false;
        for ((label, _), value) in self.plan.shape.dimensions().iter().zip(&mut self.fields) {
            resized |= field(ui, label, value);
        }
        if resized {
            self.centre_on_face();
        }
        let anchor = if self.plan.shape == Shape::Box {
            "Corner"
        } else {
            "Centre"
        };
        ui.label(format!("{anchor} · Type or click on the plane"));
        for (label, value) in ["X", "Y"].into_iter().zip(&mut self.position) {
            if field(ui, label, value) {
                self.centre = None;
                self.edge_on = false;
            }
        }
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
                self.place(Point2::ORIGIN);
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

    pub(crate) fn shape(&self) -> Option<Shape> {
        self.form.as_ref().map(|f| f.plan.shape)
    }

    pub(crate) fn has_input(&self) -> bool {
        self.form.as_ref().is_some_and(|f| {
            f.operation != f.initial.0 || f.fields != f.initial.1 || f.position != f.initial.2
        })
    }

    pub(crate) fn begin(
        &mut self,
        path: &Path,
        source: &Source,
        shape: Shape,
        support: Support,
        frame: SketchPlane,
        bounds: Option<([f32; 3], [f32; 3])>,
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
        let centre = bounds.and_then(|(lo, hi)| {
            let mid = |i: usize| (f64::from(lo[i]) + f64::from(hi[i])) * 0.5;
            let o = frame.origin();
            let delta =
                ferritecad_types::Vec3::new(mid(0) - o.x, mid(1) - o.y, mid(2) - o.z).ok()?;
            Some(Point2 {
                x: delta.dot(frame.x_axis()),
                y: delta.dot(frame.y_axis()),
            })
        });
        let mut form = Form {
            plan: Plan::new(shape, support),
            frame,
            label,
            path: path.into(),
            version: source.version,
            inputs,
            fields,
            position: ["0".into(), "0".into()],
            initial: (
                SolidOperation::NewBody,
                Vec::new(),
                [String::new(), String::new()],
            ),
            centre,
            operation: SolidOperation::NewBody,
            grid: Snap::One,
            edge_on: false,
            first_view: source.objects.is_empty(),
        };
        form.centre_on_face();
        form.initial = (form.operation, form.fields.clone(), form.position.clone());
        self.form = Some(Box::new(form));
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
        form.place(Point2 {
            x: snap(p.x),
            y: snap(p.y),
        });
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
                let problem = changes.as_ref().err().map(|e| form.inputs.units.error(e));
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
