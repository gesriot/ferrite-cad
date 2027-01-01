// SPDX-License-Identifier: MIT
//! A sheet is calculated once, off the event loop. The file chooser carries
//! that sheet and its source together, even across a replace question.
mod preview;
mod tab;
use super::*;
use crate::{App, AppEvent, SceneItem, dialogs};
use ferritecad_jobs::drawing::{self, Drawing, Options, Paper, View};
use ferritecad_types::{CadError, ObjectId};
use std::time::Duration;
pub(crate) use tab::{Editor, SheetView};
use winit::event_loop::EventLoopProxy;

#[derive(Clone, Debug)]
struct Source {
    document: PathBuf,
    alias: PathBuf,
    lease: Option<Arc<Snapshot>>,
}
#[derive(Clone, Debug)]
pub(crate) struct Intent {
    source: Source,
    sheet: Output,
}
#[derive(Clone, Debug)]
enum Output {
    Quick(Arc<Drawing>),
    Saved(Arc<drawing::Page>, usize, &'static str),
}
impl Intent {
    pub(crate) fn extension(&self) -> &'static str {
        match self.sheet {
            Output::Quick(_) => "svg",
            Output::Saved(_, _, extension) => extension,
        }
    }
}
struct Work {
    started: std::time::Instant,
    cancel: CancelToken,
    worker: JoinHandle<Result<(Drawing, egui::ColorImage)>>,
}
impl Drop for Form {
    fn drop(&mut self) {
        if let Some(work) = self.work.take() {
            work.cancel.cancel();
            let _ = work.worker.join();
        }
    }
}

pub(crate) struct Form {
    source: Source,
    bodies: Vec<(ObjectId, String)>,
    options: Options,
    scale: String,
    fixed_size: bool,
    fixed_scale: bool,
    work: Option<Work>,
    ready: Option<(Arc<Drawing>, egui::TextureHandle)>,
    message: crate::language::Localized,
    save: bool,
    create: bool,
    allow_sheet: bool,
    close: bool,
}

pub(crate) fn drawing_error(error: &CadError) -> crate::language::Localized {
    let ru = match error {
        CadError::Unsupported { message }
            if message
                == "A drawing of an assembly is not available yet. Choose the bodies to draw." =>
        {
            "Чертёж всей сборки пока недоступен. Выберите тела для чертежа."
        }
        _ => "Не удалось построить чертёж. Проверьте выбранные тела и виды.",
    };
    crate::language::Localized::pair(error.to_string(), ru)
}

impl Form {
    fn new(source: Source, bodies: Vec<(ObjectId, String)>) -> Self {
        Self {
            source,
            bodies,
            options: Options::default(),
            scale: "1:1".into(),
            fixed_size: false,
            fixed_scale: false,
            work: None,
            ready: None,
            message: Default::default(),
            save: false,
            create: false,
            allow_sheet: false,
            close: false,
        }
    }

    fn start(&mut self) {
        self.invalidate();
        if self.work.is_some() {
            return;
        }
        let scale = match drawing::scale(&self.scale) {
            Ok(scale) => scale,
            Err(error) => {
                self.message = crate::language::Localized::pair(
                    error.to_string(),
                    "Укажите положительный масштаб, например 1:2.",
                );
                return;
            }
        };
        if self.options.views.is_empty() {
            self.message = crate::language::text!("Choose at least one view.").into();
            return;
        }
        self.options.scale = scale;
        let options = self.options.clone();
        let source = self.source.clone();
        let context = OperationContext::default();
        self.work = Some(Work {
            started: std::time::Instant::now(),
            cancel: context.cancel().clone(),
            worker: std::thread::spawn(move || {
                let sheet =
                    drawing::prepare(&source.document, &options, OcctKernel::new, &context)?;
                let image = preview::image(&sheet, &context)?;
                Ok((sheet, image))
            }),
        });
    }

    fn invalidate(&mut self) {
        self.ready = None;
        self.save = false;
        self.message.clear();
        if let Some(work) = &self.work {
            work.cancel.cancel();
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(work) = &self.work else {
            return;
        };
        if !work.worker.is_finished() {
            ctx.request_repaint_after(Duration::from_millis(40));
            return;
        }
        let Some(work) = self.work.take() else {
            return;
        };
        let result = work.worker.join();
        if work.cancel.is_cancelled() {
            return;
        }
        match result {
            Ok(Ok((sheet, image))) => {
                self.ready = Some((
                    Arc::new(sheet),
                    ctx.load_texture("drawing", image, egui::TextureOptions::LINEAR),
                ));
            }
            Ok(Err(error)) => self.message = drawing_error(&error),
            Err(_) => {
                self.message = crate::language::text!("Could not calculate the drawing.").into()
            }
        }
    }

    fn controls(&mut self, ui: &mut egui::Ui) {
        let lang = ferritecad_ui::Language::from_ui(ui);
        let before = self.options.clone();
        ui.strong(crate::language::tr!(lang, "Bodies and STEP imports"));
        let selected = &mut self.options.bodies;
        let selection = if selected.is_empty() {
            crate::language::tr!(lang, "All").to_owned()
        } else {
            match lang {
                ferritecad_ui::Language::English => format!("{} selected", selected.len()),
                ferritecad_ui::Language::Russian => format!("Выбрано: {}", selected.len()),
            }
        };
        ui.add_enabled_ui(!self.bodies.is_empty(), |ui| {
            egui::ComboBox::from_id_salt("drawing bodies")
                .selected_text(selection)
                .width(180.)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(selected.is_empty(), crate::language::tr!(lang, "All"))
                        .clicked()
                    {
                        selected.clear();
                    }
                    for (id, name) in &self.bodies {
                        let mut checked = selected.contains(id);
                        if ui.checkbox(&mut checked, name).changed() {
                            if checked {
                                selected.insert(*id);
                            } else {
                                selected.remove(id);
                            }
                        }
                    }
                });
        });
        ui.separator();
        ui.strong(crate::language::tr!(lang, "Views"));
        for (view, name) in [
            (View::Front, crate::language::tr!(lang, "Front")),
            (View::Top, crate::language::tr!(lang, "Top")),
            (View::Right, crate::language::tr!(lang, "Right")),
            (
                View::Isometric,
                ferritecad_ui::Text::new("Isometric", "Изометрия").get(lang),
            ),
        ] {
            let mut selected = self.options.views.contains(&view);
            if ui.checkbox(&mut selected, name).changed() {
                if selected {
                    self.options.views.insert(view);
                } else {
                    self.options.views.remove(&view);
                }
            }
        }
        ui.separator();
        ui.strong(crate::language::tr!(lang, "Sheet"));
        ui.horizontal(|ui| {
            for (paper, title) in [(Paper::A4, "A4"), (Paper::A3, "A3"), (Paper::A2, "A2")] {
                if ui
                    .selectable_value(&mut self.options.paper, paper, title)
                    .clicked()
                {
                    self.fixed_size = true;
                }
            }
        });
        let changed = ui
            .horizontal(|ui| {
                ui.label(crate::language::tr!(lang, "Scale"));
                ui.add(ferritecad_ui::number(
                    egui::TextEdit::singleline(&mut self.scale)
                        .desired_width(95.)
                        .hint_text("1:2"),
                ))
                .changed()
            })
            .inner;
        ui.checkbox(
            &mut self.options.hidden,
            crate::language::tr!(lang, "Hidden edges"),
        );
        ui.checkbox(
            &mut self.options.smooth,
            crate::language::tr!(lang, "Tangent edges"),
        );
        if changed {
            self.fixed_scale = true;
        }
        if changed || self.options != before {
            self.invalidate();
        }
        ui.add_space(8.);
        if let Some(work) = &self.work {
            ui.label(
                crate::elapsed_line(
                    ui.ctx(),
                    crate::language::tr!(lang, "Calculating drawing…"),
                    work.started,
                )
                .as_ref(),
            );
            if ui
                .add_enabled(
                    !work.cancel.is_cancelled(),
                    egui::Button::new(crate::language::tr!(lang, "Stop calculation")),
                )
                .clicked()
            {
                work.cancel.cancel();
            }
        } else if ui.button(crate::language::tr!(lang, "Preview")).clicked() {
            self.start();
            ui.ctx().request_repaint();
        }
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context) {
        self.poll(ctx);
        let lang = ferritecad_ui::Language::of(ctx);
        let width = (ctx.content_rect().width() - 60.).clamp(470., 880.);
        let modal = egui::Modal::new(egui::Id::new("drawing-sheet")).show(ctx, |ui| {
            ui.set_width(width);
            ui.heading(crate::language::tr!(lang, "Drawing views"));
            ui.separator();
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(192.);
                    self.controls(ui);
                });
                let size = egui::vec2(width - 210., (width - 210.) / std::f32::consts::SQRT_2);
                let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(rect, 0., egui::Color32::WHITE);
                if let Some((sheet, texture)) = &self.ready {
                    preview::paint(painter, rect, sheet, texture);
                } else {
                    let text = match &self.work {
                        Some(w) if w.cancel.is_cancelled() => crate::language::tr!(lang, "Stopping…"),
                        Some(_) => crate::language::tr!(lang, "Calculating drawing…"),
                        None => crate::language::tr!(lang, "Choose Preview to see the sheet."),
                    };
                    painter.text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        text,
                        egui::FontId::proportional(14.),
                        egui::Color32::DARK_GRAY,
                    );
                }
            });
            ui.separator();
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        self.ready.is_some(),
                        egui::Button::new(
                            ferritecad_ui::Text::new("Save SVG…", "Сохранить SVG…").get(lang),
                        ),
                    )
                    .clicked()
                {
                    self.save = true;
                }
                if self.allow_sheet
                    && ui
                        .add_enabled(
                            self.work.is_none()
                                && !self.options.views.is_empty()
                                && self
                                    .ready
                                    .as_ref()
                                    .is_none_or(|(s, _)| s.omissions.is_empty()),
                            egui::Button::new(
                                ferritecad_ui::Text::new("Create sheet", "Создать лист").get(lang),
                            ),
                        )
                        .on_hover_text(crate::language::tr!(
                            lang,
                            "Fit the saved sheet automatically unless you select paper or enter a scale. Preview shows the quick SVG."
                        ))
                        .clicked()
                {
                    match drawing::scale(&self.scale) {
                        Ok(scale) => {
                            self.options.scale = scale;
                            self.create = true;
                        }
                        Err(e) => self.message = drawing_error(&e),
                    }
                }
                if ui.button(crate::language::tr!(lang, "Cancel")).clicked() {
                    self.close = true;
                }
                if let Some((sheet, _)) = &self.ready {
                    ui.label(format!(
                        "{} × {} {}   ·   {}",
                        sheet.size[0],
                        sheet.size[1],
                        ferritecad_types::Unit::Millimeter,
                        self.scale
                    ));
                    if !sheet.omissions.is_empty() {
                        let missing_text = match lang {
                            ferritecad_ui::Language::English => format!(
                                "Incomplete drawing – {} missing STEP definitions",
                                sheet.omissions.len()
                            ),
                            ferritecad_ui::Language::Russian => format!(
                                "Неполный чертёж – пропущено деталей STEP: {}",
                                sheet.omissions.len()
                            ),
                        };
                        ui.colored_label(ui.visuals().error_fg_color, missing_text)
                            .on_hover_text(
                                sheet
                                    .omissions
                                    .iter()
                                    .map(|(_, key, name)| format!("{name} ({key})"))
                                    .collect::<Vec<_>>()
                                    .join("\n"),
                            );
                    }
                } else if !self.message.is_empty() {
                    ui.colored_label(ui.visuals().error_fg_color, self.message.as_str(lang));
                }
            });
        });
        if modal.should_close() {
            self.close = true;
        }
        if self.close {
            self.invalidate();
        }
    }
}

impl App {
    pub(crate) fn begin_drawing(&mut self) {
        let Some(live) = &self.live else {
            return;
        };
        let Some(shown) = &live.scene.document else {
            return;
        };
        let lease = self.sessions.export_source();
        let source = Source {
            document: lease
                .as_ref()
                .map_or_else(|| shown.clone(), |s| s.path().to_owned()),
            alias: self.sessions.suggestion().unwrap_or_else(|| shown.clone()),
            lease,
        };
        let mut bodies = Vec::new();
        if let Some(facts) = &live.scene.edit_source {
            use ferritecad_document::ObjectPayload;
            let mut native = std::collections::HashSet::new();
            let mut imports = std::collections::HashSet::new();
            for entry in &live.scene.catalogue {
                match &entry.item {
                    SceneItem::Body(id) => {
                        native.insert(*id);
                    }
                    SceneItem::Imported(r) => {
                        imports.insert(r.source());
                    }
                }
            }
            for object in &facts.objects {
                let available = match &object.payload {
                    ObjectPayload::Body(_) => native.contains(&object.id),
                    ObjectPayload::ImportedStep(step) => imports.contains(&step.source),
                    _ => false,
                };
                if available {
                    bodies.push((object.id, facts.object_name(object.id).to_owned()));
                }
            }
        } else {
            for body in crate::stl_bodies(&live.scene) {
                bodies.push((body.id, body.label()));
            }
        }
        let mut form = Form::new(source, bodies);
        form.allow_sheet = form.source.lease.is_some()
            && !self.creates.sketch.active()
            && live
                .scene
                .edit_source
                .as_ref()
                .is_some_and(|s| s.drawing.is_none() && s.refusal.is_none());
        self.drawing = Some(form);
        self.input.request_redraw();
    }

    pub(crate) fn drawing_frame(&mut self) -> bool {
        let Some(form) = &mut self.drawing else {
            return false;
        };
        if form.create && form.allow_sheet {
            let sheet = &mut self.creates.sketch.sheet;
            sheet.create(form.options.clone());
            sheet.auto_size = !form.fixed_size;
            sheet.auto_scale = !form.fixed_scale;
            self.drawing = None;
            self.input.request_redraw();
        } else if form.close && form.work.is_none() {
            self.drawing = None;
            self.input.request_redraw();
        } else if form.save
            && let Some((sheet, _)) = &form.ready
        {
            let intent = Intent {
                sheet: Output::Quick(sheet.clone()),
                source: form.source.clone(),
            };
            let alias = intent.source.alias.with_extension("svg");
            let name = alias.file_name().map(|s| s.to_string_lossy().into_owned());
            self.drawing = None;
            self.ask_file(
                dialogs::Task::Drawing(intent),
                alias.parent().unwrap_or(Path::new(".")),
                name,
            );
            self.input.request_redraw();
        }
        true
    }

    pub(crate) fn export_sheet(&mut self) {
        let Some((page, count, extension, version)) = self.creates.sketch.sheet.export.take()
        else {
            return;
        };
        let Some(lease) = self
            .sessions
            .export_source()
            .filter(|s| s.version() == version)
        else {
            return;
        };
        let alias = self
            .sessions
            .suggestion()
            .unwrap_or_else(|| PathBuf::from("Drawing.fcad"));
        let target = alias.with_extension(extension);
        let source = Source {
            document: lease.path().to_owned(),
            alias,
            lease: Some(lease),
        };
        let name = target.file_name().map(|s| s.to_string_lossy().into_owned());
        let intent = Intent {
            source,
            sheet: Output::Saved(page, count, extension),
        };
        self.ask_file(
            dialogs::Task::Drawing(intent),
            target.parent().unwrap_or(Path::new(".")),
            name,
        );
    }

    pub(crate) fn write_drawing(&mut self, intent: Intent, path: PathBuf) {
        if intent
            .source
            .lease
            .as_ref()
            .is_some_and(|s| inside_working_copy(s, &path))
        {
            refuse_working_folder(&mut self.exports, &mut self.input, &path);
            return;
        }
        begin_export_for(
            &mut self.exports,
            &mut self.input,
            Some(intent.source.protected_path()),
            Some(path),
            SAME,
            spawner(intent.clone(), self.proxy.clone()),
        );
        if self.exports.pending.is_some() {
            self.exports.pending_drawing = Some(intent);
        }
    }

    pub(crate) fn confirm_drawing(&mut self, choice: ReplaceChoice) -> bool {
        let Some(intent) = self.exports.pending_drawing.clone() else {
            return false;
        };
        confirm_export_for(
            &mut self.exports,
            &mut self.input,
            Some(intent.source.protected_path()),
            choice,
            SAME,
            spawner(intent.clone(), self.proxy.clone()),
        );
        true
    }
}

const SAME: &str = "The drawing cannot replace the document.";

impl Source {
    fn protected_path(&self) -> &Path {
        if self.alias.exists() {
            &self.alias
        } else {
            &self.document
        }
    }
}

impl Intent {
    fn publish(
        &self,
        path: &Path,
        replace: bool,
        context: &OperationContext,
    ) -> Result<ExportStatus> {
        if path == self.source.alias || is_same_entry(self.source.protected_path(), path)? {
            return Err(CadError::input(SAME));
        }
        let (bytes, views, missing, missing_dimensions) = match &self.sheet {
            Output::Quick(sheet) => (
                sheet.publish(&self.source.document, path, existing(replace), context)?,
                sheet.views.len(),
                sheet.omissions.len(),
                0,
            ),
            Output::Saved(page, count, extension) => {
                if !path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case(extension))
                {
                    return Err(CadError::input(format!("Choose a .{extension} file.")));
                }
                (
                    page.publish(&self.source.document, path, existing(replace), context)?,
                    *count,
                    0,
                    page.dimensions.iter().filter(|a| a.label.missing).count(),
                )
            }
        };
        Ok(ExportStatus::WroteDrawing {
            destination: display(path),
            views,
            bytes,
            missing,
            missing_dimensions,
        })
    }
}

fn spawner(
    intent: Intent,
    proxy: EventLoopProxy<AppEvent>,
) -> impl FnOnce(&Path, bool, ExportGeneration, &CancelToken) -> JoinHandle<()> {
    move |path, replace, generation, cancel| {
        let path = path.to_owned();
        let context = OperationContext::default().with_cancel(cancel.clone());
        spawn_export(
            move || intent.publish(&path, replace, &context),
            move |result| {
                let _ = proxy.send_event(AppEvent::DrawingExported {
                    generation,
                    result: Box::new(result),
                });
            },
        )
    }
}

#[cfg(test)]
mod tests;
