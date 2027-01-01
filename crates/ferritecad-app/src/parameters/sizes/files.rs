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
        lang: ferritecad_ui::Language,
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
                    *message =
                        crate::language::tr!(lang, "Choose a filename ending in .csv.").into();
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
        let lang = ferritecad_ui::Language::from_ui(ui);
        let picker = |action| Picker {
            action,
            version: source.version,
            tab,
        };
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            if let Some(table) = &source.sizes {
                if ui
                    .button(crate::language::tr!(lang, "Export sizes…"))
                    .clicked()
                {
                    self.panel = Some(Panel::Setup(Setup {
                        format: Format::Stl,
                        rows: vec![true; table.rows.len()],
                        folder: None,
                    }));
                    message.clear();
                }
                if ui.button(crate::language::tr!(lang, "Save CSV…")).clicked() {
                    self.picker = Some(picker(Action::SaveCsv));
                }
                ui.checkbox(&mut self.semicolon, crate::language::tr!(lang, "Semicolon"))
                    .on_hover_text(crate::language::tr!(
                        lang,
                        "Save with semicolons and decimal commas"
                    ));
            }
            if ui.button(crate::language::tr!(lang, "Load CSV…")).clicked() {
                self.picker = Some(picker(Action::LoadCsv));
            }
            if let Some(table) = &source.sizes {
                let hover = match lang {
                    ferritecad_ui::Language::English => format!(
                        "Keep size ‘{}’ and remove the table. Undo restores it.",
                        table.active
                    ),
                    ferritecad_ui::Language::Russian => format!(
                        "Оставить размер «{}» и удалить таблицу. «Отменить» вернёт её.",
                        table.active
                    ),
                };
                if ui
                    .button(crate::language::tr!(lang, "Remove table"))
                    .on_hover_text(hover)
                    .clicked()
                {
                    remove = Some(Request {
                        expected: source.version,
                        field: Field::Sizes,
                        change: EditChange::RemoveSizes { object: table.id },
                    });
                }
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
        let lang = ferritecad_ui::Language::of(ctx);
        let answer = match worker.receive.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Err(ferritecad_types::CadError::input(
                crate::language::tr!(lang, "Size operation stopped."),
            )),
        };
        files.worker = None;
        match answer {
            Ok(Answer::Checked(checks)) => self.checks = checks,
            Ok(Answer::Loaded(table)) => {
                let changes = changes(self.draft.as_ref(), &table, lang);
                files.panel = Some(Panel::Import(table, changes));
            }
            Ok(Answer::Saved(path)) => {
                self.message = match lang {
                    ferritecad_ui::Language::English => format!("Saved {}", path.display()),
                    ferritecad_ui::Language::Russian => format!("Сохранено: {}", path.display()),
                };
            }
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
                    ferritecad_ui::Text::new(
                        "Cancelled. Completed files remain in the folder.",
                        "Отменено. Уже записанные файлы остались в папке.",
                    )
                    .get(lang)
                    .into()
                } else if let ferritecad_types::CadError::Io { source, .. } = e {
                    match lang {
                        ferritecad_ui::Language::English => {
                            format!("Could not access the selected file or folder: {source}")
                        }
                        ferritecad_ui::Language::Russian => {
                            format!("Нет доступа к выбранному файлу или папке: {source}")
                        }
                    }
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
        let lang = ferritecad_ui::Language::from_ui(ui);
        if self.busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                if let Some(name) = self.exporting.get(self.completed) {
                    let text = match lang {
                        ferritecad_ui::Language::English => format!(
                            "Exporting {} of {} · {name}",
                            self.completed + 1,
                            self.exporting.len()
                        ),
                        ferritecad_ui::Language::Russian => format!(
                            "Экспорт {} из {} · {name}",
                            self.completed + 1,
                            self.exporting.len()
                        ),
                    };
                    ui.label(text);
                } else if self.checking {
                    ui.label(crate::language::tr!(lang, "Checking sizes…"));
                } else {
                    ui.label(crate::language::tr!(lang, "Working on size files…"));
                }
                if self
                    .worker
                    .as_ref()
                    .is_some_and(|w| w.cancel.is_cancelled())
                {
                    ui.label(crate::language::tr!(lang, "Cancelling…"));
                } else if ui
                    .button(if self.checking {
                        ferritecad_ui::Text::new("Cancel check", "Отменить проверку").get(lang)
                    } else {
                        crate::language::tr!(lang, "Cancel")
                    })
                    .clicked()
                {
                    if let Some(worker) = &self.worker {
                        worker.cancel.cancel();
                    } else {
                        self.pending = None;
                        *message = if self.checking {
                            ferritecad_ui::Text::new("Check cancelled.", "Проверка отменена.")
                                .get(lang)
                        } else {
                            ferritecad_ui::Text::new("Cancelled.", "Отменено.").get(lang)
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
                ui.heading(crate::language::tr!(lang, "Review CSV"));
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
                    let active_after =
                        ferritecad_ui::Text::new("Active after import", "Активный после импорта")
                            .get(lang);
                    ui.label(format!(
                        "{} · {active_after}",
                        super::size_count(table.rows.len(), lang)
                    ));
                    egui::ComboBox::from_id_salt("CSV active size")
                        .selected_text(&table.active)
                        .show_ui(ui, |ui| {
                            for row in &table.rows {
                                ui.selectable_value(&mut table.active, row.name.clone(), &row.name);
                            }
                        });
                });
                let (apply, cancel) = buttons(
                    ui,
                    ferritecad_ui::Text::new("Apply CSV", "Применить CSV").get(lang),
                    crate::language::tr!(lang, "Cancel"),
                );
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
                let question = match lang {
                    ferritecad_ui::Language::English => format!("Replace {}?", path.display()),
                    ferritecad_ui::Language::Russian => format!("Заменить {}?", path.display()),
                };
                ui.label(question);
                let (replace, cancel) = buttons(
                    ui,
                    ferritecad_ui::Text::new("Replace CSV", "Заменить CSV").get(lang),
                    crate::language::tr!(lang, "Cancel"),
                );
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
                ui.heading(crate::language::tr!(lang, "Export sizes"));
                ui.horizontal_wrapped(|ui| {
                    for (format, label) in [
                        (Format::Stl, "STL"),
                        (Format::ThreeMf, "3MF"),
                        (Format::Step, "STEP"),
                        (
                            Format::Pdf,
                            ferritecad_ui::Text::new("Drawing PDF", "Чертёж PDF").get(lang),
                        ),
                    ] {
                        ui.selectable_value(&mut setup.format, format, label);
                    }
                    ui.separator();
                    if ui.button(crate::language::tr!(lang, "All")).clicked() {
                        setup.rows.fill(true);
                    }
                    if ui.button(crate::language::tr!(lang, "None")).clicked() {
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
                    if ui
                        .button(crate::language::tr!(lang, "Choose folder…"))
                        .clicked()
                    {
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
                                egui::Button::new(crate::language::tr!(lang, "Review files")),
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
                        let cancel = ui.button(crate::language::tr!(lang, "Cancel")).clicked();
                        ui.weak(match lang {
                            ferritecad_ui::Language::English => format!("{count} selected"),
                            ferritecad_ui::Language::Russian => format!("Выбрано: {count}"),
                        });
                        cancel
                    })
                    .inner;
                (!cancel).then_some(Panel::Setup(setup))
            }
            Panel::Review(setup, plan) => {
                ui.heading(crate::language::tr!(lang, "Review files"));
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
                                let prefix =
                                    ferritecad_ui::Text::new("Replace", "Заменить").get(lang);
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    format!("{prefix} · {name}"),
                                );
                            } else {
                                let prefix = crate::language::tr!(lang, "New");
                                ui.label(format!("{prefix} · {name}"));
                            }
                        }
                    });
                if existing > 0 {
                    let text = match lang {
                        ferritecad_ui::Language::English => {
                            let noun = if existing == 1 { "file" } else { "files" };
                            format!(
                                "Replace {existing} existing {noun} and export the selected sizes?"
                            )
                        }
                        ferritecad_ui::Language::Russian => {
                            let noun = match ferritecad_ui::plural_ru(existing as u64) {
                                ferritecad_ui::PluralRu::One => "существующий файл",
                                ferritecad_ui::PluralRu::Few => "существующих файла",
                                ferritecad_ui::PluralRu::Many => "существующих файлов",
                            };
                            format!(
                                "Заменить {existing} {noun} и экспортировать выбранные размеры?"
                            )
                        }
                    };
                    ui.label(text);
                }
                let (write, back) = buttons(
                    ui,
                    if existing > 0 {
                        ferritecad_ui::Text::new("Replace and export", "Заменить и экспортировать")
                            .get(lang)
                    } else {
                        ferritecad_ui::Text::new("Export files", "Экспортировать файлы").get(lang)
                    },
                    ferritecad_ui::Text::new("Back", "Назад").get(lang),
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
                    crate::language::tr!(lang, "Export cancelled")
                } else {
                    ferritecad_ui::Text::new("Export finished", "Экспорт завершён").get(lang)
                };
                let heading = match lang {
                    ferritecad_ui::Language::English => format!(
                        "{state} · {} saved · {} failed",
                        report.files.len(),
                        report.failures.len()
                    ),
                    ferritecad_ui::Language::Russian => format!(
                        "{state} · сохранено: {} · ошибок: {}",
                        report.files.len(),
                        report.failures.len()
                    ),
                };
                ui.heading(heading);
                ui.label(folder.display().to_string());
                egui::ScrollArea::vertical()
                    .id_salt("size failures")
                    .max_height(200.)
                    .show(ui, |ui| {
                        for (name, reason) in &report.failures {
                            ui.colored_label(
                                ui.visuals().error_fg_color,
                                format!(
                                    "{name} · {}",
                                    crate::language::messages::diagnostic(lang, reason)
                                ),
                            );
                        }
                    });
                let (show, done) = buttons(
                    ui,
                    ferritecad_ui::Text::new("Show folder", "Открыть папку").get(lang),
                    ferritecad_ui::Text::new("Done", "Готово").get(lang),
                );
                if show && let Err(e) = crate::exports::open_in_default_app(&folder) {
                    *message = match lang {
                        ferritecad_ui::Language::English => {
                            format!("Could not show the folder: {e}")
                        }
                        ferritecad_ui::Language::Russian => {
                            "Не удалось открыть папку. Проверьте путь и права доступа.".into()
                        }
                    };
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
fn changes(
    previous: Option<&SizeTable>,
    next: &SizeTable,
    lang: ferritecad_ui::Language,
) -> [(String, String); 3] {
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
    [
        (ferritecad_ui::Text::new("New", "Новые").get(lang), added),
        (
            ferritecad_ui::Text::new("Removed", "Удалённые").get(lang),
            removed,
        ),
        (
            ferritecad_ui::Text::new("Changed", "Изменённые").get(lang),
            changed,
        ),
    ]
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
    let summary = changes(Some(&original), &incoming, ferritecad_ui::Language::English);
    assert_eq!(
        summary.map(|(_, names)| names),
        ["Added", "Removed", "Last"]
    );
}
