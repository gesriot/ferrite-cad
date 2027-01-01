// SPDX-License-Identifier: MIT
//! Sheet tools edit a proposed plan. The worker checks projection and
//! placement before publishing one undoable change.
use super::*;
use ferritecad_document::{DrawingNote, ProjectionAngle, SheetLayout, SheetView, Tolerance};
use ferritecad_jobs::drawing::Paper;

#[derive(Debug)]
pub(super) enum Dialog {
    Layout {
        projection: ProjectionAngle,
        paper: Option<Paper>,
        scale: String,
        conditions: String,
    },
    Dimension {
        index: usize,
        tolerance: String,
        text: String,
    },
    Note(String),
}

#[derive(Debug)]
pub(super) enum Placement {
    Cut(bool),
    Note { text: String, tip: Option<Point> },
    View { source: Option<View>, start: Point },
}

fn layout(plan: &mut DrawingSheet) -> &mut SheetLayout {
    plan.layout.get_or_insert(SheetLayout {
        projection: ProjectionAngle::Third,
        auto_scale: false,
        auto_paper: false,
        positioned: true,
    })
}

fn changed(plan: &mut DrawingSheet) -> DrawingSheet {
    layout(plan).positioned = false;
    plan.clone()
}

impl Editor {
    pub(super) fn tools(&mut self, ui: &mut Ui, plan: &mut DrawingSheet) -> Option<DrawingSheet> {
        let lang = ferritecad_ui::Language::from_ui(ui);
        let mut edit = None;
        ui.horizontal_wrapped(|ui| {
            if ui.button(crate::language::tr!(lang, "Layout…")).clicked() {
                self.message.clear();
                self.placement = None;
                let l = plan.layout;
                let paper = [Paper::A4, Paper::A3, Paper::A2]
                    .into_iter()
                    .find(|p| p.size() == plan.size && !l.is_some_and(|s| s.auto_paper));
                let scale = if l.is_some_and(|s| s.auto_scale) {
                    String::new()
                } else {
                    plan.views[0].scale.to_string()
                };
                self.dialog = Some(Dialog::Layout {
                    projection: l.map_or(ProjectionAngle::Third, |s| s.projection),
                    paper,
                    scale,
                    conditions: plan.conditions.clone(),
                });
            }
            ui.menu_button(crate::language::tr!(lang, "Add view"), |ui| {
                let mut all = true;
                for (view, name) in [
                    (View::Front, crate::language::tr!(lang, "Front")),
                    (View::Top, crate::language::tr!(lang, "Top")),
                    (View::Right, crate::language::tr!(lang, "Right")),
                    (
                        View::Isometric,
                        ferritecad_ui::Text::new("Isometric", "Изометрия").get(lang),
                    ),
                ] {
                    if plan.views.iter().any(|v| v.view == view) {
                        continue;
                    }
                    all = false;
                    if ui.button(name).clicked() {
                        plan.views.push(SheetView {
                            view,
                            ..plan.views[0]
                        });
                        edit = Some(changed(plan));
                        ui.close();
                    }
                }
                if all {
                    ui.label(crate::language::tr!(
                        lang,
                        "All four views are on this sheet."
                    ));
                }
            });
            ui.menu_button(crate::language::tr!(lang, "Section"), |ui| {
                for (vertical, name) in [
                    (
                        true,
                        ferritecad_ui::Text::new("Vertical cut", "Вертикальный разрез").get(lang),
                    ),
                    (
                        false,
                        ferritecad_ui::Text::new("Horizontal cut", "Горизонтальный разрез")
                            .get(lang),
                    ),
                ] {
                    if ui.button(name).clicked() {
                        self.placement = Some(Placement::Cut(vertical));
                        self.message = ferritecad_ui::Text::new(
                            "Click an orthographic view to locate A–A. Esc cancels.",
                            "Щёлкните ортогональный вид для линии A–A. Esc – отмена.",
                        )
                        .get(lang)
                        .into();
                        ui.close();
                    }
                }
                if plan.section.is_some()
                    && ui
                        .button(crate::language::tr!(lang, "Remove section"))
                        .clicked()
                {
                    plan.section = None;
                    edit = Some(changed(plan));
                    ui.close();
                }
                ui.label(crate::language::tr!(
                    lang,
                    "Use a transverse cut for ribs and fasteners."
                ));
            });
            if ui
                .button(crate::language::tr!(lang, "Leader note…"))
                .clicked()
            {
                self.message.clear();
                self.placement = None;
                self.dialog = Some(Dialog::Note(String::new()));
            }
            if !plan.notes.is_empty() {
                ui.menu_button(crate::language::tr!(lang, "Remove note"), |ui| {
                    let mut remove = None;
                    for (i, n) in plan.notes.iter().enumerate() {
                        if ui.button(&n.text).clicked() {
                            remove = Some(i);
                            ui.close();
                        }
                    }
                    if let Some(i) = remove {
                        plan.notes.remove(i);
                        edit = Some(plan.clone());
                    }
                });
            }
            if ui
                .add_enabled(
                    self.selected.is_some(),
                    egui::Button::new(ferritecad_ui::Text::new("Tolerance…", "Допуск…").get(lang)),
                )
                .clicked()
                && let Some(i) = self.selected
            {
                self.edit_dimension(plan, i);
            }
            ui.separator();
            let [w, h] = plan.size;
            let angle = if plan
                .layout
                .is_some_and(|l| l.projection == ProjectionAngle::First)
            {
                "E"
            } else {
                "A"
            };
            ui.label(format!(
                "{angle}   {w} × {h} {}   {}",
                ferritecad_types::Unit::Millimeter,
                drawing::ratio(plan.views[0].scale)
            ));
        });
        if self.placement.is_some() || self.dialog.is_some() {
            self.tool = None;
            self.picked.clear();
        }
        edit
    }

    pub(super) fn edit_dimension(&mut self, plan: &DrawingSheet, index: usize) {
        self.message.clear();
        self.placement = None;
        let style = &plan.dimensions[index].style;
        let tolerance = match &style.tolerance {
            None => String::new(),
            Some(Tolerance::Symmetric(x)) => format!("±{x}"),
            Some(Tolerance::Limits { upper, lower }) => format!("{upper:+}/{lower:+}"),
            Some(Tolerance::Fit(f)) => f.clone(),
        };
        self.dialog = Some(Dialog::Dimension {
            index,
            tolerance,
            text: style.text.clone(),
        });
    }

    pub(super) fn modal(&mut self, ui: &mut Ui, plan: &mut DrawingSheet) -> Option<DrawingSheet> {
        let lang = ferritecad_ui::Language::from_ui(ui);
        let mut draft = self.dialog.take()?;
        let mut edit = None;
        let mut done = false;
        let modal = egui::Modal::new(egui::Id::new("drawing properties")).show(ui.ctx(), |ui| {
            ui.set_width(344.);
            match &mut draft {
                Dialog::Layout {
                    projection,
                    paper,
                    scale,
                    conditions,
                } => {
                    ui.heading(crate::language::tr!(lang, "Sheet layout"));
                    ui.horizontal(|ui| {
                        ui.selectable_value(
                            projection,
                            ProjectionAngle::First,
                            crate::language::tr!(lang, "First angle (E)"),
                        );
                        ui.selectable_value(
                            projection,
                            ProjectionAngle::Third,
                            crate::language::tr!(lang, "Third angle (A)"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label(crate::language::tr!(lang, "Paper"));
                        ui.selectable_value(paper, None, crate::language::tr!(lang, "Auto"));
                        for p in [Paper::A4, Paper::A3, Paper::A2] {
                            ui.selectable_value(paper, Some(p), format!("{p:?}"));
                        }
                    });
                    ui.label(crate::language::tr!(lang, "Scale"));
                    ui.add(
                        egui::TextEdit::singleline(scale).hint_text(crate::language::tr!(
                            lang,
                            "Auto – clear to fit, or enter 1:2"
                        )),
                    );
                    ui.label(crate::language::tr!(
                        lang,
                        "General tolerance and surface finish"
                    ));
                    ui.add(
                        egui::TextEdit::singleline(conditions)
                            .char_limit(80)
                            .hint_text("ISO 2768-m  Ra 3,2"),
                    );
                }
                Dialog::Dimension {
                    tolerance, text, ..
                } => {
                    ui.heading(crate::language::tr!(lang, "Dimension"));
                    ui.label(crate::language::tr!(
                        lang,
                        "Tolerance in drawing units or fit"
                    ));
                    ui.add(
                        egui::TextEdit::singleline(tolerance).hint_text(
                            ferritecad_ui::Text::new(
                                "±0.1, +0.2/-0.1 or H7",
                                "±0.1, +0.2/-0.1 или H7",
                            )
                            .get(lang),
                        ),
                    );
                    ui.label(crate::language::tr!(lang, "Text after the value"));
                    ui.add(
                        egui::TextEdit::singleline(text)
                            .char_limit(64)
                            .hint_text(crate::language::tr!(lang, "Optional text")),
                    );
                }
                Dialog::Note(text) => {
                    ui.heading(crate::language::tr!(lang, "Leader note"));
                    ui.label(crate::language::tr!(lang, "Text"));
                    ui.add(
                        egui::TextEdit::singleline(text)
                            .char_limit(120)
                            .hint_text(crate::language::tr!(lang, "Note text")),
                    );
                }
            }
            if !self.message.is_empty() {
                ui.colored_label(
                    ui.visuals().error_fg_color,
                    crate::language::messages::diagnostic(
                        ferritecad_ui::Language::from_ui(ui),
                        &self.message,
                    )
                    .as_ref(),
                );
            }
            ui.horizontal(|ui| {
                if ui.button(crate::language::tr!(lang, "Apply")).clicked() {
                    match &draft {
                        Dialog::Layout {
                            projection,
                            paper,
                            scale,
                            conditions,
                        } => {
                            let auto = scale.trim().is_empty();
                            if !auto {
                                match drawing::scale(scale) {
                                    Ok(v) => plan.views[0].scale = v,
                                    Err(e) => {
                                        self.message = e.to_string();
                                        return;
                                    }
                                }
                            }
                            if let Some(p) = paper {
                                plan.size = p.size();
                            }
                            plan.conditions = conditions.clone();
                            plan.layout = Some(SheetLayout {
                                projection: *projection,
                                auto_scale: auto,
                                auto_paper: paper.is_none(),
                                positioned: false,
                            });
                            edit = Some(plan.clone());
                        }
                        Dialog::Dimension {
                            index,
                            tolerance,
                            text,
                        } => {
                            match Tolerance::parse(tolerance) {
                                Ok(t) => plan.dimensions[*index].style.tolerance = t,
                                Err(e) => {
                                    self.message = e.to_string();
                                    return;
                                }
                            }
                            plan.dimensions[*index].style.text = text.clone();
                            edit = Some(plan.clone());
                        }
                        Dialog::Note(text) => {
                            if text.trim().is_empty() {
                                self.message = ferritecad_ui::Text::new(
                                    "Enter a note.",
                                    "Введите примечание.",
                                )
                                .get(lang)
                                .into();
                                return;
                            }
                            self.placement = Some(Placement::Note {
                                text: text.clone(),
                                tip: None,
                            });
                            self.message = ferritecad_ui::Text::new(
                                "Click the leader tip, then place the text.",
                                "Укажите точку выноски, затем разместите текст.",
                            )
                            .get(lang)
                            .into();
                        }
                    }
                    done = true;
                }
                if ui.button(crate::language::tr!(lang, "Cancel")).clicked() {
                    done = true;
                    self.message.clear();
                }
            });
        });
        if !done && !modal.should_close() {
            self.dialog = Some(draft);
        }
        edit
    }

    pub(super) fn placing(
        &mut self,
        ui: &Ui,
        canvas: &Canvas,
        hit: &egui::Response,
        ready: &Ready,
        at: Point,
    ) -> Option<DrawingSheet> {
        let sheet = &ready.sheet;
        let mut plan = sheet.plan.clone();
        let ink = Stroke::new(1.5, Color32::from_rgb(0, 104, 181));
        match self.placement.as_mut()? {
            Placement::Cut(vertical) => {
                if let Some(view) = sheet.view_at(at)
                    && let Some(cut) = sheet.cut_at(view, *vertical, at)
                {
                    let i = usize::from(*vertical);
                    let mut a = at;
                    let mut b = at;
                    a[i] -= 12.;
                    b[i] += 12.;
                    ui.painter()
                        .line_segment([canvas.pos(a), canvas.pos(b)], ink);
                    if hit.clicked() {
                        plan.section = Some(cut);
                        return Some(changed(&mut plan));
                    }
                } else if hit.clicked() {
                    let lang = ferritecad_ui::Language::from_ui(ui);
                    self.message = ferritecad_ui::Text::new(
                        "Cut the front, top or right view.",
                        "Рассеките вид спереди, сверху или справа.",
                    )
                    .get(lang)
                    .into();
                }
            }
            Placement::Note { text, tip } => {
                if let Some(point) = *tip {
                    ui.painter()
                        .line_segment([canvas.pos(point), canvas.pos(at)], ink);
                    if hit.clicked() {
                        plan.notes.push(DrawingNote {
                            tip: point,
                            at,
                            text: text.clone(),
                        });
                        return Some(plan);
                    }
                } else if hit.clicked() {
                    *tip = Some(at);
                }
            }
            Placement::View { source, start } => {
                let delta = [at[0] - start[0], at[1] - start[1]];
                match source {
                    Some(view) => {
                        plan = sheet.moved_view(*view, delta);
                        for (v, old) in plan.views.iter().zip(&sheet.plan.views) {
                            let dx = v.center[0] - old.center[0];
                            let dy = v.center[1] - old.center[1];
                            if (dx != 0. || dy != 0.)
                                && let Some((_, crop)) =
                                    ready.crops.iter().find(|(view, _)| *view == v.view)
                            {
                                let paper = vec2(plan.size[0] as f32, plan.size[1] as f32);
                                let uv = Rect::from_min_max(
                                    (crop.min.to_vec2() / paper).to_pos2(),
                                    (crop.max.to_vec2() / paper).to_pos2(),
                                );
                                let rect = Rect::from_min_size(
                                    canvas.rect.min
                                        + (crop.min.to_vec2() + vec2(dx as f32, dy as f32))
                                            * canvas.scale,
                                    crop.size() * canvas.scale,
                                );
                                ui.painter().image(
                                    ready.image.id(),
                                    rect,
                                    uv,
                                    Color32::from_rgba_unmultiplied(146, 204, 255, 190),
                                );
                                ui.painter()
                                    .rect_stroke(rect, 0., ink, egui::StrokeKind::Outside);
                            }
                        }
                    }
                    None => {
                        let cut = plan.section.as_mut()?;
                        cut.center[0] += delta[0];
                        cut.center[1] += delta[1];
                        ui.painter().circle_stroke(canvas.pos(cut.center), 5., ink);
                    }
                }
                if hit.drag_stopped() {
                    self.placement = None;
                    if hit.rect.contains(canvas.pos(at)) {
                        layout(&mut plan).positioned = true;
                        if let Err(e) = sheet.check_positions(&plan) {
                            self.message = e.to_string();
                            return None;
                        }
                        return Some(plan);
                    }
                }
            }
        }
        None
    }
}
