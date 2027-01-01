// SPDX-License-Identifier: MIT
//! File panels are bound to the tab and version that asked for them. A worker
//! holds that version alive even when the user has never saved the part.
use super::{DocumentVersion, EditChange, Field, Request, SizeCheck, SizeTable, Sizes, Source, Ui};
use crate::{dialogs::Action, sessions::Sessions};
use ferritecad_document::Document;
use ferritecad_jobs::{
    Existing,
    sizes::{self, ExportPlan, ExportReport, Format},
};
use ferritecad_kernel::{CancelToken, OperationContext, ProgressSink};
use ferritecad_occt::OcctKernel;
use ferritecad_types::Result;
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    thread::JoinHandle,
};

#[derive(Debug)]
pub(crate) struct Picker {
    pub(crate) action: Action,
    version: DocumentVersion,
    tab: u64,
}

#[derive(Debug)]
enum Task {
    Check,
    Load(PathBuf),
    Save(PathBuf, bool, Existing<'static>),
    Plan(PathBuf, Format, Vec<String>),
    Export(ExportPlan),
}

#[derive(Debug)]
enum Answer {
    Checked(Vec<SizeCheck>),
    Loaded(SizeTable),
    Saved(PathBuf),
    Reviewed(ExportPlan),
    Finished(ExportReport),
}

impl Task {
    fn run(self, source: &Path, part: &Path, ctx: &OperationContext) -> Result<Answer> {
        match self {
            Self::Check => sizes::check(source, &mut OcctKernel::new()?, ctx).map(Answer::Checked),
            Self::Load(csv) => {
                let doc = Document::open_read_only(source)?;
                let table = sizes::read_csv(&doc, &csv)?;
                doc.validate_sizes(&table)?;
                Ok(Answer::Loaded(table))
            }
            Self::Save(csv, semicolon, existing) => {
                sizes::save_csv(source, part, &csv, semicolon, existing, ctx)?;
                Ok(Answer::Saved(csv))
            }
            Self::Plan(folder, format, names) => {
                ExportPlan::read(source, part, &folder, &names, format).map(Answer::Reviewed)
            }
            Self::Export(plan) => plan
                .run(source, Existing::Replace, OcctKernel::new, ctx)
                .map(Answer::Finished),
        }
    }
}

#[derive(Debug)]
struct Worker {
    cancel: CancelToken,
    handle: Option<JoinHandle<()>>,
    receive: mpsc::Receiver<Result<Answer>>,
    progress: mpsc::Receiver<usize>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.cancel();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

#[derive(Debug)]
struct Setup {
    format: Format,
    rows: Vec<bool>,
    folder: Option<PathBuf>,
}

#[derive(Debug)]
enum Panel {
    Import(SizeTable, [(String, String); 3]),
    ReplaceCsv(PathBuf),
    Setup(Setup),
    Review(Setup, ExportPlan),
    Finished(PathBuf, ExportReport),
}

#[derive(Default, Debug)]
pub(in crate::parameters) struct Files {
    pub(in crate::parameters) picker: Option<Picker>,
    panel: Option<Panel>,
    semicolon: bool,
    pending: Option<Task>,
    worker: Option<Worker>,
    exporting: Vec<String>,
    completed: usize,
    checking: bool,
}

impl Files {
    pub(in crate::parameters) fn active(&self) -> bool {
        self.panel.is_some() || self.busy()
    }

    pub(in crate::parameters) fn cancel_and_take_worker(&mut self) -> Option<JoinHandle<()>> {
        self.pending = None;
        let mut worker = self.worker.take()?;
        worker.cancel.cancel();
        worker.handle.take()
    }

    fn busy(&self) -> bool {
        self.pending.is_some() || self.worker.is_some()
    }

    fn start(&mut self, task: Task) {
        self.checking = matches!(task, Task::Check);
        self.exporting = match &task {
            Task::Export(plan) => plan.outputs().iter().map(|o| o.name.clone()).collect(),
            _ => Vec::new(),
        };
        self.completed = 0;
        self.pending = Some(task);
    }

    fn spawn(
        &mut self,
        sessions: &Sessions,
        version: Option<DocumentVersion>,
        ctx: &egui::Context,
        task: Task,
    ) -> Result<()> {
        let snapshot = sessions
            .export_source()
            .filter(|s| Some(s.version()) == version)
            .ok_or_else(|| {
                ferritecad_types::CadError::input("Reopen the current part to use its sizes.")
            })?;
        let part = sessions
            .suggestion()
            .unwrap_or_else(|| "Untitled.fcad".into());
        let (send, receive) = mpsc::channel();
        let (update, progress) = mpsc::channel();
        let total = self.exporting.len();
        let repaint = ctx.clone();
        let operation =
            OperationContext::default().with_progress(ProgressSink::new(move |fraction| {
                if total > 0 {
                    let _ = update.send((fraction * total as f64).round() as usize);
                    repaint.request_repaint();
                }
            }));
        let cancel = operation.cancel().clone();
        let ctx = ctx.clone();
        let handle = std::thread::Builder::new()
            .name("Part sizes".into())
            .spawn(move || {
                let _ = send.send(task.run(snapshot.path(), &part, &operation));
                ctx.request_repaint();
            })?;
        self.worker = Some(Worker {
            cancel,
            handle: Some(handle),
            receive,
            progress,
        });
        Ok(())
    }

    pub(in crate::parameters) fn chosen(
        &mut self,
        picker: Picker,
        path: PathBuf,
        sessions: &Sessions,
        message: &mut String,
    ) {
        if sessions.tab().key() != picker.tab
            || sessions
                .export_source()
                .is_none_or(|s| s.version() != picker.version)
            || self.busy()
        {
            return;
        }
        message.clear();
        match picker.action {
            Action::LoadCsv => self.start(Task::Load(path)),
            Action::SaveCsv => {
                if !path
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("csv"))
                {
                    *message = "Choose a filename ending in .csv.".into();
                    return;
                }
                match ferritecad_jobs::path_entry_exists(&path) {
                    Ok(true) => self.panel = Some(Panel::ReplaceCsv(path)),
                    Ok(false) => self.start(Task::Save(
                        path,
                        self.semicolon,
                        Existing::Keep {
                            advice: "choose another file",
                        },
                    )),
                    Err(e) => *message = e.to_string(),
                }
            }
            Action::SizeFolder => {
                if let Some(Panel::Setup(setup)) = &mut self.panel {
                    setup.folder = Some(path);
                }
            }
            _ => {}
        }
    }

    pub(super) fn controls(
        &mut self,
        ui: &mut Ui,
        source: &Source,
        tab: u64,
        message: &mut String,
    ) -> Option<Request> {
        let picker = |action| Picker {
            action,
            version: source.version,
            tab,
        };
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            if let Some(table) = &source.sizes {
                if ui.button("Export sizes…").clicked() {
                    self.panel = Some(Panel::Setup(Setup {
                        format: Format::Stl,
                        rows: vec![true; table.rows.len()],
                        folder: None,
                    }));
                    message.clear();
                }
                if ui.button("Save CSV…").clicked() {
                    self.picker = Some(picker(Action::SaveCsv));
                }
                ui.checkbox(&mut self.semicolon, "Semicolon")
                    .on_hover_text("Save with semicolons and decimal commas");
            }
            if ui.button("Load CSV…").clicked() {
                self.picker = Some(picker(Action::LoadCsv));
            }
            if let Some(table) = &source.sizes
                && ui
                    .button("Remove table")
                    .on_hover_text(format!(
                        "Keep size ‘{}’ and remove the table. Undo restores it.",
                        table.active
                    ))
                    .clicked()
            {
                remove = Some(Request {
                    expected: source.version,
                    field: Field::Sizes,
                    change: EditChange::RemoveSizes { object: table.id },
                });
            }
        });
        remove
    }

    pub(super) fn check(&mut self) {
        self.start(Task::Check);
    }
}

impl Sizes {
    pub(in crate::parameters) fn inspect(&mut self, sessions: &Sessions, ctx: &egui::Context) {
        let files = &mut self.files;
        if let Some(task) = files.pending.take()
            && let Err(e) = files.spawn(sessions, self.version, ctx, task)
        {
            self.message = e.to_string();
        }
        let Some(worker) = &files.worker else { return };
        if let Some(done) = worker.progress.try_iter().last() {
            files.completed = done;
        }
        let answer = match worker.receive.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                Err(ferritecad_types::CadError::input("Size operation stopped."))
            }
        };
        files.worker = None;
        match answer {
            Ok(Answer::Checked(checks)) => self.checks = checks,
            Ok(Answer::Loaded(table)) => {
                let changes = changes(self.draft.as_ref(), &table);
                files.panel = Some(Panel::Import(table, changes));
            }
            Ok(Answer::Saved(path)) => self.message = format!("Saved {}", path.display()),
            Ok(Answer::Reviewed(plan)) => {
                if let Some(Panel::Setup(setup)) = files.panel.take() {
                    files.panel = Some(Panel::Review(setup, plan));
                }
            }
            Ok(Answer::Finished(report)) => {
                if let Some(Panel::Setup(Setup {
                    folder: Some(folder),
                    ..
                })) = files.panel.take()
                {
                    files.panel = Some(Panel::Finished(folder, report));
                }
            }
            Err(e) => {
                self.message = if e.kind() == ferritecad_types::ErrorKind::Cancellation {
                    "Cancelled. Completed files remain in the folder.".into()
                } else if let ferritecad_types::CadError::Io { source, .. } = e {
                    format!("Could not access the selected file or folder: {source}")
                } else if let ferritecad_types::CadError::Input { message, .. } = e {
                    message.to_string()
                } else {
                    e.to_string()
                }
            }
        }
    }
}

impl Files {
    pub(super) fn draw(
        &mut self,
        ui: &mut Ui,
        source: &Source,
        tab: u64,
        message: &mut String,
    ) -> Option<Request> {
        if self.busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                if let Some(name) = self.exporting.get(self.completed) {
                    ui.label(format!(
                        "Exporting {} of {} · {name}",
                        self.completed + 1,
                        self.exporting.len()
                    ));
                } else if self.checking {
                    ui.label("Checking sizes…");
                } else {
                    ui.label("Working on size files…");
                }
                if self
                    .worker
                    .as_ref()
                    .is_some_and(|w| w.cancel.is_cancelled())
                {
                    ui.label("Cancelling…");
                } else if ui
                    .button(if self.checking {
                        "Cancel check"
                    } else {
                        "Cancel"
                    })
                    .clicked()
                {
                    if let Some(worker) = &self.worker {
                        worker.cancel.cancel();
                    } else {
                        self.pending = None;
                        *message = if self.checking {
                            "Check cancelled."
                        } else {
                            "Cancelled."
                        }
                        .into();
                    }
                }
            });
            return None;
        }
        let panel = self.panel.take()?;
        let mut request = None;
        self.panel = match panel {
            Panel::Import(mut table, changes) => {
                ui.heading("Review CSV");
                egui::ScrollArea::vertical()
                    .id_salt("csv changes")
                    .max_height(200.)
                    .show(ui, |ui| {
                        for (label, names) in &changes {
                            ui.horizontal_wrapped(|ui| {
                                ui.strong(label);
                                ui.label(names);
                            });
                        }
                    });
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!(
                        "{} · Active after import",
                        super::size_count(table.rows.len())
                    ));
                    egui::ComboBox::from_id_salt("CSV active size")
                        .selected_text(&table.active)
                        .show_ui(ui, |ui| {
                            for row in &table.rows {
                                ui.selectable_value(&mut table.active, row.name.clone(), &row.name);
                            }
                        });
                });
                let (apply, cancel) = buttons(ui, "Apply CSV", "Cancel");
                if apply {
                    request = Some(Request {
                        expected: source.version,
                        field: Field::Sizes,
                        change: EditChange::SetSizes(Box::new(table)),
                    });
                    None
                } else if cancel {
                    None
                } else {
                    Some(Panel::Import(table, changes))
                }
            }
            Panel::ReplaceCsv(path) => {
                ui.label(format!("Replace {}?", path.display()));
                let (replace, cancel) = buttons(ui, "Replace CSV", "Cancel");
                if replace {
                    self.start(Task::Save(path, self.semicolon, Existing::Replace));
                    None
                } else if cancel {
                    None
                } else {
                    Some(Panel::ReplaceCsv(path))
                }
            }
            Panel::Setup(mut setup) => {
                let table = source.sizes.as_ref()?;
                ui.heading("Export sizes");
                ui.horizontal_wrapped(|ui| {
                    for (format, label) in [
                        (Format::Stl, "STL"),
                        (Format::ThreeMf, "3MF"),
                        (Format::Step, "STEP"),
                        (Format::Pdf, "Drawing PDF"),
                    ] {
                        ui.selectable_value(&mut setup.format, format, label);
                    }
                    ui.separator();
                    if ui.button("All").clicked() {
                        setup.rows.fill(true);
                    }
                    if ui.button("None").clicked() {
                        setup.rows.fill(false);
                    }
                });
                egui::ScrollArea::vertical()
                    .id_salt("export sizes")
                    .max_height(200.)
                    .show(ui, |ui| {
                        for (row, chosen) in table.rows.iter().zip(&mut setup.rows) {
                            ui.checkbox(chosen, &row.name);
                        }
                    });
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Choose folder…").clicked() {
                        self.picker = Some(Picker {
                            action: Action::SizeFolder,
                            version: source.version,
                            tab,
                        });
                    }
                    if let Some(folder) = &setup.folder {
                        ui.label(folder.display().to_string());
                    }
                });
                let cancel = ui
                    .horizontal(|ui| {
                        let count = setup.rows.iter().filter(|&&s| s).count();
                        if ui
                            .add_enabled(
                                count > 0 && setup.folder.is_some(),
                                egui::Button::new("Review files"),
                            )
                            .clicked()
                            && let Some(folder) = &setup.folder
                        {
                            message.clear();
                            let names = table
                                .rows
                                .iter()
                                .zip(&setup.rows)
                                .filter(|(_, yes)| **yes)
                                .map(|(r, _)| r.name.clone())
                                .collect();
                            self.start(Task::Plan(folder.clone(), setup.format, names));
                        }
                        let cancel = ui.button("Cancel").clicked();
                        ui.weak(format!("{count} selected"));
                        cancel
                    })
                    .inner;
                (!cancel).then_some(Panel::Setup(setup))
            }
            Panel::Review(setup, plan) => {
                ui.heading("Review files");
                if let Some(folder) = &setup.folder {
                    ui.label(folder.display().to_string());
                }
                let existing = plan.outputs().iter().filter(|o| o.exists).count();
                egui::ScrollArea::vertical()
                    .id_salt("size output names")
                    .max_height(210.)
                    .show(ui, |ui| {
                        for file in plan.outputs() {
                            let name = file.path.file_name().unwrap_or_default().to_string_lossy();
                            if file.exists {
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    format!("Replace · {name}"),
                                );
                            } else {
                                ui.label(format!("New · {name}"));
                            }
                        }
                    });
                if existing > 0 {
                    let noun = if existing == 1 { "file" } else { "files" };
                    ui.label(format!(
                        "Replace {existing} existing {noun} and export the selected sizes?"
                    ));
                }
                let (write, back) = buttons(
                    ui,
                    if existing > 0 {
                        "Replace and export"
                    } else {
                        "Export files"
                    },
                    "Back",
                );
                if write {
                    self.start(Task::Export(plan));
                    Some(Panel::Setup(setup))
                } else if back {
                    Some(Panel::Setup(setup))
                } else {
                    Some(Panel::Review(setup, plan))
                }
            }
            Panel::Finished(folder, report) => {
                let state = if report.cancelled {
                    "Export cancelled"
                } else {
                    "Export finished"
                };
                ui.heading(format!(
                    "{state} · {} saved · {} failed",
                    report.files.len(),
                    report.failures.len()
                ));
                ui.label(folder.display().to_string());
                egui::ScrollArea::vertical()
                    .id_salt("size failures")
                    .max_height(200.)
                    .show(ui, |ui| {
                        for (name, reason) in &report.failures {
                            ui.colored_label(
                                ui.visuals().error_fg_color,
                                format!("{name} · {reason}"),
                            );
                        }
                    });
                let (show, done) = buttons(ui, "Show folder", "Done");
                if show && let Err(e) = crate::exports::open_in_default_app(&folder) {
                    *message = format!("Could not show the folder: {e}");
                }
                (!done).then_some(Panel::Finished(folder, report))
            }
        };
        if self.pending.is_some() {
            ui.ctx().request_repaint();
        }
        request
    }
}

fn buttons(ui: &mut Ui, primary: &str, secondary: &str) -> (bool, bool) {
    ui.horizontal(|ui| (ui.button(primary).clicked(), ui.button(secondary).clicked()))
        .inner
}

// Match by name and stable column identity so sorting a sheet is not an edit to every row.
fn changes(previous: Option<&SizeTable>, next: &SizeTable) -> [(String, String); 3] {
    use std::collections::BTreeMap;
    let mut removed: BTreeMap<_, _> = previous
        .iter()
        .flat_map(|t| &t.rows)
        .map(|r| (&r.name, &r.cells))
        .collect();
    let mut added = Vec::new();
    let mut changed = Vec::new();
    let columns = previous
        .map(|t| {
            next.columns
                .iter()
                .map(|&id| t.column(id))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let different = previous.is_some_and(|t| t.columns.len() != next.columns.len())
        || columns.iter().any(Option::is_none);
    for row in &next.rows {
        match removed.remove(&row.name) {
            None => added.push(row.name.as_str()),
            Some(cells)
                if different
                    || columns
                        .iter()
                        .flatten()
                        .map(|&i| &cells[i])
                        .ne(row.cells.iter()) =>
            {
                changed.push(row.name.as_str())
            }
            _ => {}
        }
    }
    let removed = removed.into_keys().map(String::as_str).collect::<Vec<_>>();
    [("New", added), ("Removed", removed), ("Changed", changed)]
        .map(|(label, names)| (format!("{label} ({})", names.len()), names.join(", ")))
}

#[test]
fn part_sizes_preview_compares_columns_by_identity_after_sorting() {
    use ferritecad_types::ObjectId;
    let mut original = SizeTable::from_csv("Size\nFirst\nLast\nRemoved", &[], None).expect("names");
    original.columns = vec![ObjectId::new(), ObjectId::new()];
    for row in &mut original.rows {
        row.cells = vec!["1".into(), "2".into()];
    }
    let mut incoming = original.clone();
    incoming.columns.reverse();
    incoming.rows.reverse();
    for row in &mut incoming.rows {
        row.cells.reverse();
    }
    incoming.rows[0].name = "Added".into();
    incoming.rows[1].cells[1] = "3".into();
    let summary = changes(Some(&original), &incoming);
    assert_eq!(
        summary.map(|(_, names)| names),
        ["Added", "Removed", "Last"]
    );
}
