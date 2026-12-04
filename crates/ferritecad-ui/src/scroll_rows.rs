// SPDX-License-Identifier: MIT
//! Position variable-height rows in a vertical scroll area without allocating hidden widgets.

use egui::{FontId, Rect, TextWrapMode, Ui, Vec2, WidgetText, emath::GuiRounding as _};

#[cfg(test)]
pub(crate) mod tests;

pub(crate) struct ScrollRows {
    y: f32,
    visible: egui::Rangef,
    gap: f32,
    font: FontId,
    padding: Vec2,
    left: f32,
    width: f32,
}

impl ScrollRows {
    pub(crate) fn new(ui: &Ui, viewport: Rect) -> Self {
        let style = ui
            .style()
            .button_style(&Default::default(), Default::default());
        let font = style.text_style.font_id;
        let padding = style.frame.total_margin().sum();
        let top = ui.cursor().top();
        Self {
            y: top,
            visible: egui::Rangef::new(top + viewport.top(), top + viewport.bottom()),
            gap: ui.spacing().item_spacing.y,
            font,
            padding,
            left: ui.cursor().left(),
            width: 0.0,
        }
    }

    pub(crate) fn button_size(&self, ui: &Ui, text: &str) -> Vec2 {
        let galley = WidgetText::from(text).into_galley(
            ui,
            Some(TextWrapMode::Extend),
            f32::INFINITY,
            self.font.clone(),
        );
        let size = galley.size() + self.padding;
        egui::vec2(size.x, size.y.max(ui.spacing().interact_size.y)).round_ui()
    }

    /// Preserve the positions and egui IDs of subsequent rows even when this one is skipped.
    pub(crate) fn place(&mut self, ui: &mut Ui, size: Vec2, keep: bool, ids: usize) -> bool {
        self.width = self.width.max(size.x);
        let height = size.y;
        let y = self.y;
        self.y = (y + height + self.gap).round_ui();
        if keep || self.visible.intersects(egui::Rangef::new(y, y + height)) {
            let skipped = y - ui.cursor().top();
            if skipped != 0.0 {
                ui.add_space(skipped);
            }
            true
        } else {
            ui.skip_ahead_auto_ids(ids);
            false
        }
    }

    pub(crate) fn apply_width(&self, ui: &mut Ui) {
        ui.expand_to_include_x(self.left + self.width);
    }

    pub(crate) fn finish(self, ui: &mut Ui) {
        self.apply_width(ui);
        ui.expand_to_include_y(self.y - self.gap);
        #[cfg(test)]
        tests::extent(ui.min_rect(), self.visible);
    }
}
