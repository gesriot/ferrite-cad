// SPDX-License-Identifier: MIT
//! Bound the work on a redraw to one texture and four captions, including
//! sheets with hundreds of thousands of segments. All distances are sheet mm.
use super::*;
use egui::{Color32, ColorImage};
use ferritecad_jobs::drawing::LineKind;

pub(super) fn image(sheet: &Drawing, context: &OperationContext) -> Result<ColorImage> {
    let scale = 1600. / sheet.size[0];
    let mut image = ColorImage::filled(
        [1600, (sheet.size[1] * scale).ceil() as usize],
        Color32::WHITE,
    );
    for stroke in sheet.views.iter().flat_map(|v| &v.strokes) {
        context.check_cancelled()?;
        use LineKind::*;
        let pattern: &[f64] = match stroke.kind {
            Hidden | SmoothHidden => &[2., 1.],
            Center => &[6., 1., 1., 1.],
            Visible | Smooth | Thread => &[],
        };
        let ink = match stroke.kind {
            Smooth | SmoothHidden | Thread => Color32::from_gray(110),
            Center => Color32::from_gray(68),
            _ => Color32::from_rgb(20, 25, 28),
        };
        let mut phase = 0usize;
        let mut remaining = pattern.first().copied().unwrap_or(f64::INFINITY);
        for pair in stroke.points.windows(2) {
            let [x, y] = pair[0];
            let dx = pair[1][0] - x;
            let dy = pair[1][1] - y;
            let length = dx.hypot(dy);
            let steps = (length * scale * 2.).ceil().max(1.) as usize;
            for step in 0..steps {
                if phase.is_multiple_of(2) {
                    let t = step as f64 / steps as f64;
                    let i = ((x + dx * t) * scale) as usize;
                    let j = ((y + dy * t) * scale) as usize;
                    if i < image.size[0] && j < image.size[1] {
                        image[(i, j)] = ink;
                        if stroke.kind == Visible {
                            let next = if dx.abs() >= dy.abs() {
                                (i, j + 1)
                            } else {
                                (i + 1, j)
                            };
                            if next.0 < image.size[0] && next.1 < image.size[1] {
                                image[next] = ink;
                            }
                        }
                    }
                }
                remaining -= length / steps as f64;
                if remaining <= 0. {
                    phase = (phase + 1) % pattern.len();
                    remaining += pattern[phase];
                }
            }
        }
    }
    Ok(image)
}

pub(super) fn paint(
    painter: &egui::Painter,
    rect: egui::Rect,
    sheet: &Drawing,
    texture: &egui::TextureHandle,
) {
    painter.image(
        texture.id(),
        rect,
        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
        Color32::WHITE,
    );
    for view in &sheet.views {
        let [x, y] = view.caption;
        let pos = rect.min
            + egui::vec2(
                rect.width() * (x / sheet.size[0]) as f32,
                rect.height() * (y / sheet.size[1]) as f32,
            );
        painter.text(
            pos,
            egui::Align2::CENTER_CENTER,
            view.name(),
            egui::FontId::proportional(11.),
            Color32::BLACK,
        );
    }
}
