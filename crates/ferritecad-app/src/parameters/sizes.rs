// SPDX-License-Identifier: MIT
//! Draft cells and check results are tab-local. Only the edit owner can
//! replace the accepted row or the picture.
use super::{DocumentVersion, EditChange, Field, Request, Source};
use egui::{Key, Modifiers, Ui};
use ferritecad_document::{ObjectKind, ObjectPayload, SizeTable};
use ferritecad_jobs::sizes::SizeCheck;
use ferritecad_kernel::{CancelToken, OperationContext};
use std::sync::mpsc;

#[derive(Default, Debug)]
pub(super) struct Sizes {
    draft: Option<SizeTable>,
    version: Option<DocumentVersion>,
    checks: Vec<SizeCheck>,
    requested: bool,
    running: Option<Worker>,
    message: String,
}

#[derive(Debug)]
struct Worker {
    cancel: CancelToken,
    receive: mpsc::Receiver<Result<Vec<SizeCheck>, String>>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Sizes {
    pub(super) fn sync(&mut self, source: &Source) {
        if self.version != Some(source.version) {
            self.running = None;
            self.requested = false;
            let switched = self
                .draft
                .as_ref()
                .zip(source.sizes.as_ref())
                .is_some_and(|(a, b)| {
                    a.id == b.id
                        && a.active != b.active
                        && a.columns == b.columns
                        && a.rows == b.rows
                });
            if !switched {
                self.checks.clear();
            }
            self.draft = source.sizes.clone();
            self.version = Some(source.version);
            self.message.clear();
        }
    }

    pub(super) fn inspect(&mut self, sessions: &crate::sessions::Sessions, ctx: &egui::Context) {
        if std::mem::take(&mut self.requested) {
            let Some(snapshot) = sessions
                .export_source()
                .filter(|s| Some(s.version()) == self.version)
            else {
                self.message = "Reopen the current part to check its sizes.".into();
                return;
            };
            let (send, receive) = mpsc::channel();
            let operation = OperationContext::default();
            self.running = Some(Worker {
                cancel: operation.cancel().clone(),
                receive,
            });
            let ctx = ctx.clone();
            let result = std::thread::Builder::new()
                .name("Check sizes".into())
                .spawn(move || {
                    let report = ferritecad_occt::OcctKernel::new()
                        .and_then(|mut k| {
                            ferritecad_jobs::sizes::check(snapshot.path(), &mut k, &operation)
                        })
                        .map_err(|e| e.to_string());
                    let _ = send.send(report);
                    ctx.request_repaint();
                });
            if let Err(e) = result {
                self.message = e.to_string();
                self.running = None;
            }
        }
        let Some(worker) = &self.running else { return };
        match worker.receive.try_recv() {
            Ok(Ok(checks)) => self.checks = checks,
            Ok(Err(reason)) => self.message = reason,
            Err(mpsc::TryRecvError::Disconnected) => self.message = "Size check stopped.".into(),
            Err(mpsc::TryRecvError::Empty) => return,
        }
        self.running = None;
    }

    pub(super) fn dirty(&self, source: &Source) -> bool {
        self.version == Some(source.version) && self.draft != source.sizes
    }

    pub(super) fn selector(&self, ui: &mut Ui, source: &Source, enabled: bool) -> Option<Request> {
        let table = source.sizes.as_ref()?;
        let mut selected = None;
        ui.add_enabled_ui(enabled && !self.dirty(source), |ui| {
            egui::ComboBox::from_id_salt(("part size", table.id))
                .selected_text(&table.active)
                .width(92.)
                .show_ui(ui, |ui| {
                    for row in &table.rows {
                        let same = row.name == table.active;
                        let error = self
                            .checks
                            .iter()
                            .find(|c| c.name == row.name)
                            .and_then(|c| c.result.as_ref().err());
                        let label = if error.is_some() {
                            format!("⚠ {}", row.name)
                        } else {
                            row.name.clone()
                        };
                        let choice = ui.selectable_label(same, label);
                        if choice.clicked() && !same {
                            selected = table.selected(&row.name).ok().map(|change| Request {
                                field: Field::Sizes,
                                expected: source.version,
                                change,
                            });
                        }
                        if let Some(reason) = error {
                            choice.on_hover_text(reason);
                        }
                    }
                })
                .response
                .on_hover_text("Active size");
        });
        selected
    }

    pub(super) fn draw(&mut self, ui: &mut Ui, source: &Source, tab: u64) -> Option<Request> {
        self.sync(source);
        let request = |t: SizeTable| Request {
            expected: source.version,
            field: Field::Sizes,
            change: EditChange::SetSizes(Box::new(t)),
        };
        let Some(table) = &mut self.draft else {
            return ui
                .button("Create sizes from parameters")
                .clicked()
                .then(|| request(SizeTable::from_parameters(&source.objects, "Size 1")));
        };
        let dirty = Some(&*table) != source.sizes.as_ref();
        ui.horizontal(|ui| {
            ui.heading("Sizes");
            ui.menu_button("Add column", |ui| {
                let mut count = 0;
                for o in &source.objects {
                    if table.column(o.id).is_some() {
                        continue;
                    }
                    let text = match &o.payload {
                        ObjectPayload::Parameter(p) => p.name.clone(),
                        p if p.kind().is_some_and(ObjectKind::is_feature) => {
                            format!("{} enabled", source.object_name(o.id))
                        }
                        _ => continue,
                    };
                    count += 1;
                    if ui.button(text).clicked() {
                        if let Err(e) = table.add_column(o) {
                            self.message = e.to_string();
                        }
                        ui.close();
                    }
                }
                if count == 0 {
                    ui.label("All parameters and features are included.");
                }
            });
            if self.running.is_some() || self.requested {
                ui.spinner();
                if ui.button("Cancel check").clicked() {
                    self.running = None;
                    self.requested = false;
                    self.message = "Check cancelled.".into();
                }
            } else if ui
                .add_enabled(!dirty, egui::Button::new("Check all"))
                .on_disabled_hover_text("Apply the table first.")
                .clicked()
            {
                self.message.clear();
                self.requested = true;
                ui.ctx().request_repaint();
            }
        });
        ui.weak("Blank cells use the original input. Use true or false for Enabled.");
        if !ferritecad_eval::solver_available()
            && source.objects.iter().any(
                |o| matches!(&o.payload, ObjectPayload::Sketch(s) if !s.constraints.is_empty()),
            )
        {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Rebuilding constrained sketches needs a build with PlaneGCS.",
            );
        }
        let mut selected = None;
        let checks = if dirty { &[][..] } else { &self.checks };
        egui::ScrollArea::both()
            .id_salt("size cells")
            .max_height(220.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                selected = grid(ui, source, table, checks, &mut self.message, tab);
            });
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        let mut action = None;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    Some(&*table) != source.sizes.as_ref(),
                    egui::Button::new("Apply sizes"),
                )
                .clicked()
            {
                action = Some(request(table.clone()));
            }
            if ui
                .add_enabled(dirty, egui::Button::new("Discard changes"))
                .clicked()
            {
                table.clone_from(source.sizes.as_ref().expect("editing an existing table"));
                self.message.clear();
            }
            ui.weak(format!("{} sizes", table.rows.len()));
        });
        action.or_else(|| selected.map(request))
    }
}

fn navigation(
    input: &mut egui::InputState,
    [r, c]: [usize; 2],
    [height, width]: [usize; 2],
) -> Option<[usize; 2]> {
    for (key, modifiers, dr, dc) in [
        (Key::Tab, Modifiers::SHIFT, 0, -1),
        (Key::Tab, Modifiers::NONE, 0, 1),
        (Key::Enter, Modifiers::NONE, 1, 0),
        (Key::ArrowUp, Modifiers::NONE, -1, 0),
        (Key::ArrowDown, Modifiers::NONE, 1, 0),
        (Key::ArrowLeft, Modifiers::NONE, 0, -1),
        (Key::ArrowRight, Modifiers::NONE, 0, 1),
    ] {
        if input.consume_key(modifiers, key) {
            if key == Key::Tab {
                let n = (r * width + c)
                    .saturating_add_signed(dc)
                    .min(height * width - 1);
                return Some([n / width, n % width]);
            }
            return Some([
                r.saturating_add_signed(dr).min(height - 1),
                c.saturating_add_signed(dc).min(width - 1),
            ]);
        }
    }
    None
}

fn result(ui: &mut Ui, check: Option<&SizeCheck>) {
    match check.map(|c| &c.result) {
        Some(Ok(f)) => {
            let [x, y, z] = f.bounds_mm.map(|[a, b]| b - a);
            ui.label(format!(
                "{:.2} mm³ · {x:.2} × {y:.2} × {z:.2} mm",
                f.volume_mm3
            ));
        }
        Some(Err(e)) => {
            ui.colored_label(ui.visuals().error_fg_color, "⚠ Failed")
                .on_hover_text(e);
        }
        None => {
            ui.weak("–");
        }
    }
}

fn grid(
    ui: &mut Ui,
    source: &Source,
    t: &mut SizeTable,
    checks: &[SizeCheck],
    message: &mut String,
    tab: u64,
) -> Option<SizeTable> {
    let mut copy = None;
    let mut remove = None;
    let mut remove_column = None;
    let mut choose = None;
    let active = t
        .rows
        .iter()
        .position(|row| row.name == t.active)
        .unwrap_or(0);
    let shape = [t.rows.len(), t.columns.len() + 1];
    let table_id = t.id;
    let cell_id = |r: usize, c: usize| egui::Id::new(("size cell", tab, table_id, r, c));
    // Handle a rectangular paste before a single-line editor consumes it.
    // Cancel egui's spatial navigation when the grid owns the keystroke.
    let mut focus = None;
    if ui.is_enabled()
        && let Some(id) = ui.memory(|m| m.focused())
        && let Some([r, c]) = (0..shape[0])
            .flat_map(|r| (0..shape[1]).map(move |c| [r, c]))
            .find(|&[r, c]| cell_id(r, c) == id)
    {
        ui.input_mut(|input| {
            if let Some(i) = input.events.iter().position(
                |e| matches!(e, egui::Event::Paste(text) if text.contains(['\n','\t','\r'])),
            ) && let egui::Event::Paste(text) = input.events.remove(i)
            {
                *message = paste_cells(t, r, c, &text).err().unwrap_or_default();
            }
            focus = navigation(input, [r, c], shape);
        });
        if focus.is_some() {
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
    }
    egui::Grid::new(("sizes", t.id))
        .striped(true)
        .spacing([6., 4.])
        .show(ui, |ui| {
            ui.strong("Use");
            ui.strong("Size");
            ui.strong("Rows");
            for (i, &id) in t.columns.iter().enumerate() {
                ui.horizontal(|ui| {
                    let title = super::parameter(source, id)
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| format!("{} enabled", source.object_name(id)));
                    ui.strong(title).on_hover_text(format!(
                        "Original input: {}",
                        t.base(i).unwrap_or_default()
                    ));
                    if ui
                        .small_button("×")
                        .on_hover_text("Remove column and restore original input")
                        .clicked()
                    {
                        remove_column = Some(i);
                    }
                });
            }
            ui.strong("Check");
            ui.end_row();
            for r in 0..shape[0] {
                ui.push_id(r, |ui| {
                    if ui
                        .radio(r == active, "")
                        .on_hover_text("Apply the table and use this size")
                        .clicked()
                    {
                        choose = Some(r);
                    }
                });
                for c in 0..shape[1] {
                    let hint = c
                        .checked_sub(1)
                        .and_then(|i| t.base(i))
                        .unwrap_or_default()
                        .to_owned();
                    let text = if c == 0 {
                        &mut t.rows[r].name
                    } else {
                        &mut t.rows[r].cells[c - 1]
                    };
                    let editor = egui::TextEdit::singleline(text)
                        .id(cell_id(r, c))
                        .hint_text(hint)
                        .lock_focus(true);
                    let response = ui.add_sized([108., 21.], editor);
                    if c == 0 {
                        ui.horizontal(|ui| {
                            if ui
                                .small_button("Copy")
                                .on_hover_text("Add a copy below this row")
                                .clicked()
                            {
                                copy = Some(r);
                            }
                            if ui
                                .add_enabled(
                                    shape[0] > 1 && r != active,
                                    egui::Button::new("−").small(),
                                )
                                .on_hover_text("Remove row")
                                .clicked()
                            {
                                remove = Some(r);
                            }
                        });
                    }
                    if response.gained_focus() || focus == Some([r, c]) {
                        response.scroll_to_me(None);
                    }
                    if c > 0 && response.changed() && text.contains(',') {
                        *text = text.replace(',', ".");
                    }
                }
                result(ui, checks.get(r));
                ui.end_row();
            }
        });
    if let Some([r, c]) = focus {
        ui.memory_mut(|m| m.request_focus(cell_id(r, c)));
    }
    t.active = t.rows[active].name.clone();
    if let Some(i) = copy {
        let mut row = t.rows[i].clone();
        let mut n = t.rows.len() + 1;
        while t.rows.iter().any(|row| row.name == format!("Size {n}")) {
            n += 1;
        }
        row.name = format!("Size {n}");
        t.rows.insert(i + 1, row);
        ui.memory_mut(|m| m.request_focus(cell_id(i + 1, 0)));
    }
    if let Some(i) = remove {
        t.rows.remove(i);
    }
    if let Some(i) = remove_column {
        t.remove_column(i);
    }
    choose.map(|r| {
        let mut requested = t.clone();
        requested.active = t.rows[r].name.clone();
        requested
    })
}

fn paste_cells(t: &mut SizeTable, r: usize, c: usize, text: &str) -> Result<(), String> {
    let lines: Vec<_> = text
        .lines()
        .map(|s| s.split('\t').collect::<Vec<_>>())
        .collect();
    if r + lines.len() > t.rows.len() || lines.iter().any(|row| c + row.len() > t.columns.len() + 1)
    {
        return Err("Add enough rows and columns before pasting.".into());
    }
    for (row, line) in t.rows[r..].iter_mut().zip(lines) {
        for (i, value) in line.into_iter().enumerate() {
            if i + c == 0 {
                row.name = value.into();
            } else {
                row.cells[i + c - 1] = value.replace(',', ".");
            }
        }
    }
    Ok(())
}
