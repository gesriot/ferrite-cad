// SPDX-License-Identifier: MIT
//! Shared constraint marker and dimension ink for both sketch editors.
use super::dimension;
const SELECTED_COLOUR: egui::Color32 = egui::Color32::from_rgb(90, 175, 255);
const HOVER_COLOUR: egui::Color32 = egui::Color32::LIGHT_YELLOW;
const LABEL_COLOUR: egui::Color32 = egui::Color32::from_rgb(130, 220, 230);
const MARKER_COLOUR: egui::Color32 = egui::Color32::from_rgb(210, 180, 255);
const MARKER_FILL: egui::Color32 = egui::Color32::from_rgba_premultiplied(34, 24, 58, 225);
pub(crate) const LABEL_FONT: f32 = 11.;

/// A selected marker or dimension keeps its blue border under the pointer.
pub(crate) fn label_style(chosen: bool, hot: bool, marker: bool) -> (egui::Stroke, egui::Color32) {
    let border = if chosen {
        egui::Stroke::new(2., SELECTED_COLOUR)
    } else if hot {
        egui::Stroke::new(2., HOVER_COLOUR)
    } else {
        egui::Stroke::new(1., egui::Color32::from_gray(150))
    };
    (border, if marker { MARKER_COLOUR } else { LABEL_COLOUR })
}

/// One label: a dark box with a border and its words one `PAD` inside it.
pub(crate) fn paint_label_box(
    painter: &egui::Painter,
    rect: egui::Rect,
    words: &str,
    (border, text): (egui::Stroke, egui::Color32),
) {
    painter.rect(
        rect,
        3.,
        egui::Color32::from_black_alpha(215),
        border,
        egui::StrokeKind::Inside,
    );
    painter.text(
        rect.min + dimension::PAD,
        egui::Align2::LEFT_TOP,
        words,
        egui::FontId::proportional(LABEL_FONT),
        text,
    );
}

pub(crate) fn paint_marker_box(
    painter: &egui::Painter,
    rect: egui::Rect,
    words: &str,
    (border, text): (egui::Stroke, egui::Color32),
) {
    painter.rect(rect, 1., MARKER_FILL, border, egui::StrokeKind::Inside);
    painter.text(
        rect.min + dimension::PAD,
        egui::Align2::LEFT_TOP,
        words,
        egui::FontId::proportional(LABEL_FONT),
        text,
    );
}
