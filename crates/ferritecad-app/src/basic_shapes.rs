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
    lang: ferritecad_ui::Language,
    frame: SketchPlane,
    label: String,
    operation: SolidOperation,
    path: PathBuf,
    version: DocumentVersion,
    inputs: Inputs,
    fields: Vec<String>,
    position: [String; 2],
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
        let mut edits = self.plan.placed(
            [coordinate(0)?, coordinate(1)?],
            &dimensions,
            self.operation,
        )?;
        if self.lang == ferritecad_ui::Language::Russian {
            localize_basic_shape_edits(&mut edits, self.plan.shape);
        }
        Ok(edits)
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
        let lang = ferritecad_ui::Language::from_ui(ui);
        ui.label(&self.label);
        if matches!(self.plan.support, Support::Face { .. }) {
            ui.horizontal_wrapped(|ui| {
                ui.radio_value(
                    &mut self.operation,
                    SolidOperation::NewBody,
                    crate::language::tr!(lang, "New body"),
                );
                ui.radio_value(
                    &mut self.operation,
                    SolidOperation::Add,
                    crate::language::tr!(lang, "Add"),
                );
                ui.radio_value(
                    &mut self.operation,
                    SolidOperation::Cut,
                    crate::language::tr!(lang, "Cut"),
                );
            });
        }
        let unit = self.inputs.length();
        let field = |ui: &mut egui::Ui, id: &str, label: &str, value: &mut String| {
            ui.horizontal(|ui| {
                ui.add_sized([136., 18.], egui::Label::new(format!("{label} ({unit})")));
                ui.add(ferritecad_ui::number(
                    egui::TextEdit::singleline(value)
                        .desired_width(76.)
                        .id_salt(id),
                ))
                .changed()
            })
            .inner
        };
        let mut resized = false;
        for ((label, _), value) in self.plan.shape.dimensions().iter().zip(&mut self.fields) {
            let shown_label = match *label {
                "Length" => crate::language::tr!(lang, "Length"),
                "Width" => crate::language::tr!(lang, "Width"),
                "Height" => crate::language::tr!(lang, "Height"),
                "Radius" => crate::language::tr!(lang, "Radius"),
                "Major radius" => crate::language::tr!(lang, "Major radius"),
                "Tube radius" => crate::language::tr!(lang, "Tube radius"),
                other => other,
            };
            resized |= field(ui, label, shown_label, value);
        }
        if resized {
            self.centre_on_face();
        }
        let anchor = if self.plan.shape == Shape::Box {
            crate::language::tr!(lang, "Corner")
        } else {
            crate::language::tr!(lang, "Centre")
        };
        let hint = ferritecad_ui::Text::new(
            "Type or click on the plane",
            "Введите или щёлкните на плоскости",
        )
        .get(lang);
        ui.label(format!("{anchor} · {hint}"));
        for (label, value) in ["X", "Y"].into_iter().zip(&mut self.position) {
            if field(ui, label, label, value) {
                self.centre = None;
                self.edge_on = false;
            }
        }
        ui.horizontal(|ui| {
            egui::ComboBox::from_label(crate::language::tr!(lang, "Snap"))
                .width(66.)
                .selected_text(self.grid.display(unit, lang))
                .show_ui(ui, |ui| {
                    for (value, _) in Snap::CHOICES {
                        ui.selectable_value(&mut self.grid, value, value.display(unit, lang));
                    }
                });
            if ui.button(crate::language::tr!(lang, "Origin")).clicked() {
                self.place(Point2::ORIGIN);
                self.edge_on = false;
            }
        });
        if self.edge_on {
            ui.label(crate::language::tr!(
                lang,
                "Turn the view to see the plane before placing the shape."
            ));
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

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn begin(
        &mut self,
        path: &Path,
        source: &Source,
        shape: Shape,
        support: Support,
        frame: SketchPlane,
        bounds: Option<([f32; 3], [f32; 3])>,
        lang: ferritecad_ui::Language,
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
            Support::XY => crate::language::tr!(lang, "XY plane").to_owned(),
            Support::Plane(id) => source.object_name(id).to_owned(),
            Support::Face { body, .. } => {
                crate::language::phrases::face_of_body(lang, source.object_name(body))
            }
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
            lang,
            frame,
            label,
            path: path.into(),
            version: source.version,
            inputs,
            fields,
            position: ["0".into(), "0".into()],
            centre,
            operation: SolidOperation::NewBody,
            grid: Snap::One,
            edge_on: false,
            first_view: source.objects.is_empty(),
        };
        form.centre_on_face();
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
        let lang = ferritecad_ui::Language::from_ui(ui);
        let title = crate::language::phrases::basic_shape_name(lang, form.plan.shape);
        let panel = Panel::fields(ui, title, running, |ui| form.fields(ui));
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

fn localize_basic_shape_edits(edits: &mut [EditChange], shape: Shape) {
    use crate::language::phrases::{basic_shape_name, basic_shape_profile_name, object_prefix};
    let lang = ferritecad_ui::Language::Russian;
    let map_name = |name: &mut Option<String>| {
        if let Some(n) = name {
            if n == shape.name() {
                *n = basic_shape_name(lang, shape).to_owned();
            } else if *n == format!("{} profile", shape.name()) {
                *n = basic_shape_profile_name(lang, shape);
            } else {
                let mapped = object_prefix(lang, n);
                if mapped != n.as_str() {
                    *n = mapped.to_owned();
                }
            }
        }
    };
    for edit in edits {
        match edit {
            EditChange::AddDatumPlane { name, .. }
            | EditChange::AddSketch { name, .. }
            | EditChange::AddFeature { name, .. } => map_name(name),
            EditChange::AddBody {
                name, feature_name, ..
            } => {
                map_name(name);
                map_name(feature_name);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests;
