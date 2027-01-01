// SPDX-License-Identifier: MIT
//! A plane draft owns references, never shape handles. Only the owner evaluates its frame.
mod construction;
mod fields;
mod picking;
mod picture;
pub(crate) use picture::focus;
#[cfg(test)]
mod tests;

use crate::{
    edge_selection::{History, Kind},
    operation::{Action, Panel, message},
    sessions::{Outcome, Sessions},
    sketch::Preview,
    sketch_facts::Source,
};
use ferritecad_document::{
    DatumEnd, DatumPlane as Plane, DatumReference as Ref, DocumentVersion, EditChange, Expression,
    ObjectLabels, ObjectPayload, SketchLabels, SketchUnits,
};
use ferritecad_jobs::EditRequest;
use ferritecad_kernel::{OperationContext, SketchPlane};
use ferritecad_types::{CadError, ObjectId, Result};
#[cfg(test)]
use ferritecad_types::{Dimension, Unit};
use ferritecad_ui::ModelNavigation;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
};

#[derive(Debug, Default)]
pub(crate) struct Editor {
    overlay: picture::Overlay,
    form: Option<Box<Form>>,
    pub(crate) can_apply: bool,
    pub(crate) pending: Option<EditRequest>,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
enum Method {
    AxisPoints,
    AxisPlanes,
    Cylinder,
    ThroughNormal,
    Coordinates,
    VertexPoint,
    Center,
    Intersection,
    Tangent,
    Angle,
    Points,
    Midplane,
    Normal,
    Offset,
}

#[derive(Debug)]
struct Form {
    axes: Vec<ObjectId>,
    points: Vec<ObjectId>,
    xyz: [String; 3],
    original: Option<ObjectPayload>,
    path: PathBuf,
    version: DocumentVersion,
    object: ObjectId,
    name: String,
    /// Free names for a new plane, axis or point.
    fresh: [String; 3],
    saved: Option<Plane>,
    history: History,
    names: ObjectLabels,
    sketches: HashMap<ObjectId, SketchLabels>,
    planes: Vec<ObjectId>,
    units: SketchUnits,
    values: crate::quantity::Inputs,
    method: Method,
    inputs: [Option<Ref>; 3],
    active: usize,
    number: String,
    end: DatumEnd,
    initial_state: String,
    problem: Option<String>,
    read: Option<Read>,
}

impl Form {
    pub(super) fn input_state(&self) -> String {
        format!(
            "{}|{:?}|{:?}|{:?}|{}|{:?}",
            self.name, self.method, self.inputs, self.xyz, self.number, self.end
        )
    }
}

#[derive(Debug)]
struct Read {
    plane: Plane,
    frame: Arc<OnceLock<std::result::Result<SketchPlane, String>>>,
}

impl Editor {
    pub(crate) fn active(&self) -> bool {
        self.form.is_some()
    }

    pub(crate) fn has_input(&self) -> bool {
        self.form
            .as_ref()
            .is_some_and(|f| f.input_state() != f.initial_state)
    }

    pub(crate) fn form_kind(&self) -> Option<crate::close_window::FormKind> {
        Some(match self.form.as_ref()?.method.construction_title() {
            Some("Axis") => crate::close_window::FormKind::Axis,
            Some(_) => crate::close_window::FormKind::Point,
            None => crate::close_window::FormKind::Plane,
        })
    }

    pub(crate) fn begin(&mut self, path: &Path, source: &Source, edit: Option<ObjectId>) -> bool {
        if self.active() {
            return false;
        }
        let object = edit.unwrap_or_else(ObjectId::new);
        let fresh =
            ["Plane", "Axis", "Point"].map(|kind| crate::object_names::next(&source.objects, kind));
        let mut form = Form {
            axes: vec![],
            points: vec![],
            xyz: std::array::from_fn(|_| "0".into()),
            original: None,
            path: path.into(),
            version: source.version,
            object,
            name: fresh[0].clone(),
            fresh,
            saved: None,
            history: History::before(source, object),
            names: source.model_tree.labels.clone(),
            sketches: HashMap::new(),
            planes: vec![],
            units: source.sketch_units,
            values: source.inputs(),
            method: Method::Angle,
            inputs: [None; 3],
            active: 0,
            number: crate::quantity::shown(30f64.to_radians(), source.sketch_units.angle_unit()),
            end: DatumEnd::Start,
            initial_state: String::new(),
            problem: None,
            read: None,
        };
        for o in &source.objects {
            match &o.payload {
                ObjectPayload::DatumPoint(_) | ObjectPayload::DatumAxis(_) => {
                    if matches!(o.payload, ObjectPayload::DatumAxis(_)) {
                        form.axes.push(o.id);
                    } else {
                        form.points.push(o.id);
                    }
                    if edit == Some(o.id) {
                        form.restore_construction(&o.payload);
                        form.original = Some(o.payload.clone());
                        form.name = source.object_name(o.id).into();
                    }
                }
                ObjectPayload::DatumPlane(plane) => {
                    form.planes.push(o.id);
                    if edit == Some(o.id) {
                        if !form.restore(plane) {
                            return false;
                        }
                        form.name = source.object_name(o.id).into();
                        form.saved = Some(plane.clone());
                    }
                }
                ObjectPayload::Sketch(sketch) => {
                    form.sketches
                        .insert(o.id, SketchLabels::new(sketch, form.units));
                }
                _ => {}
            }
        }
        if edit.is_some() && form.saved.is_none() && form.original.is_none() {
            return false;
        }
        form.initial_state = form.input_state();
        self.form = Some(Box::new(form));
        true
    }

    pub(crate) fn select_created(&self, source: &Source, nav: &mut ModelNavigation) {
        if let Some(f) = &self.form
            && (source.datum_planes.iter().any(|(id, _)| *id == f.object)
                || source.points.contains_key(&f.object)
                || source.axes.contains_key(&f.object))
        {
            nav.shown_planes.insert(f.object);
            select(source, nav, f.object);
        }
    }

    pub(crate) fn inspect(&mut self, sessions: &Sessions, ctx: &egui::Context) {
        let Some(f) = &mut self.form else { return };
        let Ok(plane) = f.definition() else {
            f.read = None;
            return;
        };
        if f.read.as_ref().is_some_and(|r| r.plane == plane) {
            return;
        }
        let Some((port, snapshot)) = sessions
            .switch_picture()
            .filter(|(_, s)| s.version() == f.version)
        else {
            return;
        };
        let frame = Arc::new(OnceLock::new());
        let reply = Arc::downgrade(&frame);
        f.read = Some(Read {
            plane: plane.clone(),
            frame,
        });
        let object = f.object;
        let ctx = ctx.clone();
        let inputs = f.inputs;
        let fields = f.method.fields();
        let names = f.inputs.map(|r| r.map(|r| f.label(r)).unwrap_or_default());
        port.inspect(
            snapshot.version(),
            move |model, kernel| {
                // A split or lost name needs an address in the form, even when
                // more than one field takes the same kind of input.
                for (i, input) in inputs.into_iter().enumerate() {
                    if let Some(Ref::Model { result, entity }) = input
                        && model
                            .topology()
                            .resolve(entity.meaning.kind, object, result, &[entity])
                            .is_err()
                    {
                        return Err(CadError::input(format!(
                            "{} · {}. Pick a replacement.",
                            fields[i].0, names[i]
                        )));
                    }
                }
                model.evaluate_plane(object, &plane, kernel, &OperationContext::default())
            },
            move |result| {
                if let Some(slot) = reply.upgrade() {
                    let _ = slot.set(result.map_err(|e| e.to_string()));
                    ctx.request_repaint();
                }
            },
        );
    }

    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        outcome: Outcome<&str>,
        preview: &mut Preview,
    ) {
        let Some(f) = &mut self.form else { return };
        let title = if let Some(title) = f.method.construction_title() {
            if f.original.is_some() {
                format!("Edit {title} · {}", f.name)
            } else {
                title.into()
            }
        } else if f.saved.is_some() {
            format!("Edit plane · {}", f.name)
        } else {
            "Plane".into()
        };
        let panel = Panel::fields(ui, &title, running, |ui| f.fields(ui));
        let definition = f.definition();
        if let Ok(plane) = &definition
            && f.read.as_ref().is_none_or(|r| r.plane != *plane)
        {
            ui.ctx().request_repaint();
        }
        let mut problem = f.problem.clone();
        let changes = if f.method.construction_title().is_some() {
            f.construction_changes()
        } else {
            definition.and_then(|plane| {
                if let Some(Err(reason)) = f.frame(&plane) {
                    return Err(CadError::input(reason.clone()));
                }
                Ok(f.changes(plane))
            })
        };
        if let Err(reason) = &changes
            && problem.is_none()
            && f.complete()
        {
            problem = Some(reason.to_string());
        }
        let enabled = self.can_apply && matches!(&changes, Ok(v) if !v.is_empty());
        let action = panel.finish(ui, preview, f.version, &changes, enabled, |ui| {
            message(ui, problem.as_deref(), Some(&outcome));
        });
        match action {
            Action::Apply => {
                self.pending = Some(EditRequest {
                    source: f.path.clone(),
                    destination: PathBuf::new(),
                    expected: f.version,
                    changes: changes.expect("enabled"),
                })
            }
            Action::Cancel => *self = Self::default(),
            Action::None => {}
        }
    }
}

fn select(source: &Source, nav: &mut ModelNavigation, object: ObjectId) {
    crate::commands::select_row(source, nav, (object, None, None));
    nav.picture = false;
    nav.readout = None;
}

impl Form {
    fn frame(&self, plane: &Plane) -> Option<&std::result::Result<SketchPlane, String>> {
        self.read
            .as_ref()
            .filter(|read| &read.plane == plane)?
            .frame
            .get()
    }
    fn changes(&self, plane: Plane) -> Vec<EditChange> {
        let object = self.object;
        match &self.saved {
            Some(p) if p == &plane => vec![],
            Some(_) => vec![EditChange::SetDatumPlane { object, plane }],
            None => vec![EditChange::AddDatumPlane {
                object,
                name: Some(self.name.clone()),
                plane,
            }],
        }
    }
}

pub(crate) fn reference_label(
    names: &ObjectLabels,
    sketches: &HashMap<ObjectId, SketchLabels>,
    r: Ref,
) -> String {
    match r {
        Ref::Axis { object } | Ref::DatumPoint { object } | Ref::Plane { object } => {
            names.get(object).into()
        }
        Ref::Model { entity, .. } => names.reference(entity),
        Ref::Curve { sketch, curve } => format!(
            "{} · {}",
            names.get(sketch),
            sketches
                .get(&sketch)
                .map_or("missing curve", |s| s.curve(curve))
        ),
        Ref::Point { sketch, point } => format!(
            "{} · {}",
            names.get(sketch),
            sketches
                .get(&sketch)
                .map_or_else(|| "missing point".into(), |s| s.point(point))
        ),
    }
}

/// A horizontal drag doubles the value every 160 logical pixels.
pub(crate) fn factor_arrow(
    ctx: &egui::Context,
    clip: egui::Rect,
    label: &str,
    text: &str,
) -> Option<f64> {
    let at = clip.center_bottom() - egui::vec2(80., 52.);
    egui::Area::new(egui::Id::new(("factor", label)))
        .fixed_pos(at)
        .movable(false)
        .show(ctx, |ui| {
            let (rect, response) =
                ui.allocate_exact_size(egui::vec2(160., 32.), egui::Sense::drag());
            let color = if response.hovered() || response.dragged() {
                egui::Color32::GOLD
            } else {
                egui::Color32::LIGHT_BLUE
            };
            let painter = ui.painter();
            painter.rect_filled(rect, 5., egui::Color32::from_black_alpha(215));
            painter.text(
                rect.left_center() + egui::vec2(7., 0.),
                egui::Align2::LEFT_CENTER,
                format!("{label}  {text}"),
                egui::FontId::proportional(13.),
                color,
            );
            painter.arrow(
                rect.right_center() - egui::vec2(42., 0.),
                egui::vec2(34., 0.),
                egui::Stroke::new(2., color),
            );
            let response = response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
            let dx = response.drag_delta().x;
            (dx != 0.).then(|| (f64::from(dx) / 160.).exp2())
        })
        .inner
}
