// SPDX-License-Identifier: MIT
//! Draw geometric signs directly so the set works with every UI font.
use egui::{Color32, Painter, Rect, Stroke, StrokeKind, vec2};
use ferritecad_document::SketchConstraintRule as R;

pub(super) fn paint(p: &Painter, rect: Rect, rule: &R, (border, ink): (Stroke, Color32)) {
    p.rect(
        rect,
        3.,
        Color32::from_rgba_premultiplied(34, 24, 58, 225),
        border,
        StrokeKind::Inside,
    );
    let scale = (rect.width() / 12.).min(1.);
    let at = |x, y| rect.center() + vec2(x, y) * scale;
    let pen = Stroke::new(1.35 * scale, ink);
    let line = |x, y, u, v| {
        p.line_segment([at(x, y), at(u, v)], pen);
    };
    let dot = |x, y| {
        p.circle_filled(at(x, y), 1.65 * scale, ink);
    };
    match rule {
        R::Horizontal { .. } => line(-4., 0., 4., 0.),
        R::Vertical { .. } => line(0., -4., 0., 4.),
        R::Coincident { .. } => {
            p.circle_stroke(rect.center(), 4. * scale, pen);
            dot(0., 0.);
        }
        R::Tangent(_) => {
            p.circle_stroke(at(0., -1.), 3. * scale, pen);
            line(-4., 2., 4., 2.);
        }
        R::PointOnCurve { .. } => {
            line(-4., 3., 4., -3.);
            dot(0., 0.);
        }
        R::Midpoint { .. } => {
            line(-4., 3., 0., -4.);
            line(0., -4., 4., 3.);
            line(-4., 3., 4., 3.);
        }
        R::Fixed { .. } => {
            p.rect_stroke(
                Rect::from_center_size(at(0., 1.5), vec2(7., 5.) * scale),
                1.,
                pen,
                StrokeKind::Middle,
            );
            line(-2., -1., -2., -4.);
            line(-2., -4., 2., -4.);
            line(2., -4., 2., -1.);
        }
        R::Parallel { .. } => {
            line(-4., 4., 0., -4.);
            line(0., 4., 4., -4.);
        }
        R::Perpendicular { .. } => {
            line(-4., 3., 4., 3.);
            line(0., 3., 0., -4.);
        }
        R::EqualLength { .. } => {
            line(-4., -2., 4., -2.);
            line(-4., 2., 4., 2.);
        }
        R::Collinear { .. } => {
            line(-4., 4., -1., 1.);
            line(1., -1., 4., -4.);
        }
        R::Symmetric { .. } => {
            line(0., -4., 0., 4.);
            dot(-3., 0.);
            dot(3., 0.);
        }
        _ => {}
    }
}
