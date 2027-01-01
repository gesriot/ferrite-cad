// SPDX-License-Identifier: MIT
use super::*;
use crate::{
    language::text,
    ribbon::{self, Command, Group, Icon},
    workspace::View,
};

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Insert,
    File,
    Copy,
    Move,
    Ground,
    Mate,
    Repeat,
    Flip,
    EditPart,
    Update,
    Remove,
}

impl Tool {
    fn command(self) -> Command {
        use Tool::*;
        let (name, icon, help) = match self {
            Insert => (
                text!("Insert"),
                Icon::Block,
                text!("Place a body or a STEP part from this document."),
            ),
            File => (
                text!("From file…"),
                Icon::Open,
                text!("Insert an embedded .fcad part. You can also drop it here."),
            ),
            Copy => (
                text!("Duplicate"),
                Icon::Copy,
                text!("Place another instance of the selected component."),
            ),
            Move => (
                text!("Move"),
                Icon::Move,
                text!("Drag an arrow or click it to move by one step."),
            ),
            Ground => (
                text!("Ground"),
                Icon::Isolate,
                text!("Fix or release the selected instance at its current position."),
            ),
            Mate => (
                text!("Mate"),
                Icon::Coincident,
                text!("Pick two named anchors. Hover over the second to preview."),
            ),
            Repeat => (
                text!("Repeat mate"),
                Icon::Pattern,
                text!("Copy the second instance onto another anchor."),
            ),
            Flip => (
                text!("Flip"),
                Icon::Mirror,
                text!("Reverse the seating direction."),
            ),
            EditPart => (
                text!("Edit in place"),
                Icon::Edit,
                text!("Focus on this component at its assembled position."),
            ),
            Update => (
                text!("Update…"),
                Icon::Restore,
                text!("Choose a replacement snapshot of the same body."),
            ),
            Remove => (
                text!("Remove"),
                Icon::DeleteFaces,
                text!("Remove a mate or a free instance."),
            ),
        };
        Command::new(name, icon, help, "")
    }
}

pub(crate) fn source_note(source: &ComponentSource, lang: Language) -> Option<&'static str> {
    match source {
        ComponentSource::LocalBody { .. } => None,
        ComponentSource::ExternalPart { .. } => Some(tr!(
            lang,
            "Edit the source part, then choose Update in Assembly."
        )),
        ComponentSource::StepDefinition { .. } => Some(tr!(
            lang,
            "Make a body from the STEP part before editing it."
        )),
    }
}

pub(crate) fn bar(ui: &mut egui::Ui, view: &mut View<'_>) {
    use Tool::*;
    const GROUPS: &[Group<Tool>] = &[
        Group(text!("Instances"), &[Insert, File, Copy, Move, Ground]),
        Group(text!("Mates"), &[Mate, Repeat, Flip]),
        Group(text!("Component"), &[EditPart, Update, Remove]),
    ];
    let lang = Language::from_ui(ui);
    let (Some(source), Some(path), Some((_, nav))) = (
        view.scene.edit_source,
        view.scene.document,
        &view.sections.model,
    ) else {
        return;
    };
    let sketch = &mut view.sections.sketch;
    let available =
        crate::commands::editing_available(source, view.sections.model_available).is_ok();
    let editor = &mut sketch.assembly;
    let asm = source.assembly.as_ref();
    let selected = asm.and_then(|a| editor.selected.and_then(|id| a.instance(id)));
    let mate = asm.and_then(|a| nav.selected.and_then(|key| a.mate(key.0)));
    let repeat = asm.and_then(|a| {
        mate.or_else(|| {
            a.mates
                .iter()
                .rev()
                .find(|m| Some(m.second.instance) == editor.selected)
        })
    });
    let external = selected.and_then(|i| match asm?.component(i.component)?.source {
        ComponentSource::ExternalPart { body, .. } => Some((i.component, body)),
        _ => None,
    });
    let lang_select = tr!(lang, "Select an instance in the tree or the view.");
    ribbon::strip(ui, 3, GROUPS, Tool::command, |ui, tool, tile| {
        let denied = match tool {
            Flip if editor.mating() && editor.can_apply => None,
            _ if !available || !editor.can_apply => {
                Some(tr!(lang, "Finish the current operation or dialog first."))
            }
            Mate if asm.is_none_or(|a| a.instances.len() < 2) => {
                Some(tr!(lang, "Insert two instances first."))
            }
            Repeat if repeat.is_none() => Some(tr!(lang, "Select a mate or its second instance.")),
            Flip if mate.is_none() => Some(tr!(lang, "Select a mate or start a new one.")),
            Update if external.is_none() => Some(tr!(lang, "Select an external .fcad instance.")),
            Remove if mate.is_some() => None,
            Copy | Ground | Move | EditPart | Remove if selected.is_none() => Some(lang_select),
            Move if selected.is_some_and(|i| {
                i.grounded
                    || asm.is_some_and(|a| {
                        a.mates
                            .iter()
                            .any(|m| [m.first.instance, m.second.instance].contains(&i.id))
                    })
            }) =>
            {
                Some(tr!(
                    lang,
                    "Release the ground or remove the mate before moving this instance."
                ))
            }
            _ => None,
        };
        let on = match tool {
            Mate => editor.mating(),
            Insert => matches!(editor.mode, Mode::Insert),
            Move => matches!(editor.mode, Mode::Move),
            Ground => selected.is_some_and(|i| i.grounded),
            EditPart => editor.editing.is_some(),
            Flip => matches!(&editor.mode, Mode::Mate(p) if p.flipped),
            _ => false,
        };
        if !tool.command().button(ui, tile, denied, on, None).clicked() {
            return;
        }
        editor.error = None;
        if tool != EditPart {
            editor.editing = None;
        }
        match tool {
            Insert => editor.mode = Mode::Insert,
            File | Update => {
                editor.update = if tool == Update { external } else { None };
                editor.browse = true;
            }
            Mate | Repeat => {
                let mut pair = Pair::default();
                if let Some(m) = if tool == Repeat { repeat } else { mate } {
                    pair.kind = m.kind;
                    pair.linear = m.linear_limits;
                    pair.angular = m.angular_limits;
                    pair.slide = [m.slide_x_mm, m.slide_y_mm];
                    pair.flipped = m.flipped;
                    pair.offset = m.offset_mm;
                    pair.angle = m.angle_rad.to_degrees();
                    if tool == Repeat {
                        pair.first = Some(m.second);
                        pair.repeat = asm
                            .and_then(|a| a.instance(m.second.instance))
                            .map(|i| i.component);
                    } else {
                        pair.id = m.id;
                        pair.replace = true;
                    }
                }
                editor.mode = Mode::Mate(Box::new(pair));
            }
            Flip => {
                if let Mode::Mate(p) = &mut editor.mode {
                    p.flipped = !p.flipped
                } else if let Some(m) = mate {
                    editor.submit(
                        source,
                        path,
                        vec![change(Edit::UpdateMate {
                            mate: m.id,
                            name: None,
                            kind: None,
                            first: None,
                            second: None,
                            offset_mm: None,
                            slide_x_mm: None,
                            slide_y_mm: None,
                            angle_rad: None,
                            flipped: Some(!m.flipped),
                            linear_limits: None,
                            angular_limits: None,
                        })],
                    );
                }
            }
            Remove if mate.is_some() => {
                if let Some(m) = mate {
                    let mut changes = vec![change(Edit::RemoveMate { mate: m.id })];
                    // Keep both sides where they were when the link was cut.
                    for end in [m.first, m.second] {
                        if let Some(t) = source.instance_world.get(&end.instance) {
                            changes.push(move_instance(end.instance, *t, None));
                        }
                    }
                    editor.submit(source, path, changes);
                }
            }
            _ => {
                if let Some(i) = selected {
                    match tool {
                        Copy => editor.add(source, path, i.component, vec![]),
                        Move => {
                            editor.step = 10.;
                            editor.mode = Mode::Move;
                        }
                        Ground => {
                            if let Some(t) = source.instance_world.get(&i.id) {
                                editor.submit(
                                    source,
                                    path,
                                    vec![move_instance(i.id, *t, Some(!i.grounded))],
                                );
                            }
                        }
                        EditPart => editor.editing = Some(i.id),
                        Remove => editor.submit(
                            source,
                            path,
                            vec![change(Edit::RemoveInstance { instance: i.id })],
                        ),
                        _ => {}
                    }
                }
            }
        }
        ui.ctx().request_repaint();
    });
}

fn limits(ui: &mut egui::Ui, label: &str, limits: &mut Option<MateLimits>, unit: f64) {
    let mut enabled = limits.is_some();
    if ui.checkbox(&mut enabled, label).changed() {
        *limits = enabled.then_some(MateLimits {
            min: 0.,
            max: 100. * unit,
        });
    }
    if let Some(lim) = limits {
        ui.horizontal(|ui| {
            for (label, value) in [("min", &mut lim.min), ("max", &mut lim.max)] {
                let mut shown = *value / unit;
                if ui
                    .add(egui::DragValue::new(&mut shown).prefix(format!("{label} ")))
                    .changed()
                {
                    *value = shown * unit;
                }
            }
        });
    }
}

impl Editor {
    pub fn select_row(&mut self, source: &Source, key: ModelKey, double: bool) {
        let Some(a) = &source.assembly else { return };
        self.picked = None;
        self.selected = instance(a, key).map(|i| i.id);
        if double && let Some(id) = self.selected {
            self.editing = Some(id);
        }
    }

    pub fn panel(
        &mut self,
        ui: &mut egui::Ui,
        source: &Source,
        path: &Path,
        preview: &mut crate::sketch::Preview,
    ) {
        let lang = Language::from_ui(ui);
        if self.can_apply
            && let Some(file) = self.file.take()
        {
            let update = self.update.take();
            self.insert_file(source, path, &file, update);
        }
        if let Some(i) = self
            .editing
            .and_then(|id| source.assembly.as_ref()?.instance(id))
        {
            ui.strong(&i.name);
            if let Some(c) = source
                .assembly
                .as_ref()
                .and_then(|a| a.component(i.component))
                && let Some(note) = source_note(&c.source, lang)
            {
                ui.label(note);
            }
            if ui.button(tr!(lang, "Return to assembly")).clicked() {
                self.editing = None;
            }
            ui.separator();
        }
        if let Some(message) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        if !self.active() {
            return;
        }
        let cancel = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        match &mut self.mode {
            Mode::Insert => {
                ui.heading(tr!(lang, "Insert"));
                ui.label(tr!(
                    lang,
                    "The first instance is grounded. Drop a .fcad file or choose a part below."
                ));
                let consumed = ferritecad_document::consumed_bodies(&source.objects);
                for object in &source.objects {
                    ui.push_id(object.id, |ui| match &object.payload {
                        ObjectPayload::Body(b)
                            if b.shown_feature().is_some() && !consumed.contains(&object.id) =>
                        {
                            if ui.button(source.object_name(object.id)).clicked() {
                                self.insert_body(source, path, object.id);
                            }
                        }
                        ObjectPayload::ImportedStep(s) => {
                            for d in s.scene.definitions.iter().filter(|d| d.solids > 0) {
                                if ui
                                    .button(if d.name.is_empty() { &d.key } else { &d.name })
                                    .clicked()
                                {
                                    self.insert_step(source, path, object.id, &d.key);
                                }
                            }
                        }
                        _ => {}
                    });
                }
            }
            Mode::Move => {
                ui.heading(tr!(lang, "Move"));
                ui.label(tr!(lang, "Drag an arrow or click it to move by one step."));
                ui.horizontal(|ui| {
                    ui.label(tr!(lang, "Step (mm)"));
                    ui.add(egui::DragValue::new(&mut self.step).range(0.001..=1e6));
                });
                ui.horizontal_wrapped(|ui| {
                    for (i, label) in ["X", "Y", "Z"].iter().enumerate() {
                        for sign in [-1., 1.] {
                            if ui
                                .button(format!("{}{label}", if sign > 0. { "+" } else { "−" }))
                                .clicked()
                            {
                                self.shift(source, path, i, sign * self.step);
                            }
                        }
                    }
                });
            }
            Mode::Mate(pair) => {
                ui.heading(tr!(lang, "Mate"));
                ui.label(if pair.repeat.is_some() {
                    tr!(lang, "Pick the next seat.")
                } else if pair.first.is_none() {
                    tr!(lang, "Pick the first anchor.")
                } else {
                    tr!(lang, "Hover to preview, then click the second anchor.")
                });
                ui.horizontal_wrapped(|ui| {
                    for (k, label) in [
                        (MateKind::Rigid, tr!(lang, "Rigid")),
                        (MateKind::Revolute, tr!(lang, "Revolute")),
                        (MateKind::Slider, tr!(lang, "Slider")),
                        (MateKind::Cylindrical, tr!(lang, "Cylindrical")),
                        (MateKind::Planar, tr!(lang, "Planar")),
                    ] {
                        ui.selectable_value(&mut pair.kind, k, label);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(tr!(lang, "Offset (mm)"));
                    ui.add(egui::DragValue::new(&mut pair.offset).speed(0.1));
                });
                ui.horizontal(|ui| {
                    ui.label(tr!(lang, "Angle (°)"));
                    ui.add(egui::DragValue::new(&mut pair.angle));
                });
                if pair.kind == MateKind::Planar {
                    ui.horizontal(|ui| {
                        for (label, value) in ["X", "Y"].into_iter().zip(&mut pair.slide) {
                            ui.label(label);
                            ui.add(egui::DragValue::new(value).speed(0.1));
                        }
                    });
                }
                if pair.kind.allows_linear_limits() {
                    limits(ui, tr!(lang, "Linear limits (mm)"), &mut pair.linear, 1.);
                }
                if pair.kind.allows_angular_limits() {
                    limits(
                        ui,
                        tr!(lang, "Angular limits (°)"),
                        &mut pair.angular,
                        1_f64.to_radians(),
                    );
                }
                ui.checkbox(&mut pair.flipped, tr!(lang, "Flip"));
                if pair.first.is_some()
                    && pair.repeat.is_none()
                    && ui.button(tr!(lang, "Pick again")).clicked()
                {
                    pair.first = None;
                }
                if let Some(asm) = &source.assembly
                    && let Some(target) = pair.over
                    && let Some(changes) = pair.changes(asm, target)
                {
                    preview.show(ui, source.version, &Ok(changes));
                }
            }
            Mode::Idle => {}
        }
        if ui.button(tr!(lang, "Cancel")).clicked() || cancel {
            self.cancel();
        }
        ui.separator();
    }
}
