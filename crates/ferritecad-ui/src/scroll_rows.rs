// SPDX-License-Identifier: MIT
//! Position variable-height rows in a vertical scroll area without allocating hidden widgets.

use egui::{FontId, Rect, TextWrapMode, Ui, Vec2, WidgetText, emath::GuiRounding as _};

#[cfg(test)]
pub(crate) mod tests;

/// Positions rows in their original widget order and retains the extent of skipped rows.
#[derive(Debug)]
pub struct ScrollRows {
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
        let top = ui.cursor().top();
        Self::with_range(
            ui,
            egui::Rangef::new(top + viewport.top(), top + viewport.bottom()),
        )
    }

    /// Start a group within the current clip, including any enclosing scroll areas.
    pub fn clipped(ui: &Ui) -> Self {
        Self::with_range(ui, ui.clip_rect().y_range())
    }

    fn with_range(ui: &Ui, visible: egui::Rangef) -> Self {
        let style = ui
            .style()
            .button_style(&Default::default(), Default::default());
        let font = style.text_style.font_id;
        let padding = style.frame.total_margin().sum();
        let top = ui.cursor().top();
        Self {
            y: top,
            visible,
            gap: ui.spacing().item_spacing.y,
            font,
            padding,
            left: ui.cursor().left(),
            width: 0.0,
        }
    }

    pub(crate) fn hash_button_metrics(&self, key: &mut impl std::hash::Hasher) {
        use std::hash::Hash as _;
        self.font.hash(key);
        self.padding.x.to_bits().hash(key);
        self.padding.y.to_bits().hash(key);
    }

    /// Size of a button in a horizontal, unwrapped row.
    pub fn button_size(&self, ui: &Ui, text: &str) -> Vec2 {
        self.text_button_size(ui, text, Some(TextWrapMode::Extend), f32::INFINITY)
    }

    fn text_button_size(
        &self,
        ui: &Ui,
        text: &str,
        wrap: Option<TextWrapMode>,
        available: f32,
    ) -> Vec2 {
        let galley = WidgetText::from(text).into_galley(ui, wrap, available, self.font.clone());
        let size = galley.size() + self.padding;
        egui::vec2(size.x, size.y.max(ui.spacing().interact_size.y)).round_ui()
    }

    /// Size of a label with the current font, wrap policy and available width.
    pub fn label_size(ui: &Ui, text: impl Into<WidgetText>) -> Vec2 {
        text.into()
            .into_galley(ui, None, ui.available_width(), egui::FontSelection::Default)
            .size()
    }

    /// Draw a choice at its original position, including its original hover explanation.
    pub fn choice(&self, ui: &mut Ui, label: String, enabled: bool, refusal: Option<&str>) -> bool {
        let available = (ui.available_width() - self.padding.x).max(0.0);
        let size = self.text_button_size(ui, &label, None, available);
        if !self.group_row(ui, size) {
            return false;
        }
        let response = ui.add_enabled(enabled && refusal.is_none(), egui::Button::new(label));
        let clicked = response.clicked();
        if let Some(reason) = refusal {
            response.on_hover_text(reason);
        }
        clicked
    }

    /// A refusal below a choice occupies a full text row even when the button is clipped.
    pub fn label(&self, ui: &mut Ui, text: &str) {
        if self.group_row(ui, Self::label_size(ui, text)) {
            ui.label(text);
        }
    }

    /// Reserve a clipped widget in a group that shares its UI with the next section.
    /// Advancing over the same rectangle preserves its one auto ID and the exact trailing gap.
    pub fn group_row(&self, ui: &mut Ui, size: Vec2) -> bool {
        let rect = Rect::from_min_size(ui.cursor().left_top(), size);
        if self.visible.intersects(rect.y_range()) {
            #[cfg(test)]
            tests::group_widget();
            return true;
        }
        ui.advance_cursor_after_rect(rect);
        false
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
