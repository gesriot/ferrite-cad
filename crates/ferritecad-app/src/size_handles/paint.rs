// SPDX-License-Identifier: MIT
use super::{
    Anchor, Arrow, Editor, Field, Request,
    geometry::{middle, shifted},
};
use egui::{Color32, Rect, Stroke, pos2, vec2};
use ferritecad_viewport::{Camera, PixelRect, RenderSnapshot, Visibility};

pub(crate) struct View<'a> {
    pub camera: &'a Camera,
    pub region: PixelRect,
    pub scene: &'a crate::workspace::Scene<'a>,
    pub input: (&'a RenderSnapshot, &'a Visibility),
    pub preview: Option<(&'a RenderSnapshot, &'a Visibility)>,
    pub request: Option<&'a Request>,
}

const INK: Color32 = Color32::from_rgb(19, 31, 44);
const GOLD: Color32 = Color32::from_rgb(255, 195, 54);
const AXES: [Color32; 3] = [
    Color32::from_rgb(255, 111, 92),
    Color32::from_rgb(132, 232, 122),
    Color32::from_rgb(95, 190, 255),
];

impl Editor {
    pub(crate) fn paint_sizes(
        &mut self,
        ctx: &egui::Context,
        view: View<'_>,
    ) -> Option<(usize, [f32; 3])> {
        let mut h = std::mem::take(&mut self.handles);
        h.arrows.clear();
        let mut translation = None;
        if self.operation_open() && !self.preview.whole {
            let origin = pos2(view.region.x() as f32, view.region.y() as f32);
            let scale = ctx.pixels_per_point();
            let clip = Rect::from_min_size(
                origin / scale,
                vec2(view.region.width() as f32, view.region.height() as f32) / scale,
            );
            let painter = ctx
                .layer_painter(egui::LayerId::background())
                .with_clip_rect(clip);
            // Blind distances already have an axial handle. Through cuts
            // and face limits need an arrow without a draggable dimension.
            if let Some(axis) = self
                .holes
                .direction_only()
                .or_else(|| self.boss.direction_only())
                .or_else(|| self.sweeps.direction_only())
                && let Some((base, rate)) = axis.line(
                    view.camera,
                    view.input.0,
                    view.input.1,
                    view.scene,
                    &mut h.face,
                )
                && let Some([x, y]) = view.camera.project_point(base)
                && let Some([u, v]) = view.camera.project_point(shifted(base, rate, 1.))
            {
                let start = (origin + vec2(x as f32, y as f32)) / scale;
                let mut dir = vec2((u - x) as f32, (v - y) as f32);
                if dir.length() * view.camera.world_per_pixel() < 0.08 {
                    let eye = view.camera.eye();
                    let target = view.camera.target();
                    let dot = (0..3)
                        .map(|j| rate[j] * f64::from(eye[j] - target[j]))
                        .sum::<f64>();
                    dir = vec2(0., -dot.signum() as f32);
                }
                for stroke in [Stroke::new(5., INK), Stroke::new(2.5, GOLD)] {
                    painter.arrow(start, dir.normalized() * 48., stroke);
                }
            }
            let mut labels = Vec::new();
            let row = self.shells.row();
            if let Some(r) = row {
                for i in 0..r.count {
                    let point = shifted(r.start, r.along, i as f64 * r.pitch);
                    if let Some([x, y]) = view.camera.project_point(point) {
                        let at = (origin + vec2(x as f32, y as f32)) / scale;
                        painter.circle(at, 4.5, AXES[2], Stroke::new(1.5, INK));
                    }
                }
            }
            let pipe = self.pipe.arrows();
            let count = if self.pipe.active() { 5 } else { 3 };
            for (slot, pipe_arrow) in pipe.into_iter().take(count).enumerate() {
                let Some(f) = self.field(slot) else { continue };
                let active = h.drag.as_ref().filter(|d| d.arrow.slot == slot);
                let mut color = GOLD;
                let numeric = f.number();
                let (base, rate) = if let Anchor::Snap(i) = f.anchor {
                    let Some(r) = row else { continue };
                    match i {
                        0 => (shifted(r.start, r.up, numeric.unwrap_or_default()), r.up),
                        1 => {
                            color = AXES[2];
                            (r.start, r.along)
                        }
                        _ => {
                            color = AXES[1];
                            (shifted(r.start, r.along, r.pitch), r.along)
                        }
                    }
                } else if matches!(
                    f.anchor,
                    Anchor::Pipe(_) | Anchor::LocalBend(_) | Anchor::Station(..)
                ) {
                    let Some(pair) = pipe_arrow else { continue };
                    if let Anchor::Station(_, axis) = f.anchor {
                        color = AXES[axis];
                    }
                    pair
                } else if let Anchor::Move(body, axis) = f.anchor {
                    // An unchanged saved Move has no trial yet. Its accepted
                    // body is the starting picture for a sampled drag.
                    let ((snapshot, visible), i) = match (view.preview, h.moving) {
                        (Some(picture), Some(i))
                            if h.drag.is_some() || h.ready.as_deref() == view.request =>
                        {
                            (picture, i)
                        }
                        (None, _) if view.request.is_none() || h.dragging() => {
                            let Some(i) = super::geometry::body_index(view.scene, body) else {
                                continue;
                            };
                            (view.input, i)
                        }
                        _ => continue,
                    };
                    if !visible.shows(i, snapshot) {
                        continue;
                    }
                    let Some(bounds) = snapshot.pick_of(i).and_then(|id| snapshot.bounds_of(id))
                    else {
                        continue;
                    };
                    let mut center = middle(bounds);
                    if let Some(d) = &h.drag
                        && d.frozen.is_some()
                        && let Anchor::Move(_, j) = d.arrow.anchor
                    {
                        let mut shift = [0.; 3];
                        shift[j] = d.offset;
                        center[j] += f64::from(d.offset);
                        translation = Some((i, shift));
                    }
                    color = AXES[axis];
                    let mut axis_vector = [0.; 3];
                    axis_vector[axis] = 1.;
                    (center, axis_vector)
                } else {
                    let Some((p, v)) = f.anchor.line(
                        view.camera,
                        view.input.0,
                        view.input.1,
                        view.scene,
                        &mut h.face,
                    ) else {
                        continue;
                    };
                    (shifted(p, v, numeric.unwrap_or(0.)), v)
                };
                let project = |p| {
                    view.camera
                        .project_point(p)
                        .map(|[x, y]| origin + vec2(x as f32, y as f32))
                };
                let (Some(mut at), Some(end)) = (project(base), project(shifted(base, rate, 1.)))
                else {
                    continue;
                };
                let mut per_mm = end - at;
                if per_mm.length() * view.camera.world_per_pixel() < 0.08 {
                    if matches!(f.anchor, Anchor::Move(..)) {
                        continue;
                    }
                    // End-on views have no projected normal. Use a vertical ruler.
                    let sign = (0..3)
                        .map(|j| {
                            rate[j] * f64::from(view.camera.eye()[j] - view.camera.target()[j])
                        })
                        .sum::<f64>()
                        .signum() as f32;
                    let factor = rate.iter().map(|x| x * x).sum::<f64>().sqrt() as f32;
                    per_mm = vec2(0., -sign * factor / view.camera.world_per_pixel());
                    if !matches!(
                        f.anchor,
                        Anchor::Station(..)
                            | Anchor::LocalBend(_)
                            | Anchor::Pipe(_)
                            | Anchor::Snap(_)
                    ) {
                        at += per_mm * numeric.unwrap_or_default() as f32;
                    }
                }
                // Keep the slide and pitch heads on opposite sides of the row.
                let side = if f.anchor == Anchor::Snap(1) { -1. } else { 1. };
                if let Some(d) = active {
                    per_mm = d.arrow.per_mm;
                    at =
                        d.arrow.head + per_mm * d.offset - per_mm.normalized() * side * 48. * scale;
                }
                let mut a = Arrow {
                    slot,
                    anchor: f.anchor,
                    head: at + per_mm.normalized() * side * 48. * scale,
                    per_mm,
                    scale,
                };
                if !a.head.is_finite() || clip.width().min(clip.height()) < 36. {
                    continue;
                }
                a.head = clip.shrink(14.).clamp(a.head / scale) * scale;
                let hot = active.is_some()
                    || ctx
                        .pointer_hover_pos()
                        .is_some_and(|p| p.distance(a.head / scale) <= 12.);
                let editable = numeric.is_some();
                let color = if !editable {
                    Color32::LIGHT_GRAY
                } else if hot {
                    Color32::WHITE
                } else {
                    color
                };
                a.draw(&painter, &f, color, editable, hot, &mut labels);
                if editable {
                    h.arrows.push(a);
                }
            }
        } else {
            h.drag = None;
        }
        self.handles = h;
        translation
    }
}

impl Arrow {
    fn draw(
        &self,
        p: &egui::Painter,
        f: &Field<'_>,
        color: Color32,
        editable: bool,
        hot: bool,
        labels: &mut Vec<Rect>,
    ) {
        let head = self.head / self.scale;
        let dir = self.per_mm.normalized()
            * if self.anchor == Anchor::Snap(1) {
                -1.
            } else {
                1.
            };
        for stroke in [Stroke::new(5., INK), Stroke::new(2.5, color)] {
            p.arrow(head - dir * 44., dir * 36., stroke);
        }
        p.circle(
            head,
            6.,
            if editable { color } else { INK },
            Stroke::new(1.5, if editable { INK } else { color }),
        );
        let lang = ferritecad_ui::Language::of(p.ctx());
        let label = if editable {
            let mut value = ferritecad_types::display_value(f.number().unwrap_or_default(), f.unit);
            if matches!(f.anchor, Anchor::Snap(_)) {
                // Keep ray and mesh noise out of the label. The position fields
                // retain the exact values used to meet the wall plane.
                let places = (3. + f.unit.per_base_unit().log10()).round() as i32;
                let scale = 10_f64.powi(places);
                value = (value * scale).round() / scale + 0.;
            }
            format!("{}  {value} {}", f.label.get(lang), f.unit)
        } else if hot {
            ferritecad_ui::Text::new(
                "Formula · Edit the field to change it",
                "Формула · Измените значение в поле",
            )
            .get(lang)
            .into()
        } else {
            let formula = ferritecad_ui::Text::new("Formula", "Формула").get(lang);
            format!("{} · {formula}", f.label.get(lang))
        };
        let galley = p.layout(label, egui::FontId::proportional(13.), color, 190.);
        let size = galley.size() + vec2(12., 6.);
        let clip = p.clip_rect().shrink(3.);
        let side = if dir.x < 0. { -1. } else { 1. };
        let center = head + vec2(side * (13. + size.x * 0.5), 0.);
        let mut rect = Rect::from_center_size(center, size);
        for offset in [0., 1., -1., 2., -2.] {
            let at = center + vec2(0., offset * (size.y + 3.)) - size * 0.5;
            rect = Rect::from_min_size(at.min(clip.max - size).max(clip.min), size);
            if labels.iter().all(|other| !rect.intersects(*other)) {
                break;
            }
        }
        labels.push(rect);
        p.rect_filled(rect, 4., INK);
        p.galley(rect.min + vec2(6., 3.), galley, color);
    }
}
