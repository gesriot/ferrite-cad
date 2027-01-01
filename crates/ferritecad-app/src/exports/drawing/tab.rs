// SPDX-License-Identifier: MIT
//! Document sheet. All user changes take the session's ordinary edit path.
use super::{Options, View, drawing, preview};
use crate::{sessions::Sessions, sketch_facts::Source};
use egui::{Color32, Pos2, Rect, Shape, Stroke, Ui, vec2};
use ferritecad_document::{
    DimensionKind as Kind, Document, DocumentVersion, DrawingSheet, DrawingTarget, EditChange,
    SheetDimension,
};
use ferritecad_jobs::{
    EditRequest,
    drawing::{Ink, Label, Page, Pick, Sheet},
};
use ferritecad_kernel::{CancelToken, OperationContext, ProgressSink};
use ferritecad_occt::OcctKernel;
use ferritecad_types::Result;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{sync::Arc, thread::JoinHandle, time::Duration};

mod controls;
use controls::{Dialog, Placement};

type Point = [f64; 2];
type Reference = (View, DrawingTarget);

#[derive(Debug)]
struct Work {
    started: std::time::Instant,
    version: DocumentVersion,
    checking: bool,
    cancel: CancelToken,
    percent: Arc<AtomicUsize>,
    worker: JoinHandle<Result<(Sheet, Option<egui::ColorImage>)>>,
}

#[derive(Default, Debug)]
pub(crate) struct Editor {
    pub(crate) active: bool,
    pub(crate) can_edit: bool,
    pub(crate) pending: Option<EditRequest>,
    pub(super) export: Option<(Arc<Page>, usize, &'static str, DocumentVersion)>,
    initial: Option<Options>,
    pub(super) auto_size: bool,
    pub(super) auto_scale: bool,
    dialog: Option<Dialog>,
    placement: Option<Placement>,
    proposal: Option<DrawingSheet>,
    work: Option<Work>,
    version: Option<DocumentVersion>,
    ready: Option<Ready>,
    message: String,
    tool: Option<Kind>,
    picked: Vec<Reference>,
    selected: Option<usize>,
    drag: Option<(usize, Point)>,
    drag_offset: Point,
    zoom: usize,
    title: String,
    #[cfg(test)]
    pub(crate) paper: Option<Rect>,
}

pub(crate) struct SheetView {
    active: bool,
    initial: Option<Options>,
    auto_size: bool,
    auto_scale: bool,
    zoom: usize,
}

struct Ready {
    sheet: Sheet,
    page: Arc<Page>,
    image: egui::TextureHandle,
    crops: Vec<(View, Rect)>,
    changed: Vec<bool>,
}
impl std::fmt::Debug for Ready {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ready")
            .field("dimensions", &self.page.dimensions.len())
            .finish()
    }
}

impl Drop for Editor {
    fn drop(&mut self) {
        if let Some(task) = self.work.take() {
            task.cancel.cancel();
            let _ = task.worker.join();
        }
    }
}

impl Editor {
    #[cfg(test)]
    pub(crate) fn projection(&self) -> Arc<drawing::Drawing> {
        self.ready
            .as_ref()
            .expect("sheet ready")
            .sheet
            .drawing
            .clone()
    }

    pub(crate) fn create(&mut self, options: Options) {
        self.clear();
        self.active = true;
        self.initial = Some(options);
        self.auto_size = true;
        self.auto_scale = true;
    }

    /// Leaves the sheet. What the window says about the session stays.
    pub(crate) fn clear(&mut self) {
        let can_edit = self.can_edit;
        *self = Self::default();
        self.can_edit = can_edit;
    }

    /// Keep only the view choice. A hidden tab needs neither a texture
    /// nor a running composition worker.
    pub(crate) fn park(&mut self) -> SheetView {
        let view = SheetView {
            active: self.active,
            initial: self.initial.take(),
            auto_size: self.auto_size,
            auto_scale: self.auto_scale,
            zoom: self.zoom,
        };
        self.clear();
        view
    }

    pub(crate) fn restore(&mut self, view: SheetView) {
        self.active = view.active;
        self.initial = view.initial;
        self.auto_size = view.auto_size;
        self.auto_scale = view.auto_scale;
        self.zoom = view.zoom;
    }

    // Signal the worker now, even if the sheet is opened again before
    // inspect runs. Joining here would block input during projection.
    fn leave_sheet(&mut self) {
        if let Some(work) = &self.work {
            work.cancel.cancel();
        }
        self.active = false;
        self.initial = None;
        self.dialog = None;
        self.placement = None;
        self.proposal = None;
        self.picked.clear();
        self.drag = None;
    }

    pub(crate) fn tabs(&mut self, ui: &mut Ui, source: Option<&Source>, idle: bool) -> bool {
        let Some(source) = source else {
            self.clear();
            return false;
        };
        if source.drawing.is_none() && !self.active {
            return false;
        }
        let lang = ferritecad_ui::Language::from_ui(ui);
        ui.horizontal(|ui| {
            if ui
                .selectable_label(!self.active, crate::language::tr!(lang, "3D model"))
                .clicked()
            {
                self.leave_sheet();
            }
            if ui
                .add_enabled(
                    idle,
                    egui::Button::selectable(self.active, crate::language::tr!(lang, "Sheet 1")),
                )
                .clicked()
            {
                self.active = true;
                ui.ctx().request_repaint();
            }
            if self.active {
                ui.separator();
                if let Some(work) = &self.work {
                    if work.cancel.is_cancelled() {
                        ui.label(crate::language::tr!(lang, "Stopping…"));
                    } else {
                        let percent = work.percent.load(Ordering::Relaxed);
                        let status = crate::language::phrases::drawing_progress(
                            lang,
                            work.checking,
                            percent,
                        );
                        ui.label(crate::elapsed_line(ui.ctx(), &status, work.started).as_ref());
                        if ui
                            .button(crate::language::tr!(lang, "Stop calculation"))
                            .clicked()
                        {
                            self.leave_sheet();
                            ui.ctx().request_repaint();
                        }
                    }
                } else {
                    ui.label(crate::language::tr!(lang, "Drawing"));
                }
            }
        });
        self.active
    }

    pub(crate) fn inspect(&mut self, sessions: &Sessions, ctx: &egui::Context) {
        let Some(snapshot) = sessions.export_source() else {
            return;
        };
        let version = snapshot.version();
        if let Some(work) = &self.work {
            if work.version != version || !self.active {
                work.cancel.cancel()
            }
            if !work.worker.is_finished() {
                ctx.request_repaint_after(Duration::from_millis(32));
                return;
            }
            let work = self.work.take().expect("finished reading");
            let result = work.worker.join();
            if !work.cancel.is_cancelled() && work.checking {
                let lang = ferritecad_ui::Language::of(ctx);
                match result {
                    Ok(Ok((sheet, _))) => self.submit(version, sheet.plan),
                    Ok(Err(e)) => self.message = e.to_string(),
                    Err(_) => {
                        self.message = ferritecad_ui::Text::new(
                            "Could not validate this placement.",
                            "Не удалось проверить это размещение.",
                        )
                        .get(lang)
                        .into();
                    }
                }
                ctx.request_repaint();
                return;
            }
            if !work.cancel.is_cancelled() {
                self.version = Some(version);
                match result {
                    Ok(Ok((sheet, image))) => {
                        let page = Arc::new(sheet.page());
                        let changed = page
                            .dimensions
                            .iter()
                            .zip(&sheet.plan.dimensions)
                            .map(|(a, d)| {
                                self.ready.as_ref().is_some_and(|last| {
                                    last.sheet
                                        .plan
                                        .dimensions
                                        .iter()
                                        .zip(&last.page.dimensions)
                                        .any(|(other, b)| {
                                            d.kind == other.kind
                                                && d.view == other.view
                                                && d.targets == other.targets
                                                && b.label.text != a.label.text
                                        })
                                })
                            })
                            .collect();
                        self.title = sheet.plan.title.clone();
                        let crops = sheet
                            .drawing
                            .views
                            .iter()
                            .map(|view| {
                                let mut crop = Rect::NOTHING;
                                for &[x, y] in view.strokes.iter().flat_map(|s| &s.points) {
                                    crop.extend_with(egui::pos2(x as f32, y as f32));
                                }
                                (view.view, crop.expand(0.5))
                            })
                            .collect();
                        self.ready = Some(Ready {
                            crops,
                            sheet,
                            page,
                            changed,
                            image: match image {
                                Some(image) => ctx.load_texture(
                                    "sheet views",
                                    image,
                                    egui::TextureOptions::LINEAR,
                                ),
                                None => self.ready.as_ref().expect("reused views").image.clone(),
                            },
                        });
                    }
                    Ok(Err(e)) => {
                        self.ready = None;
                        self.message = e.to_string();
                    }
                    Err(_) => {
                        let lang = ferritecad_ui::Language::of(ctx);
                        self.ready = None;
                        self.message = ferritecad_ui::Text::new(
                            "Could not read the sheet.",
                            "Не удалось прочитать лист.",
                        )
                        .get(lang)
                        .into();
                    }
                }
                ctx.request_repaint();
            }
        }
        if !self.active || (self.version == Some(version) && self.proposal.is_none()) {
            return;
        }
        self.dialog = None;
        self.placement = None;
        self.picked.clear();
        self.selected = None;
        self.drag = None;
        self.message.clear();
        let percent = Arc::new(AtomicUsize::new(0));
        let progress = percent.clone();
        let context = OperationContext::default().with_progress(ProgressSink::new(move |f| {
            progress.store((f * 100.) as usize, Ordering::Relaxed);
        }));
        let previous = self.ready.as_ref().map(|r| r.sheet.clone());
        let owner = sessions.switch_picture().map(|(port, _)| port);
        // Undo of the first save restores the original unsaved layout.
        let options = self.initial.clone().unwrap_or_default();
        let proposal = self
            .proposal
            .take()
            .filter(|_| self.version == Some(version));
        let checking = proposal.is_some();
        let (auto_scale, auto_paper) = (self.auto_scale, self.auto_size);
        let cancel = context.cancel().clone();
        let worker = std::thread::spawn(move || {
            let doc = Document::open_read_only(snapshot.path())?;
            let saved = match proposal {
                Some(plan) => Some(plan),
                None => doc.drawing_sheet()?,
            };
            let mut defaults = Sheet::defaults(&doc);
            defaults.auto_scale = auto_scale;
            defaults.auto_paper = auto_paper;
            context.check_cancelled()?;
            if let (Some(previous), Some(plan)) = (previous, &saved)
                && let Some(sheet) = previous.reannotate(&doc, plan)?
            {
                return Ok((sheet, None));
            }
            let sheet = if let Some(port) = owner {
                // Read only the accepted revision. No kernel handle crosses
                // the channel and no second model is rebuilt for a sheet.
                let (send, receive) = std::sync::mpsc::channel();
                let reading = context.clone();
                port.inspect(
                    version,
                    move |built, kernel| {
                        let _lease = snapshot;
                        Sheet::compose_live(
                            &doc, &options, saved, defaults, built, kernel, &reading,
                        )
                    },
                    move |result| {
                        let _ = send.send(result);
                    },
                );
                // A cancelled tab must not wait for earlier owner commands
                // or an uninterruptible kernel call when it is parked.
                loop {
                    context.check_cancelled()?;
                    match receive.recv_timeout(Duration::from_millis(32)) {
                        Ok(result) => break result?,
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                        Err(_) => return Err(ferritecad_types::CadError::Cancelled),
                    }
                }
            } else {
                Sheet::compose(&doc, &options, saved, defaults, OcctKernel::new, &context)?
            };
            let image = if checking {
                None
            } else {
                Some(preview::image(&sheet.drawing, &context)?)
            };
            Ok((sheet, image))
        });
        self.work = Some(Work {
            started: std::time::Instant::now(),
            version,
            checking,
            percent,
            cancel,
            worker,
        });
        ctx.request_repaint_after(Duration::from_millis(32));
    }

    fn submit(&mut self, expected: DocumentVersion, plan: DrawingSheet) {
        self.pending = Some(EditRequest {
            source: Default::default(),
            expected,
            destination: Default::default(),
            changes: vec![EditChange::SetDrawing(Box::new(plan))],
        });
    }

    pub(crate) fn show(&mut self, ui: &mut Ui, source: &Source, can_export: bool, busy: bool) {
        let updating = busy
            || self.version != Some(source.version)
            || self.work.is_some()
            || self.pending.is_some();
        if self.ready.is_none() {
            ui.centered_and_justified(|ui| {
                if self.message.is_empty() {
                    ui.label("Building drawing…");
                } else {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        crate::language::messages::diagnostic(
                            ferritecad_ui::Language::from_ui(ui),
                            &self.message,
                        )
                        .as_ref(),
                    );
                }
            });
            return;
        }
        let mut ready = self.ready.take().expect("last composed sheet");
        let editable = !updating && self.can_edit && source.refusal.is_none();
        let creating = source.drawing.is_none();
        let mut change = None;
        let mut plan = ready.sheet.plan.clone();
        let missing = ready
            .page
            .dimensions
            .iter()
            .filter(|a| a.label.missing)
            .count();
        let changed = ready.changed.iter().filter(|v| **v).count();
        let lang = ferritecad_ui::Language::from_ui(ui);
        let enabled = editable && !creating;
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(enabled, |ui| {
                for (kind, name) in [
                    (None, crate::language::tr!(lang, "Select")),
                    (Some(Kind::Length), crate::language::tr!(lang, "Length")),
                    (Some(Kind::Distance), crate::language::tr!(lang, "Distance")),
                    (Some(Kind::Diameter), crate::language::tr!(lang, "Diameter")),
                    (Some(Kind::Radius), crate::language::tr!(lang, "Radius")),
                    (Some(Kind::Angle), crate::language::tr!(lang, "Angle")),
                    (
                        Some(Kind::Hole),
                        crate::language::tr!(lang, "Hole / thread"),
                    ),
                ] {
                    if ui.selectable_label(self.tool == kind, name).clicked() {
                        self.placement = None;
                        self.tool = kind;
                        self.picked.clear();
                        self.selected = None;
                        self.message.clear();
                    }
                }
                ui.separator();
                if ui
                    .button(crate::language::tr!(lang, "Auto"))
                    .on_hover_text(crate::language::tr!(
                        lang,
                        "Replace automatic dimensions and keep manual ones"
                    ))
                    .clicked()
                {
                    let old = ready.sheet.plan.clone();
                    match ready.sheet.auto() {
                        Ok(()) => change = Some(ready.sheet.plan.clone()),
                        Err(e) => self.message = e.to_string(),
                    }
                    ready.sheet.plan = old;
                }
                let delete = ui
                    .add_enabled(
                        self.selected.is_some(),
                        egui::Button::new(crate::language::tr!(lang, "Delete")),
                    )
                    .clicked();
                if enabled
                    && let Some(i) = self.selected
                    && (delete
                        || (!ui.ctx().egui_wants_keyboard_input()
                            && ui.input(|i| {
                                i.key_pressed(egui::Key::Delete)
                                    || i.key_pressed(egui::Key::Backspace)
                            })))
                {
                    plan.dimensions.remove(i);
                    change = Some(plan.clone());
                    self.selected = None;
                }
            });
            ui.separator();
            for (name, extension) in [("PDF…", "pdf"), ("SVG…", "svg")] {
                if ui
                    .add_enabled(
                        !updating && !creating && can_export,
                        egui::Button::new(name),
                    )
                    .clicked()
                {
                    self.export = Some((
                        ready.page.clone(),
                        plan.views.len(),
                        extension,
                        source.version,
                    ));
                }
            }
        });
        if !creating {
            let tool = ui
                .add_enabled_ui(enabled && change.is_none(), |ui| self.tools(ui, &mut plan))
                .inner;
            change = change.or(tool);
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(crate::language::tr!(lang, "Title"));
            let title = ui.add_enabled(
                editable,
                egui::TextEdit::singleline(&mut self.title)
                    .char_limit(120)
                    .desired_width(165.),
            );
            if ui
                .add_enabled(
                    editable && (creating || self.title != plan.title),
                    egui::Button::new(if creating {
                        crate::language::tr!(lang, "Save sheet")
                    } else {
                        crate::language::tr!(lang, "Set title")
                    }),
                )
                .clicked()
                || editable && title.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
            {
                plan.title = self.title.clone();
                change = Some(plan.clone());
            }
            ui.separator();
            if ui
                .selectable_label(self.zoom == 0, crate::language::tr!(lang, "Fit"))
                .clicked()
            {
                self.zoom = 0
            }
            if ui.selectable_label(self.zoom == 1, "150%").clicked() {
                self.zoom = 1
            }
            if ui.selectable_label(self.zoom == 2, "200%").clicked() {
                self.zoom = 2
            }
            ui.separator();
            if missing > 0 {
                let text = match lang {
                    ferritecad_ui::Language::English => format!("{missing} missing"),
                    ferritecad_ui::Language::Russian => format!("Пропущено: {missing}"),
                };
                ui.colored_label(ui.visuals().error_fg_color, text);
            }
            if changed > 0 {
                let text = match lang {
                    ferritecad_ui::Language::English => format!("{changed} changed"),
                    ferritecad_ui::Language::Russian => format!("Изменено: {changed}"),
                };
                ui.colored_label(ui.visuals().hyperlink_color, text);
            }
            if busy {
                ui.label(crate::language::tr!(lang, "Applying the change…"));
            } else if updating {
                ui.label(crate::language::tr!(lang, "Building drawing…"));
            } else if let Some(error) = source.refusal.as_ref() {
                ui.label(
                    crate::language::messages::diagnostic(
                        ferritecad_ui::Language::from_ui(ui),
                        error,
                    )
                    .as_ref(),
                );
            } else if !self.message.is_empty() {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    crate::language::messages::diagnostic(
                        ferritecad_ui::Language::from_ui(ui),
                        &self.message,
                    )
                    .as_ref(),
                );
            } else {
                ui.label(if creating {
                    crate::language::tr!(lang, "Save this sheet to start dimensioning.")
                } else {
                    match self.tool {
                        Some(kind) if self.picked.len() > usize::from(kind.paired()) => {
                            crate::language::tr!(lang, "Click to place the dimension. Esc cancels.")
                        }
                        Some(_) if !self.picked.is_empty() => {
                            crate::language::tr!(lang, "Pick the second support in the same view.")
                        }
                        Some(Kind::Hole) => {
                            crate::language::tr!(lang, "Pick a bore or a threaded wall.")
                        }
                        Some(Kind::Radius | Kind::Diameter) => {
                            crate::language::tr!(lang, "Pick a circular edge.")
                        }
                        Some(Kind::Distance) => {
                            crate::language::tr!(lang, "Pick an edge, an edge-on face or an axis.")
                        }
                        Some(_) => crate::language::tr!(lang, "Pick an edge or axis."),
                        None => crate::language::tr!(
                            lang,
                            "Drag a view or label. Double-click a dimension to edit it."
                        ),
                    }
                });
            }
        });
        if enabled && self.dialog.is_some() {
            change = self.modal(ui, &mut plan);
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.placement = None;
            self.dialog = None;
            self.tool = None;
            self.picked.clear();
            self.drag = None;
            self.selected = None;
            self.message.clear();
        }
        ui.separator();
        let available = ui.available_size();
        let [w, h] = plan.size.map(|v| v as f32);
        let scale = (available.x / w).min(available.y / h) * [0.96, 1.5, 2.][self.zoom];
        let size = vec2(w, h) * scale;
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let (area, _) = ui.allocate_exact_size(available.max(size), egui::Sense::hover());
                let paper = Rect::from_center_size(area.center(), size);
                ui.painter().rect_filled(
                    paper.translate(vec2(2., 3.)),
                    2.,
                    Color32::from_black_alpha(45),
                );
                let hit = ui.interact(
                    paper,
                    ui.id().with("drawing sheet"),
                    egui::Sense::click_and_drag(),
                );
                let canvas = Canvas { rect: paper, scale };
                #[cfg(test)]
                {
                    self.paper = Some(paper);
                }
                canvas.paint(ui, &ready, self.selected, self.drag);
                if enabled && change.is_none() && self.dialog.is_none() {
                    change = self.interact(ui, hit, &canvas, &ready);
                }
            });
        if let Some(plan) = change {
            match plan.validate() {
                Err(e) => self.message = e.to_string(),
                Ok(()) => {
                    self.message.clear();
                    self.placement = None;
                    if plan.views != ready.sheet.plan.views
                        || plan.layout != ready.sheet.plan.layout
                        || plan.section != ready.sheet.plan.section
                        || plan.size != ready.sheet.plan.size
                        || plan.notes != ready.sheet.plan.notes
                        || plan
                            .dimensions
                            .iter()
                            .zip(&ready.sheet.plan.dimensions)
                            .any(|(a, b)| a.style != b.style)
                    {
                        self.proposal = Some(plan);
                        ui.ctx().request_repaint();
                    } else {
                        self.submit(source.version, plan);
                    }
                    self.tool = None;
                    self.picked.clear();
                    self.selected = None;
                    self.drag = None;
                }
            }
        }
        self.ready = Some(ready);
    }

    fn interact(
        &mut self,
        ui: &mut Ui,
        hit: egui::Response,
        canvas: &Canvas,
        ready: &Ready,
    ) -> Option<DrawingSheet> {
        let sheet = &ready.sheet;
        let mut plan = sheet.plan.clone();
        let pointer = hit.interact_pointer_pos().or_else(|| hit.hover_pos());
        let Some(pos) = pointer else {
            if hit.drag_stopped() {
                self.drag = None;
                self.placement = None;
            }
            return None;
        };
        let at = canvas.point(pos);
        if self.placement.is_some() {
            return self.placing(ui, canvas, &hit, ready, at);
        }
        if let Some(kind) = self.tool {
            for key in &self.picked {
                canvas.highlight(ui, &sheet.picks[key], Color32::from_rgb(0, 104, 181));
            }
            if self.picked.len() == 1 + usize::from(kind.paired()) {
                let d = SheetDimension {
                    view: self.picked[0].0,
                    kind,
                    targets: self.picked.iter().map(|p| p.1).collect(),
                    at,
                    automatic: false,
                    style: Default::default(),
                };
                if let Some(a) = sheet.measure(&d) {
                    canvas.annotation(ui, &a, Color32::from_rgb(0, 104, 181));
                    if hit.clicked() {
                        plan.dimensions.push(d);
                        return Some(plan);
                    }
                } else if hit.clicked() {
                    let lang = ferritecad_ui::Language::from_ui(ui);
                    self.message = ferritecad_ui::Text::new(
                        "These supports cannot be measured here. Pick again.",
                        "Между этими элементами здесь нельзя поставить размер. Выберите другие.",
                    )
                    .get(lang)
                    .into();
                    self.picked.clear();
                }
            } else if let Some((key, pick)) = canvas.closest(sheet, kind, pos, &self.picked) {
                canvas.highlight(ui, pick, Color32::from_rgb(223, 112, 25));
                if hit.clicked() {
                    self.picked.push(key);
                    self.message.clear();
                }
            } else if hit.clicked() {
                let lang = ferritecad_ui::Language::from_ui(ui);
                self.message = ferritecad_ui::Text::new(
                    "Choose a compatible named edge in this view.",
                    "Выберите подходящее ребро на этом виде.",
                )
                .get(lang)
                .into();
            }
            return None;
        }
        let index = |p: Pos2| {
            ready
                .page
                .dimensions
                .iter()
                .position(|a| canvas.bounds(&a.label).expand(4.).contains(p))
        };
        if hit.clicked() {
            self.selected = index(pos);
            // egui can count Auto followed by two quick label clicks as
            // three clicks, even though the first was outside the paper.
            if (hit.double_clicked() || hit.triple_clicked())
                && let Some(i) = self.selected
            {
                self.message.clear();
                self.edit_dimension(&plan, i);
                ui.ctx().request_repaint();
            }
        }
        if hit.drag_started()
            && let Some(start) = ui.input(|i| i.pointer.press_origin())
            && index(start).is_none()
        {
            let start = canvas.point(start);
            let source = sheet.view_at(start);
            if source.is_some() || sheet.on_section(start) {
                self.placement = Some(Placement::View { source, start });
                return self.placing(ui, canvas, &hit, ready, at);
            }
        }
        if hit.drag_started()
            && let Some(start) = ui.input(|i| i.pointer.press_origin())
            && let Some(i) = index(start)
        {
            self.selected = Some(i);
            let anchor = plan.dimensions[i].at;
            let origin = canvas.point(start);
            self.drag_offset = [anchor[0] - origin[0], anchor[1] - origin[1]];
            self.drag = Some((i, anchor));
        }
        if let Some((i, _)) = self.drag {
            let d = &mut plan.dimensions[i];
            d.at = [at[0] + self.drag_offset[0], at[1] + self.drag_offset[1]];
            d.automatic = false;
            self.drag = Some((i, d.at));
            if hit.drag_stopped() {
                self.drag = None;
                if hit.rect.contains(pos) {
                    return Some(plan);
                }
            }
        }
        None
    }
}

struct Canvas {
    rect: Rect,
    scale: f32,
}
impl Canvas {
    fn pos(&self, [x, y]: Point) -> Pos2 {
        self.rect.min + vec2(x as f32, y as f32) * self.scale
    }
    fn point(&self, pos: Pos2) -> Point {
        let v = (pos - self.rect.min) / self.scale;
        [f64::from(v.x), f64::from(v.y)]
    }
    fn bounds(&self, label: &Label) -> Rect {
        let (s, c) = label.angle.sin_cos();
        let w = label.width();
        let h = label.height;
        Rect::from_center_size(
            self.pos(label.at),
            vec2(
                (w * c.abs() + h * s.abs()) as f32,
                (w * s.abs() + h * c.abs()) as f32,
            ) * self.scale,
        )
    }
    fn text(&self, ui: &Ui, l: &Label, color: Color32) {
        let g = ui.painter().layout_no_wrap(
            l.text.clone(),
            egui::FontId::proportional((l.height as f32 * self.scale * 1.22).max(6.)),
            color,
        );
        let p = self.pos(l.at) - g.size() * 0.5;
        ui.painter().add(
            egui::epaint::TextShape::new(p, g, color)
                .with_angle_and_anchor(l.angle as f32, egui::Align2::CENTER_CENTER),
        );
    }
    fn line(&self, ui: &Ui, line: &Ink, color: Color32) {
        let points: Vec<_> = line.points.iter().map(|p| self.pos(*p)).collect();
        if !line.dash.is_empty() && points.len() == 2 {
            let delta = points[1] - points[0];
            let mut distance = 0.;
            for (i, len) in line.dash.iter().cycle().enumerate() {
                if distance >= delta.length() {
                    break;
                }
                let end = (distance + *len as f32 * self.scale).min(delta.length());
                if i % 2 == 0 {
                    ui.painter().line_segment(
                        [
                            points[0] + delta.normalized() * distance,
                            points[0] + delta.normalized() * end,
                        ],
                        Stroke::new((line.width as f32 * self.scale).max(0.7), color),
                    );
                }
                distance = end;
            }
            return;
        }
        let stroke = Stroke::new((line.width as f32 * self.scale).max(0.7), color);
        ui.painter().add(if line.fill {
            Shape::convex_polygon(points, color, stroke)
        } else {
            Shape::line(points, stroke)
        });
    }
    fn annotation(&self, ui: &Ui, a: &drawing::Annotation, color: Color32) {
        for line in &a.lines {
            self.line(ui, line, color);
        }
        self.text(ui, &a.label, color);
    }
    fn paint(&self, ui: &Ui, r: &Ready, selected: Option<usize>, drag: Option<(usize, Point)>) {
        let ink = Color32::from_rgb(23, 32, 42);
        ui.painter().image(
            r.image.id(),
            self.rect,
            Rect::from_min_max(Pos2::ZERO, egui::pos2(1., 1.)),
            Color32::WHITE,
        );
        let count: usize = r.sheet.drawing.views.iter().map(|v| v.strokes.len()).sum();
        for line in &r.page.lines[count..] {
            self.line(ui, line, ink);
        }
        for l in &r.page.labels {
            self.text(ui, l, ink);
        }
        for (i, a) in r.page.dimensions.iter().enumerate() {
            let color = if a.label.missing {
                Color32::from_rgb(188, 46, 36)
            } else if selected == Some(i) || r.changed[i] {
                Color32::from_rgb(0, 100, 182)
            } else {
                ink
            };
            if let Some((j, at)) = drag
                && i == j
            {
                let mut d = r.sheet.plan.dimensions[i].clone();
                d.at = at;
                if let Some(moved) = r.sheet.measure(&d) {
                    self.annotation(ui, &moved, color);
                    continue;
                }
            }
            if selected == Some(i) || r.changed[i] {
                ui.painter().rect_filled(
                    self.bounds(&a.label).expand(2.),
                    2.,
                    Color32::from_rgb(217, 237, 255),
                );
            }
            self.annotation(ui, a, color);
        }
    }
    fn closest<'a>(
        &self,
        sheet: &'a Sheet,
        kind: Kind,
        pos: Pos2,
        picked: &[Reference],
    ) -> Option<(Reference, &'a Pick)> {
        let mut best = 7.;
        let mut depth = f64::NEG_INFINITY;
        let mut priority = 0;
        let mut found = None;
        for (&key, p) in sheet.picks.iter() {
            if picked.first().is_some_and(|s| s.0 != key.0 || *s == key) {
                continue;
            }
            let allowed = match kind {
                Kind::Hole => p.callout,
                Kind::Radius | Kind::Diameter => p.radius.is_some(),
                Kind::Angle => p.straight,
                Kind::Distance => true,
                _ => p.target.name.kind == ferritecad_document::EntityKind::Edge,
            };
            if !allowed {
                continue;
            }
            let mut distance = if kind == Kind::Distance {
                p.center
                    .map_or(f32::INFINITY, |c| pos.distance(self.pos(c)))
            } else {
                f32::INFINITY
            };
            for ab in p.path.windows(2) {
                let a = self.pos(ab[0]);
                let v = self.pos(ab[1]) - a;
                if v.length_sq() < 1e-8 {
                    continue;
                }
                let u = ((pos - a).dot(v) / v.length_sq()).clamp(0., 1.);
                distance = distance.min(pos.distance(a + v * u));
            }
            // At equal depth prefer the circular rim over its cap, and a
            // planar face over a coincident straight edge at just one depth.
            let rank = if kind != Kind::Distance {
                0
            } else if p.target.name.kind == ferritecad_document::EntityKind::Edge
                && p.center.is_some()
            {
                2
            } else {
                u8::from(!p.straight)
            };
            if distance < best - 1e-4
                || ((distance - best).abs() <= 1e-4
                    && (p.depth > depth + 1e-7
                        || ((p.depth - depth).abs() <= 1e-7 && rank > priority)))
            {
                priority = rank;
                found = Some((key, p));
                best = distance;
                depth = p.depth;
            }
        }
        // Test the nearest visible support, never a hidden substitute
        // behind an incompatible rim or axis.
        found.filter(|(_, pick)| match kind {
            Kind::Distance => sheet.can_distance(picked.first().map(|key| &sheet.picks[key]), pick),
            Kind::Angle if !picked.is_empty() => sheet
                .measure(&SheetDimension {
                    kind,
                    view: pick.view,
                    targets: vec![picked[0].1, pick.target],
                    at: self.point(pos),
                    automatic: false,
                    style: Default::default(),
                })
                .is_some(),
            _ => true,
        })
    }
    fn highlight(&self, ui: &Ui, p: &Pick, color: Color32) {
        ui.painter().add(Shape::line(
            p.path.iter().map(|p| self.pos(*p)).collect(),
            Stroke::new(2., color),
        ));
    }
}

#[test]
fn leaving_a_busy_sheet_cancels_the_worker_before_reentry() {
    use crate::sessions::tests::tabs::{Drawn, plate};
    use crate::sketch_mode::tests::window::{open, version};
    let dir = tempfile::tempdir().expect("dir");
    let path = dir.path().join("plate.fcad");
    plate(&path, 10.);
    let w = open(&path, Drawn::Mock);
    let mut editor = Editor::default();
    editor.create(Options::default());
    let cancel = CancelToken::new();
    editor.work = Some(Work {
        started: std::time::Instant::now(),
        version: version(&w),
        checking: true,
        percent: Arc::default(),
        cancel: cancel.clone(),
        worker: std::thread::spawn(|| Err(ferritecad_types::CadError::input("late failure"))),
    });
    editor.leave_sheet();
    assert!(cancel.is_cancelled());
    assert!(!editor.active && editor.initial.is_none());
    assert!(editor.work.is_some(), "inspect owns the final join");
    let ctx = egui::Context::default();
    while editor.work.is_some() {
        editor.inspect(&w.sessions, &ctx);
        std::thread::yield_now();
    }
    assert!(editor.message.is_empty() && editor.pending.is_none());
}
