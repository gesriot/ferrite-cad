// SPDX-License-Identifier: MIT
//! A tab owns its supplier reading until Apply. The file chooser never opens a document.
mod continuation;
pub(crate) use continuation::{Next, Resume};
pub(crate) mod repair;
mod tree;
mod worker;

use crate::{
    operation::{Action, Panel, message},
    sessions::{Outcome, Sessions},
    sketch::Preview,
};
use ferritecad_document::{DocumentVersion, EditChange};
use ferritecad_jobs::{EditRequest, PartEdits};
use ferritecad_types::{CadError, ObjectId, Result};
use std::path::PathBuf;
use worker::{Job, Reading};

#[derive(Debug, Default)]
pub(crate) struct Editor {
    pub(crate) tree: tree::Tree,
    picked: Option<continuation::Picked>,
    form: Option<Box<Form>>,
    pub(crate) pending: Option<EditRequest>,
    pub(crate) can_apply: bool,
    source: PathBuf,
}

#[derive(Debug, Clone, Copy)]
enum Operation {
    Import,
    Convert(ObjectId),
    Replace(ObjectId),
    One,
}

#[derive(Debug)]
struct Form {
    operation: Operation,
    resume: Option<Resume>,
    version: Option<DocumentVersion>,
    new_tab: bool,
    file: String,
    browse: bool,
    convert: bool,
    start: bool,
    job: Option<Job<Reading>>,
    opening: Option<Job<crate::creates::Candidate>>,
    reading: Option<Reading>,
    problem: Option<String>,
}

impl Form {
    fn new(operation: Operation, version: Option<DocumentVersion>) -> Self {
        Self {
            operation,
            resume: None,
            version,
            new_tab: version.is_none(),
            file: String::new(),
            browse: false,
            convert: false,
            start: matches!(operation, Operation::Convert(_)),
            job: None,
            opening: None,
            reading: None,
            problem: None,
        }
    }

    fn forget(&mut self) {
        self.problem = None;
        self.reading = None;
        self.job = None;
    }

    fn fields(&mut self, ui: &mut egui::Ui) {
        let lang = ferritecad_ui::Language::from_ui(ui);
        if let Some(Resume::Part { label, next, .. }) = &self.resume {
            let trimmed = label.trim_end_matches('…');
            let intro = match lang {
                ferritecad_ui::Language::English => {
                    format!("Make a body from this STEP part to continue with {trimmed}.")
                }
                ferritecad_ui::Language::Russian => {
                    format!("Создайте тело из детали STEP, чтобы продолжить «{trimmed}».")
                }
            };
            ui.label(intro);
            ui.label(match next {
                Next::Hole => ferritecad_ui::Text::new(
                    "Apply, place hole centres on the selected face, then finish the sketch.",
                    "Нажмите «Применить», поставьте центры отверстий на грани и завершите эскиз.",
                )
                .get(lang),
                Next::Profile(_) => ferritecad_ui::Text::new(
                    "Apply, draw the profile on the selected face, then finish the sketch.",
                    "Нажмите «Применить», нарисуйте профиль на грани и завершите эскиз.",
                )
                .get(lang),
                _ => crate::language::tr!(
                    lang,
                    "Apply to keep the selected face. Cancel leaves the part unchanged."
                ),
            });
        }
        if self.opening.is_some() {
            ui.spinner();
            ui.label(crate::language::tr!(lang, "Preparing the new tab…"));
            return;
        }
        if let Some(job) = &self.job {
            let progress = job.fraction();
            if matches!(self.operation, Operation::Import | Operation::Replace(_))
                && job.started.elapsed() >= std::time::Duration::from_secs(2)
            {
                let name = std::path::Path::new(&self.file)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&self.file);
                if progress == 0. {
                    let text = match lang {
                        ferritecad_ui::Language::English => format!("Waiting to read {name}…"),
                        ferritecad_ui::Language::Russian => format!("Ожидание чтения {name}…"),
                    };
                    ui.label(text).on_hover_text(&self.file);
                    ui.label(crate::language::tr!(
                        lang,
                        "Check for a system prompt asking for permission to access the file or folder."
                    ));
                } else {
                    let text = match lang {
                        ferritecad_ui::Language::English => {
                            format!("Processing STEP geometry from {name}…")
                        }
                        ferritecad_ui::Language::Russian => {
                            format!("Обработка геометрии STEP из {name}…")
                        }
                    };
                    ui.label(text);
                }
            } else {
                ui.label(crate::language::tr!(lang, "Reading STEP…"));
            }
            ui.add(egui::ProgressBar::new(progress).animate(true));
            return;
        }
        let importing = matches!(self.operation, Operation::Import);
        if importing || matches!(self.operation, Operation::Replace(_)) {
            if importing && self.version.is_some() {
                ui.horizontal_wrapped(|ui| {
                    ui.radio_value(
                        &mut self.new_tab,
                        false,
                        crate::language::tr!(lang, "Current model"),
                    );
                    ui.radio_value(
                        &mut self.new_tab,
                        true,
                        crate::language::tr!(lang, "New tab"),
                    );
                });
            } else if importing {
                ui.label(crate::language::tr!(lang, "New tab"));
            }
            ui.label(crate::language::tr!(lang, "STEP file"));
            if ui
                .add(
                    egui::TextEdit::singleline(&mut self.file)
                        .hint_text(crate::language::tr!(lang, "Path to .step or .stp"))
                        .desired_width(f32::INFINITY),
                )
                .changed()
            {
                self.forget();
            }
            if importing
                && ui
                    .checkbox(
                        &mut self.convert,
                        crate::language::tr!(lang, "Make all usable parts into Bodies"),
                    )
                    .changed()
            {
                self.forget();
            }
            ui.horizontal_wrapped(|ui| {
                self.browse = ui.button(crate::language::tr!(lang, "Browse…")).clicked();
                if ui
                    .add_enabled(
                        !self.file.trim().is_empty(),
                        egui::Button::new(crate::language::tr!(lang, "Read file")),
                    )
                    .clicked()
                {
                    self.forget();
                    self.start = true;
                }
            });
        }
        if let Some(reading) = &mut self.reading {
            reading.details(ui);
        }
    }
}

impl Editor {
    pub(crate) fn repair(&mut self) -> Option<(DocumentVersion, &mut repair::Review)> {
        let f = self.form.as_mut()?;
        let review = &mut f.reading.as_mut()?.repair;
        review.picture.as_ref()?;
        Some((f.version?, review))
    }

    pub(crate) fn picker(&mut self) -> Option<&mut crate::edge_selection::Picker> {
        self.repair()?.1.picker.as_mut()
    }

    pub(crate) fn active(&self) -> bool {
        self.form.is_some()
    }

    pub(crate) fn chosen(&mut self, path: PathBuf, lang: ferritecad_ui::Language) {
        if let Some(f) = &mut self.form {
            f.forget();
            if let Some(s) = path.to_str() {
                f.file = s.into();
                f.start = true;
            } else {
                f.problem =
                    Some(crate::language::tr!(lang, "Choose a file with a UTF-8 path.").into());
            }
        }
    }

    pub(crate) fn inspect(&mut self, sessions: &Sessions, ctx: &egui::Context) {
        let Some(f) = &mut self.form else { return };
        if let Some(snapshot) = sessions
            .export_source()
            .filter(|s| Some(s.version()) == f.version)
        {
            self.source = snapshot.path().to_owned();
        }
        if f.start {
            f.start = false;
            match worker::read(sessions, f) {
                Ok(job) => f.job = Some(job),
                Err(e) => f.problem = Some(e.to_string()),
            }
        }
        if let Some(job) = &f.job
            && let Some(result) = job.poll(ctx)
        {
            f.job = None;
            match result {
                Ok(r) => f.reading = Some(r),
                Err(e) => f.problem = Some(e.to_string()),
            }
        }
    }

    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        outcome: Outcome<&str>,
        preview: &mut Preview,
    ) {
        let Some(f) = &mut self.form else { return };
        let lang = ferritecad_ui::Language::from_ui(ui);
        let title = match f.operation {
            Operation::Import => crate::language::tr!(lang, "Import STEP"),
            Operation::Convert(_) => crate::language::tr!(lang, "Make all bodies"),
            Operation::One => crate::language::tr!(lang, "Make body"),
            Operation::Replace(_) => crate::language::tr!(lang, "Replace source"),
        };
        let panel = Panel::fields(ui, title, running, |ui| f.fields(ui));
        let ready = f.reading.as_ref().filter(|r| r.ready());
        let enabled = ready.is_some() && f.opening.is_none();
        if !f.new_tab
            && let Some(version) = f.version
        {
            let changes = ready
                .map(Reading::changes)
                .transpose()
                .map(Option::unwrap_or_default);
            let action = panel.finish(
                ui,
                preview,
                version,
                &changes,
                enabled && self.can_apply,
                |ui| {
                    message(ui, f.problem.as_deref(), Some(&outcome));
                },
            );
            match action {
                Action::Cancel => self.form = None,
                Action::Apply => {
                    self.pending = Some(EditRequest {
                        source: self.source.clone(),
                        destination: PathBuf::new(),
                        expected: version,
                        changes: changes.expect("only complete edits can be applied"),
                    })
                }
                Action::None => {}
            }
        } else {
            message(ui, f.problem.as_deref(), None::<&Outcome<&str>>);
            let mut cancel = false;
            ui.add_enabled_ui(!running, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            enabled,
                            egui::Button::new(crate::language::tr!(lang, "Apply")),
                        )
                        .clicked()
                        && let Some(reading) = f.reading.take()
                    {
                        f.opening = Some(worker::open(reading.batch.changes));
                    }
                    cancel = ui.button(crate::language::tr!(lang, "Cancel")).clicked()
                        || ui
                            .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
                });
            });
            if cancel {
                self.form = None;
            }
        }
    }
}

impl crate::App {
    /// Dispatch only after the frame. Native file panels run a nested event loop.
    pub(crate) fn step_frame(&mut self) {
        let can_open = self.can_leave_tab() && !self.tabs.closing_form() && !self.tabs.quitting();
        let Some(f) = &mut self.creates.sketch.step.form else {
            return;
        };
        if std::mem::take(&mut f.browse) {
            self.ask_file(crate::dialogs::Task::Step, std::path::Path::new(""), None);
            self.input.request_redraw();
            return;
        }
        if f.start {
            self.input.request_redraw();
        }
        if !can_open {
            return;
        }
        let Some(job) = &f.opening else { return };
        let Some(live) = &self.live else { return };
        let Some(result) = job.poll(&live.egui) else {
            return;
        };
        f.opening = None;
        let result = result.and_then(|candidate| {
            self.tabs
                .room()
                .map_err(|why| CadError::input(why.to_string()))?;
            let crate::creates::Candidate { scene, session } = candidate;
            let path = session.current().path().to_owned();
            self.creates.sketch.dismiss();
            self.show(
                &path,
                Ok(scene),
                crate::sessions::Bind::Open(Box::new(session)),
            )?;
            self.loads.document_replaced();
            Ok(())
        });
        if let Err(error) = result {
            if let Some(f) = &mut self.creates.sketch.step.form {
                f.problem = Some(error.to_string());
            } else {
                self.sessions.status = crate::language::messages::localized(&error);
            }
        }
        self.input.request_redraw();
    }
}

#[cfg(test)]
mod tests;
