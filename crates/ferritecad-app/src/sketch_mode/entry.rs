// SPDX-License-Identifier: MIT
//! Keep typed dimensions and their geometry in one undoable placement.
use super::{Draft, Pending, Tool, geometry::polar, profiles, shapes};
use ferritecad_document::{
    Expression, Point2, SketchConstraintRule as Rule, SketchGeometry as G, SketchProfile,
    SketchRectangle,
};

#[derive(Default, Debug)]
pub(super) struct Fields {
    pending: Option<Pending>,
    text: [String; 2],
}

fn labels(d: &Draft, lang: ferritecad_ui::Language) -> Vec<&'static str> {
    use crate::language::tr;
    match d.pending {
        Some(Pending::Picks(_)) if d.tool == Tool::Ellipse => {
            vec![tr!(lang, "Semi-a"), tr!(lang, "Semi-b")]
        }
        Some(Pending::Line { .. }) if d.tool == Tool::Line => vec![tr!(lang, "Length")],
        Some(Pending::Rectangle(_)) if d.tool == Tool::ThreePointRectangle => vec![],
        Some(Pending::Rectangle(_) | Pending::RectangleEdge { .. }) => {
            vec![tr!(lang, "Width"), tr!(lang, "Height")]
        }
        Some(
            Pending::Circle(_)
            | Pending::Arc {
                second: Some(_), ..
            },
        ) => vec![tr!(lang, "Radius")],
        Some(Pending::Profile(_)) if d.tool == Tool::Slot => {
            vec![tr!(lang, "Centers"), tr!(lang, "Width")]
        }
        _ => vec![],
    }
}

impl Fields {
    pub fn panel(&mut self, ui: &mut egui::Ui, draft: &mut Draft, cursor: Option<Point2>) -> bool {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let labels = labels(draft, lang);
        let focus = self.pending != draft.pending;
        if focus {
            self.pending = draft.pending.clone();
            self.text = Default::default();
        }
        if labels.is_empty() {
            return false;
        }
        if ui.is_enabled()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            draft.escape();
            self.pending = None;
            return false;
        }
        ui.small(if labels.len() > 1 {
            tr!(lang, "Type a size · Tab for next · Enter to place")
        } else {
            tr!(lang, "Type a size · Enter to place")
        });
        let mut enter = false;
        for (i, label) in labels.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.add_sized(
                    [105., 18.],
                    egui::Label::new(format!("{label} ({})", draft.units.length_unit())),
                );
                let input = ui.add(ferritecad_ui::number(
                    egui::TextEdit::singleline(&mut self.text[i])
                        .desired_width(80.)
                        .interactive(ui.is_enabled()),
                ));
                if focus && i == 0 && ui.is_enabled() {
                    input.request_focus();
                }
                enter |= input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            });
        }
        if ui.is_enabled()
            && (enter
                || (draft.tool.is_rectangle() && ui.button(tr!(lang, "Place rectangle")).clicked()))
        {
            let at = cursor.unwrap_or_else(|| anchor(draft).expect("placing"));
            draft.enter_sizes(&self.text, at);
            if draft.pending != self.pending || draft.busy() {
                self.pending = None;
                return true;
            }
        }
        false
    }

    pub fn caption(
        &self,
        d: &Draft,
        cursor: Point2,
        lang: ferritecad_ui::Language,
    ) -> Option<String> {
        let a = anchor(d)?;
        let mut values = [(cursor.x - a.x).hypot(cursor.y - a.y), 0.];
        if let Some(Pending::Picks(points)) = &d.pending
            && d.tool == Tool::Ellipse
        {
            if let Some(&b) = points.get(1) {
                values = [
                    (b.x - a.x).hypot(b.y - a.y),
                    super::ways::second_axis(a, b, cursor),
                ];
            }
        } else if let Some(Pending::RectangleEdge { first, end }) = d.pending {
            values = [
                (end.x - first.x).hypot(end.y - first.y),
                SketchRectangle::height(first, end, cursor).ok()?,
            ];
        } else if d.tool.is_rectangle() {
            let scale = if d.tool == Tool::CenterRectangle {
                2.
            } else {
                1.
            };
            values = [(cursor.x - a.x) * scale, (cursor.y - a.y) * scale];
        }
        if let Some(Pending::Arc {
            first,
            second: Some(second),
        }) = d.pending
        {
            values[0] = match shapes::arc(d.tool, first, second, cursor, lang) {
                Ok((G::Arc { radius, .. }, _)) => radius,
                _ => 0.,
            };
        }
        let unit = d.units.length_unit();
        let labels = labels(d, lang);
        if d.tool == Tool::ThreePointRectangle && matches!(d.pending, Some(Pending::Rectangle(_))) {
            return Some(format!(
                "{} {:.3} {unit}",
                crate::language::tr!(lang, "Width"),
                (cursor.x - a.x).hypot(cursor.y - a.y) / unit.per_base_unit()
            ));
        }
        if labels.is_empty() {
            return None;
        }
        Some(
            labels
                .iter()
                .enumerate()
                .map(|(i, label)| {
                    let value = if self.pending == d.pending && !self.text[i].is_empty() {
                        self.text[i].clone()
                    } else if i == 1 && (d.tool == Tool::Slot || (d.tool == Tool::Ellipse && matches!(d.pending, Some(Pending::Picks(ref picks)) if picks.len()==1))) {
                        "…".into()
                    } else {
                        format!("{:.3} {unit}", values[i] / unit.per_base_unit())
                    };
                    format!("{label} {value}")
                })
                .collect::<Vec<_>>()
                .join(" · "),
        )
    }
}

fn anchor(d: &Draft) -> Option<Point2> {
    match d.pending {
        Some(Pending::Picks(ref p)) => p.first().copied(),
        Some(Pending::Line { last, .. }) => Some(last),
        Some(
            Pending::Circle(p)
            | Pending::Profile(p)
            | Pending::Rectangle(p)
            | Pending::RectangleEdge { first: p, .. }
            | Pending::Arc { first: p, .. },
        ) => Some(p),
        _ => None,
    }
}

impl Draft {
    pub(super) fn enter_sizes(&mut self, text: &[String; 2], cursor: Point2) {
        if let Err(message) = self.try_sizes(text, cursor) {
            self.message = message;
        }
    }

    fn try_sizes(&mut self, text: &[String; 2], cursor: Point2) -> Result<(), String> {
        use crate::language::tr;
        let lang = self.lang;
        let a = anchor(self).ok_or_else(|| tr!(lang, "Pick the first point."))?;
        let (dx, dy) = (cursor.x - a.x, cursor.y - a.y);
        let read = |i: usize, negative: bool| -> Result<(Expression, f64), String> {
            let raw = text[i].trim();
            let sign = if raw.starts_with('-') || (!raw.starts_with('+') && negative) {
                -1.
            } else {
                1.
            };
            let raw = raw.strip_prefix(['-', '+']).unwrap_or(raw);
            let unit = self.units.length_unit();
            let size = if ferritecad_eval::solver_available() {
                self.inputs.value(raw, unit, None)
            } else {
                crate::quantity::number(raw, unit).and_then(Expression::constant)
            }
            .map_err(|e| e.to_string())?;
            let n = size.value();
            ferritecad_document::LineLengthMm::new(n).map_err(|e| e.to_string())?;
            Ok((size, sign * n))
        };
        if let Some(Pending::Picks(points)) = &self.pending
            && self.tool == Tool::Ellipse
        {
            let end = points.get(1).copied().unwrap_or(cursor);
            let dir = (end.y - a.y).atan2(end.x - a.x);
            let first = if points.len() == 2 && text[0].trim().is_empty() {
                Expression::constant((end.y - a.y).hypot(end.x - a.x)).map_err(|e| e.to_string())?
            } else {
                let (size, n) = read(0, false)?;
                if n <= 0. {
                    return Err(tr!(lang, "Enter positive semi-axes.").into());
                }
                size
            };
            let (second, n) = read(1, false)?;
            if n <= 0. {
                return Err(tr!(lang, "Enter positive semi-axes.").into());
            }
            self.method_place(
                G::Ellipse {
                    center: a,
                    semi_a: first.value(),
                    semi_b: n,
                    angle: dir,
                    trim: None,
                },
                Some([first, second]),
            );
            return Ok(());
        }
        let (size, n) = if let Some(Pending::RectangleEdge { first, end }) = self.pending
            && text[0].trim().is_empty()
        {
            let width = (end.x - first.x).hypot(end.y - first.y);
            (
                Expression::constant(width).map_err(|e| e.to_string())?,
                width,
            )
        } else {
            read(
                0,
                matches!(self.tool, Tool::Rectangle | Tool::CenterRectangle) && dx < 0.,
            )?
        };
        if n < 0.
            && matches!(
                self.tool,
                Tool::Circle | Tool::ThreePointArc | Tool::CenterArc
            )
        {
            return Err(tr!(lang, "Enter a positive radius.").into());
        }
        let direction = if dx == 0. && dy == 0. {
            0.
        } else {
            dy.atan2(dx)
        };
        match self.pending {
            Some(Pending::RectangleEdge { first, end }) => {
                let signed =
                    SketchRectangle::height(first, end, cursor).map_err(|e| e.to_string())?;
                let (height, h) = read(1, signed < 0.)?;
                let width = (end.x - first.x).hypot(end.y - first.y);
                let end = Point2 {
                    x: first.x + (end.x - first.x) * n / width,
                    y: first.y + (end.y - first.y) * n / width,
                };
                let shape = SketchRectangle::from_side(first, end, h).map_err(|e| e.to_string())?;
                self.rectangle(shape, Some([size, height]));
            }
            Some(Pending::Rectangle(_)) => {
                let (height, h) = read(1, dy < 0.)?;
                let scale = if self.tool == Tool::CenterRectangle {
                    0.5
                } else {
                    1.
                };
                let opposite = Point2 {
                    x: a.x + n * scale,
                    y: a.y + h * scale,
                };
                self.rectangle(
                    shapes::rectangle(self.tool, a, opposite),
                    Some([size, height]),
                );
            }
            Some(Pending::Line { .. }) => self.line(polar(a, n, direction), Some(size)),
            Some(Pending::Circle(_)) => self.add_sized(
                G::Circle {
                    center: a,
                    radius: size.value(),
                },
                Some(size),
            ),
            Some(Pending::Profile(_)) if self.tool == Tool::Slot => {
                let (width, w) = read(1, false)?;
                let mut profile =
                    SketchProfile::slot(a, polar(a, n, direction), w).map_err(|e| e.to_string())?;
                for c in &mut profile.constraints {
                    match &mut c.rule {
                        Rule::Distance { distance, .. } => *distance = size.clone(),
                        Rule::PointLineDistance { distance, .. } => *distance = width.clone(),
                        _ => {}
                    }
                }
                profiles::Fields::place(self, profile);
            }
            Some(Pending::Arc {
                second: Some(b), ..
            }) => {
                let radius = size.value();
                let (start, through) = if self.tool == Tool::CenterArc {
                    (
                        polar(a, radius, (b.y - a.y).atan2(b.x - a.x)),
                        polar(a, radius, direction),
                    )
                } else {
                    // The cursor selects the side of the chord. Use the
                    // rationalized sagitta for shallow arcs.
                    let (u, v) = (b.x - a.x, b.y - a.y);
                    let chord = u.hypot(v);
                    let half = chord * 0.5;
                    if radius < half {
                        return Err(tr!(lang, "Radius must span the chord.").into());
                    }
                    let side = if u * dy - v * dx < 0. { -1. } else { 1. };
                    let h =
                        side * half * half / (radius + ((radius - half) * (radius + half)).sqrt());
                    (
                        b,
                        Point2 {
                            x: a.x + u * 0.5 - v * h / chord,
                            y: a.y + v * 0.5 + u * h / chord,
                        },
                    )
                };
                let (geometry, ends) = shapes::arc(self.tool, a, start, through, lang)?;
                self.place_arc(geometry, ends, Some(size));
            }
            _ => return Err(tr!(lang, "Pick a direction first.").into()),
        }
        Ok(())
    }
}

pub(super) fn hint(painter: &egui::Painter, pos: egui::Pos2, caption: String) {
    let text = painter.layout_no_wrap(
        caption,
        egui::FontId::proportional(13.),
        egui::Color32::WHITE,
    );
    let clip = painter.clip_rect().shrink(5.);
    let at = (pos + egui::vec2(16., 18.))
        .min(clip.max - text.size())
        .max(clip.min);
    painter.rect_filled(
        egui::Rect::from_min_size(at, text.size()).expand(4.),
        3.,
        egui::Color32::from_black_alpha(222),
    );
    painter.galley(at, text, egui::Color32::WHITE);
}

#[derive(Debug)]
pub(super) struct Inline {
    id: ferritecad_types::StableEntityId,
    value: String,
    focus: bool,
}
pub(super) fn inline(
    field: &mut Option<Inline>,
    ctx: &egui::Context,
    d: &mut Draft,
    labels: &[(ferritecad_types::StableEntityId, [[f64; 2]; 2])],
    at: impl Fn([f64; 2]) -> egui::Pos2,
    clip: egui::Rect,
) {
    if d.tool != Tool::Select || d.busy() || !ferritecad_eval::solver_available() {
        *field = None;
        return;
    }
    let rect = |[a, b]: [[f64; 2]; 2]| egui::Rect::from_min_max(at(a), at(b));
    if let Some(pos) = ctx.input(|i| {
        i.pointer
            .button_double_clicked(egui::PointerButton::Primary)
            .then(|| i.pointer.interact_pos())
            .flatten()
    }) && let Some(&(id, _)) = labels.iter().rev().find(|(_, r)| rect(*r).contains(pos))
        && let Some(c) = d.state.constraints.iter().find(|c| c.id == id)
        && let Some((_, expr)) = super::draft::dimension(c)
    {
        *field = Some(Inline {
            id,
            value: super::rules::text(expr, d.units, d.state.diameters.contains(&id), &c.rule),
            focus: true,
        });
    }
    let Some(edit) = field else {
        return;
    };
    let Some((_, r)) = labels.iter().find(|(id, _)| *id == edit.id) else {
        *field = None;
        return;
    };
    let response = egui::Area::new(egui::Id::new(("edit dimension", edit.id)))
        .fixed_pos(rect(*r).min)
        .movable(false)
        .constrain_to(clip)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            let mut out = egui::TextEdit::singleline(&mut edit.value)
                .desired_width(112.)
                .show(ui);
            if edit.focus {
                out.response.request_focus();
                out.state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::two(
                        egui::text::CCursor::new(0),
                        egui::text::CCursor::new(edit.value.chars().count()),
                    )));
                out.state.store(ctx, out.response.id);
                edit.focus = false;
            }
            out.response
        })
        .inner;
    if response.lost_focus() {
        if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            d.set_value(edit.id, &edit.value);
            if !d.message.is_empty() {
                edit.focus = true;
                return;
            }
        }
        *field = None;
    }
}
