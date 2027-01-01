// SPDX-License-Identifier: MIT
//! Text stays local to the form until placement. A face label submits a single edit.
mod fonts;
use super::{
    Camera, Draft, EditRequest, Editor, ObjectId, Point2 as P, Selection, SketchCurve,
    StableEntityId as Id, Tool, framing::ZERO, geometry, strip,
};
use crate::quantity::{number, shown, text};
use ferritecad_document::{
    EditChange, EndCondition, Expression, FeatureAddition, SketchGeometry, SketchText,
    SolidOperation, TextAlign, TextFont,
};
use ferritecad_kernel::SketchPlane;
use ferritecad_types::{CadError, Result};
use ferritecad_viewport::PixelRect;

#[derive(Debug, PartialEq, Clone)]
struct Fields {
    string: String,
    height: String,
    angle: String,
    spacing: String,
    align: TextAlign,
}

#[derive(Debug)]
struct Preview {
    fields: Fields,
    font: Option<TextFont>,
    at: P,
    text: Box<SketchText>,
    lines: Vec<Vec<P>>,
}

#[derive(Debug)]
pub(super) struct Form {
    pub id: Id,
    pub quick: Option<ObjectId>,
    anchor: Option<P>,
    original: Option<Box<SketchText>>,
    fields: Fields,
    focus: bool,
    font: fonts::Picker,
    engrave: bool,
    depth: String,
    preview: Option<Preview>,
}

impl Form {
    pub fn new(at: P, d: &Draft, existing: Option<(Id, &SketchText)>) -> Self {
        let saved = existing.map(|(_, s)| s);
        let unit = d.inputs.length();
        Self {
            id: existing.map_or_else(Id::new, |(id, _)| id),
            quick: None,
            anchor: Some(at),
            original: saved.cloned().map(Box::new),
            fields: Fields {
                string: saved.map_or("", SketchText::string).into(),
                height: saved.map_or_else(|| shown(5., unit), |s| text(&s.height, unit)),
                angle: saved.map_or_else(|| "0".into(), |s| text(&s.angle, d.inputs.angle())),
                spacing: shown(saved.map_or(0., |s| s.spacing_mm), unit),
                align: saved.map_or(TextAlign::Left, |s| s.align),
            },
            font: fonts::Picker::new(saved.map(SketchText::font)),
            focus: true,
            engrave: false,
            depth: shown(1., unit),
            preview: None,
        }
    }

    pub fn center_on(&mut self, plane: SketchPlane, bounds: Option<([f32; 3], [f32; 3])>) {
        let Some((lo, hi)) = bounds else { return };
        let o = plane.origin();
        let delta: [f64; 3] = std::array::from_fn(|i| {
            (f64::from(lo[i]) + f64::from(hi[i])) * 0.5 - [o.x, o.y, o.z][i]
        });
        let x = plane.x_axis();
        let y = plane.y_axis();
        let dot = |v: [f64; 3]| (0..3).map(|i| v[i] * delta[i]).sum();
        self.anchor = P::new(dot([x.x, x.y, x.z]), dot([y.x, y.y, y.z])).ok();
        self.preview = None;
    }

    fn refresh(&mut self, d: &Draft) -> Result<()> {
        use crate::language::tr;
        let lang = d.lang;
        let mut at = self
            .anchor
            .ok_or_else(|| CadError::input(tr!(lang, "Select a face with visible bounds.")))?;
        let data = self.font.data.as_ref();
        let font = data.map(|data| data.face.clone());
        let f = &self.fields;
        if self
            .preview
            .as_ref()
            .is_some_and(|p| p.fields == *f && p.font == font)
        {
            return Ok(());
        }
        self.preview = None;
        let saved = self.original.as_deref();
        let u = d.inputs.length();
        let height = d.inputs.value(&f.height, u, saved.map(|s| &s.height))?;
        let angle = d
            .inputs
            .value(&f.angle, d.inputs.angle(), saved.map(|s| &s.angle))?;
        let mut value = if let Some(old) = saved {
            let switch = font.as_ref().is_some_and(|next| {
                next.digest != old.font().digest || next.index != old.font().index
            });
            let mut value = old.edited(&f.string, data, switch)?;
            value.height = height;
            value.angle = angle;
            value
        } else {
            SketchText::new(
                &f.string,
                data.ok_or_else(|| CadError::input(tr!(lang, "Choose a font.")))?,
                height,
                angle,
            )?
        };
        value.align = f.align;
        value.spacing_mm = number(&f.spacing, u)?;
        let mut lines = value.strokes(self.id, at)?;
        if self.quick.is_some() {
            if lines.is_empty() {
                return Err(CadError::input(tr!(
                    lang,
                    "Enter text with a visible outline."
                )));
            }
            // Include descenders, blank advances, multiple lines and rotation.
            let (mut lo, mut hi) = (lines[0][0], lines[0][0]);
            for p in lines.iter().flatten() {
                lo.x = lo.x.min(p.x);
                lo.y = lo.y.min(p.y);
                hi.x = hi.x.max(p.x);
                hi.y = hi.y.max(p.y);
            }
            let dx = at.x - (lo.x + hi.x) * 0.5;
            let dy = at.y - (lo.y + hi.y) * 0.5;
            at = P::new(at.x + dx, at.y + dy)?;
            for p in lines.iter_mut().flatten() {
                *p = P::new(p.x + dx, p.y + dy)?;
            }
        }
        self.preview = Some(Preview {
            fields: f.clone(),
            font,
            at,
            text: Box::new(value),
            lines,
        });
        Ok(())
    }

    fn distance(&self, d: &Draft) -> Result<Expression> {
        let distance = d.inputs.value(&self.depth, d.inputs.length(), None)?;
        if distance.value() <= 0. {
            return Err(CadError::input(crate::language::tr!(
                d.lang,
                "Enter a positive depth."
            )));
        }
        Ok(distance)
    }

    fn place(&self, d: &mut Draft) {
        let preview = self.preview.as_ref().expect("checked text");
        let geometry = SketchGeometry::Text {
            at: preview.at,
            text: preview.text.clone(),
        };
        if let Some(curve) = d.state.curves.iter_mut().find(|c| c.id == self.id) {
            curve.geometry = geometry;
        } else {
            d.state.curves.push(SketchCurve {
                id: self.id,
                geometry,
                construction: d.construction,
                projection: None,
            });
        }
        d.state.selected.clear();
        d.tool = Tool::Select;
    }

    fn changes(&self, d: &Draft) -> std::result::Result<Vec<EditChange>, String> {
        let mut copy = d.snapshot(ferritecad_kernel::CancelToken::new());
        self.place(&mut copy);
        let mut changes = copy.changes()?;
        if let Some(body) = self.quick {
            changes.push(EditChange::AddFeature {
                object: ObjectId::new(),
                body,
                name: Some(
                    crate::language::phrases::object_prefix(
                        d.lang,
                        if self.engrave { "Engrave" } else { "Emboss" },
                    )
                    .into(),
                ),
                feature: FeatureAddition::Extrude {
                    profile: d.sketch,
                    regions: vec![],
                    reversed: self.engrave,
                    operation: if self.engrave {
                        SolidOperation::Cut
                    } else {
                        SolidOperation::Add
                    },
                    end_condition: EndCondition::Blind {
                        distance: self.distance(d).map_err(|e| e.to_string())?,
                    },
                },
            });
        }
        Ok(changes)
    }

    fn fields(&mut self, ui: &mut egui::Ui, d: &Draft) {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        ui.heading(tr!(lang, "Text"));
        if self.quick.is_some() {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.engrave, false, tr!(lang, "Emboss"));
                ui.selectable_value(&mut self.engrave, true, tr!(lang, "Engrave"));
            });
        }
        ui.label(tr!(lang, "Font"));
        self.font.show(ui);
        let u = d.inputs.length();
        egui::Grid::new("text dimensions")
            .num_columns(2)
            .show(ui, |ui| {
                let mut line = |label: &str, unit, value: &mut String| {
                    ui.label(format!("{label} ({unit})"));
                    ui.add(ferritecad_ui::number(
                        egui::TextEdit::singleline(value).desired_width(95.),
                    ));
                    ui.end_row();
                };
                line(tr!(lang, "Height"), u, &mut self.fields.height);
                line(tr!(lang, "Angle"), d.inputs.angle(), &mut self.fields.angle);
                line(tr!(lang, "Spacing"), u, &mut self.fields.spacing);
                if self.quick.is_some() {
                    line(tr!(lang, "Depth"), u, &mut self.depth);
                }
            });
        ui.horizontal(|ui| {
            for (align, label) in [
                (TextAlign::Left, tr!(lang, "Left")),
                (TextAlign::Center, tr!(lang, "Center")),
                (TextAlign::Right, tr!(lang, "Right")),
            ] {
                ui.selectable_value(&mut self.fields.align, align, label);
            }
        });
        ui.label(tr!(lang, "Type on the sketch. Drag the arrow to rotate."));
    }
}

impl Editor {
    pub(crate) fn face_text(&mut self, body: ObjectId) {
        let d = self.draft.as_mut().expect("opened a face");
        let mut form = Form::new(ZERO, d, None);
        form.quick = Some(body);
        form.anchor = None;
        form.fields.align = TextAlign::Center;
        d.tool = Tool::Text;
        self.lettering = Some(form);
    }

    pub(super) fn text_form(
        &mut self,
        ui: &mut egui::Ui,
        mut row: Option<&mut egui::Ui>,
        running: bool,
        outcome: crate::sessions::Outcome<&str>,
    ) {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let d = self.draft.as_mut().expect("text in an open sketch");
        d.lang = lang;
        let form = self.lettering.as_mut().expect("open form");
        if let Some(row) = row.as_deref_mut() {
            strip::commands(
                row,
                d,
                !self.hide_icons,
                false,
                Some(tr!(lang, "Finish editing text first.")),
            );
        }
        let quick = form.quick.is_some();
        ui.add_enabled_ui(!running, |ui| form.fields(ui, d));
        let error = form
            .font
            .error
            .clone()
            .or_else(|| form.refresh(d).err().map(|e| e.to_string()))
            .or_else(|| {
                quick
                    .then(|| form.distance(d).err().map(|e| e.to_string()))
                    .flatten()
            });
        let error = error
            .as_deref()
            .map(|s| crate::language::messages::diagnostic(lang, s));
        if let Some(e) = &error {
            ui.label(e.as_ref());
        }
        let blocked = running.then_some(tr!(lang, "Wait for the current operation to finish."));
        let incomplete = error.as_deref().or_else(|| {
            (!self.can_apply).then_some(tr!(lang, "Finish the current operation first."))
        });
        let (finish, cancel) = row.map_or((false, false), |row| {
            strip::completion(row, false, blocked, incomplete)
        });
        let (accept, discard) = ui
            .horizontal(|ui| {
                let label = if quick || form.original.is_some() {
                    tr!(lang, "Apply text")
                } else {
                    tr!(lang, "Place text")
                };
                let submit = ui
                    .add_enabled(
                        !running && error.is_none() && (!quick || self.can_apply),
                        egui::Button::new(label),
                    )
                    .clicked();
                (
                    submit,
                    ui.add_enabled(!running, egui::Button::new(tr!(lang, "Cancel text")))
                        .clicked(),
                )
            })
            .inner;
        ui.label(crate::language::messages::diagnostic(lang, &d.message).as_ref());
        outcome.draw(ui, "");
        if running {
            return;
        }
        if cancel {
            *self = Self::default();
        } else if discard
            || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            if quick {
                *self = Self::default();
            } else {
                self.lettering = None;
                d.tool = Tool::Select;
            }
        } else if finish || (quick && accept) {
            match form.changes(d) {
                Ok(changes) if changes.is_empty() => *self = Self::default(),
                Ok(changes) => {
                    self.pending = Some(EditRequest {
                        destination: Default::default(),
                        source: self.source.clone(),
                        expected: self.version.expect("open sketch"),
                        changes,
                    })
                }
                Err(e) => d.message = e,
            }
        } else if accept {
            d.begin_step();
            form.place(d);
            self.lettering = None;
        }
    }
}

pub(super) fn canvas(
    form: &mut Option<Form>,
    ctx: &egui::Context,
    d: &Draft,
    camera: &Camera,
    region: PixelRect,
    clip: egui::Rect,
) {
    let Some(plane) = d.frame() else { return };
    let scale = ctx.pixels_per_point();
    let pixel = |pos: egui::Pos2| {
        let (x, y) = region.local((pos.x * scale, pos.y * scale));
        [f64::from(x), f64::from(y)]
    };
    if form.is_none()
        && d.tool == Tool::Select
        && !d.busy()
        && let Some(pos) = ctx.input(|i| {
            // A recent command click can count towards a triple click even
            // when only the last two presses were on the same outline.
            (i.pointer
                .button_double_clicked(egui::PointerButton::Primary)
                || i.pointer
                    .button_triple_clicked(egui::PointerButton::Primary))
            .then(|| i.pointer.interact_pos())
            .flatten()
        })
        && clip.contains(pos)
        && let Some(id) = geometry::selection(&d.state, camera, plane, pixel(pos), false, &[])
            .and_then(Selection::whole)
        && let Some(curve) = d.state.curves.iter().find(|c| c.id == id)
        && let SketchGeometry::Text { at, text } = &curve.geometry
    {
        *form = Some(Form::new(*at, d, Some((id, text))));
    }
    let Some(form) = form else { return };
    let Some(anchor) = form.anchor else { return };
    let screen = |p: P| {
        let [x, y] = geometry::screen(camera, plane, p)?;
        let (x, y) = region.window((x as f32, y as f32));
        Some(egui::pos2(x, y) / scale)
    };
    let Some(origin) = screen(anchor) else { return };
    let painter = ctx
        .layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("text preview"),
        ))
        .with_clip_rect(clip);
    let colour = if ctx.theme() == egui::Theme::Light {
        egui::Color32::from_rgb(0, 64, 158)
    } else {
        egui::Color32::from_rgb(255, 195, 82)
    };
    let angle = d
        .inputs
        .value(&form.fields.angle, d.inputs.angle(), None)
        .map_or(0., |e| e.value());
    let (sin, cos) = angle.sin_cos();
    let axis = screen(P {
        x: anchor.x + cos,
        y: anchor.y + sin,
    })
    .map(|point| (point - origin).normalized());
    let mut beyond = 0f32;
    let mut bottom = origin.y;
    if form.refresh(d).is_ok()
        && let Some(p) = &form.preview
    {
        for line in &p.lines {
            let points: Vec<_> = line.iter().copied().filter_map(screen).collect();
            for point in &points {
                bottom = bottom.max(point.y);
                if let Some(axis) = axis
                    && form.quick.is_some()
                {
                    beyond = beyond.max((*point - origin).dot(axis) + 10.);
                }
            }
            painter.line(points, egui::Stroke::new(1.6, colour));
        }
    }
    if let Some(axis) = axis {
        let start = if clip.shrink(10.).contains(origin + axis * (beyond + 58.)) {
            origin + axis * beyond
        } else {
            origin
        };
        let arrow = axis * 58.;
        let end = start + arrow;
        bottom = bottom.max(end.y);
        painter.arrow(start, arrow, egui::Stroke::new(2., colour));
        painter.circle_filled(start, 3., colour);
        if clip.shrink(10.).contains(end) {
            egui::Area::new(egui::Id::new("text rotation"))
                .order(egui::Order::Foreground)
                .fixed_pos(end - egui::vec2(10., 10.))
                .movable(false)
                .show(ctx, |ui| {
                    let (r, response) =
                        ui.allocate_exact_size(egui::vec2(20., 20.), egui::Sense::drag());
                    ui.painter()
                        .circle_stroke(r.center(), 8., egui::Stroke::new(1.5, colour));
                    if response.dragged()
                        && let Some(pos) = response.interact_pointer_pos()
                        && let Some(p) = geometry::point_on_plane(camera, pixel(pos), plane)
                    {
                        form.fields.angle =
                            shown((p.y - anchor.y).atan2(p.x - anchor.x), d.inputs.angle());
                    }
                    let lang = ferritecad_ui::Language::from_ui(ui);
                    response.on_hover_text(crate::language::tr!(lang, "Drag to rotate text"));
                });
        }
    }
    let x = if form.quick.is_some() {
        origin.x - 100.
    } else {
        origin.x
    };
    egui::Area::new(egui::Id::new("type sketch text"))
        .order(egui::Order::Foreground)
        .movable(false)
        .fixed_pos(egui::pos2(x, bottom + 20.))
        .constrain_to(clip)
        .show(ctx, |ui| {
            let lang = ferritecad_ui::Language::from_ui(ui);
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                let field = ui.add(
                    egui::TextEdit::multiline(&mut form.fields.string)
                        .hint_text(crate::language::tr!(lang, "Type text"))
                        .desired_rows(1)
                        .desired_width(188.),
                );
                if form.focus {
                    field.request_focus();
                    form.focus = false;
                }
                if field.changed() {
                    ctx.request_repaint();
                }
            });
        });
}
