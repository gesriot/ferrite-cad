// SPDX-License-Identifier: MIT
//! Use the same repair mark in a sketch draft and on the accepted drawing.
use egui::{Color32, Pos2, Stroke};
use ferritecad_document::{Point2, SketchCurve, SketchUnits};
use ferritecad_eval::ProfileMark;
use ferritecad_kernel::SketchPlane;

#[derive(Debug, Default)]
pub(super) struct Cache {
    drawing: Vec<SketchCurve>,
    mark: Option<ProfileMark>,
    open_path: bool,
}

impl Cache {
    pub fn new(open_path: bool) -> Self {
        Self {
            open_path,
            ..Self::default()
        }
    }
    pub fn locate(&mut self, curves: &[SketchCurve]) -> Option<ProfileMark> {
        if self.drawing != curves {
            self.drawing = curves.to_vec();
            self.mark = ProfileMark::locate(curves);
        }
        self.mark.filter(|m| !intentional(*m, self.open_path))
    }
}

pub(crate) fn intentional(mark: ProfileMark, open_path: bool) -> bool {
    open_path && matches!(mark, ProfileMark::Gap(..))
}

const WARNING: Color32 = Color32::from_rgb(255, 176, 68);

pub(crate) fn link(ui: &mut egui::Ui, mark: ProfileMark, units: SketchUnits) -> bool {
    ui.link(egui::RichText::new(mark.label(units)).color(ui.visuals().warn_fg_color))
        .on_hover_text("Zoom to the profile problem")
        .clicked()
}

pub(crate) fn zoom(
    input: &mut ferritecad_ui::ViewportInput,
    plane: SketchPlane,
    mark: ProfileMark,
) {
    let (a, b) = mark.points();
    let (o, x, y) = (plane.origin(), plane.x_axis(), plane.y_axis());
    let u = (a.x + b.x) * 0.5;
    let v = (a.y + b.y) * 0.5;
    let center = [
        o.x + u * x.x + v * y.x,
        o.y + u * x.y + v * y.y,
        o.z + u * x.z + v * y.z,
    ];
    let radius = if a == b {
        1.
    } else {
        (a.x - b.x).hypot(a.y - b.y).max(0.0001)
    };
    let n = plane.normal();
    input.look_along(
        [n.x as f32, n.y as f32, n.z as f32],
        [y.x as f32, y.y as f32, y.z as f32],
    );
    let _ = input.frame((
        center.map(|v| (v - radius) as f32),
        center.map(|v| (v + radius) as f32),
    ));
}

pub(crate) fn paint(
    painter: &egui::Painter,
    mark: ProfileMark,
    units: SketchUnits,
    at: impl Fn(Point2) -> Option<Pos2>,
) {
    let (a, b) = mark.points();
    let (Some(a), Some(b)) = (at(a), at(b)) else {
        return;
    };
    let stroke = Stroke::new(2., WARNING);
    if a != b {
        painter.line_segment([a, b], stroke);
        painter.circle_stroke(b, 6., stroke);
    }
    painter.circle_stroke(a, 6., stroke);
    let mid = a.lerp(b, 0.5);
    if painter.clip_rect().contains(mid) {
        let label =
            painter.layout_no_wrap(mark.label(units), egui::FontId::proportional(13.), WARNING);
        let rect = egui::Rect::from_center_size(mid - egui::vec2(0., 20.), label.size());
        let clip = painter.clip_rect().shrink(6.);
        let min = rect
            .min
            .max(clip.min)
            .min((clip.max - rect.size()).max(clip.min));
        let rect = egui::Rect::from_min_size(min, rect.size());
        painter.rect_filled(rect.expand(4.), 3., Color32::from_black_alpha(230));
        painter.galley(rect.min, label, WARNING);
    }
}

/// Trace the reported curve and print its sketch label on the stroke.
pub(super) fn highlight<'a>(
    painter: &egui::Painter,
    strokes: impl Iterator<Item = (Vec<Pos2>, &'a str)>,
) {
    let mut labels = Vec::new();
    for (points, name) in strokes {
        if points.len() < 2 {
            continue;
        }
        let mid = points[points.len() / 2 - 1].lerp(points[points.len() / 2], 0.5);
        let ink = Color32::from_rgb(235, 84, 44);
        painter.add(egui::Shape::line(points, (3.5, ink)));
        if painter.clip_rect().contains(mid) {
            labels.push((mid, name));
        }
    }
    let mut occupied: Vec<egui::Rect> = Vec::new();
    for (mid, name) in labels {
        let label =
            painter.layout_no_wrap(name.into(), egui::FontId::proportional(12.), Color32::WHITE);
        let mut rect = egui::Rect::from_center_size(mid, label.size());
        // Reversed duplicates share a midpoint. Stack their callouts
        // towards the middle of the viewport so both numbers stay legible.
        let direction = (painter.clip_rect().center().y - mid.y).signum();
        let step = egui::vec2(0., direction * (label.size().y + 9.));
        while occupied
            .iter()
            .any(|other| other.intersects(rect.expand(4.)))
        {
            rect = rect.translate(step);
        }
        occupied.push(rect.expand(3.));
        painter.rect_filled(rect.expand(3.), 3., Color32::from_rgb(136, 47, 23));
        painter.galley(rect.min, label, Color32::WHITE);
    }
}

pub(crate) fn witnesses(
    painter: &egui::Painter,
    drawing: &ferritecad_scene::SketchPresentation,
    sketch: &ferritecad_document::Sketch,
    ids: &[ferritecad_types::StableEntityId],
    units: SketchUnits,
    project: impl Fn(Point2) -> Option<Pos2>,
) {
    let labels = ferritecad_document::SketchLabels::new(sketch, units);
    highlight(
        painter,
        drawing
            .curves()
            .iter()
            .filter(|c| ids.contains(&c.id()))
            .map(|curve| {
                let points = super::outline::stroke(curve.geometry(), 96)
                    .into_iter()
                    .filter_map(&project)
                    .collect();
                (points, labels.curve(curve.id()))
            }),
    );
}
