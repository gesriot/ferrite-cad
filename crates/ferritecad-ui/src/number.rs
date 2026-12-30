// SPDX-License-Identifier: MIT
//! A fresh focus replaces the entire value. Further clicks edit in place.
use egui::{
    TextEdit, Widget,
    text::{CCursor, CCursorRange},
};

/// Use the same focus behaviour for literals and dimensional expressions.
pub fn number(input: TextEdit<'_>) -> impl Widget + '_ {
    move |ui: &mut egui::Ui| {
        let key = egui::Id::new(("number fields", ui.layer_id()));
        tab(ui, key);
        let mut out = input.show(ui);
        let response = out.response.response;
        if response.enabled() && response.sense.is_focusable() {
            ui.data_mut(|d| {
                d.get_temp_mut_or_default::<Order>(key)
                    .fields
                    .push(response.id)
            });
        }
        let selection = if response.gained_focus() {
            response.scroll_to_me(None);
            Some(CCursorRange::two(CCursor::new(0), out.galley.end()))
        } else if response.double_clicked() || response.triple_clicked() {
            // Even two quick clicks should put the caret between digits.
            response
                .interact_pointer_pos()
                .map(|pos| CCursorRange::one(out.galley.cursor_from_pos(pos - out.galley_pos)))
        } else {
            None
        };
        if let Some(selection) = selection {
            out.state.cursor.set_char_range(Some(selection));
            out.state.store(ui.ctx(), response.id);
            ui.ctx().request_repaint();
        }
        response
    }
}

#[derive(Clone, Default)]
struct Order {
    pass: u64,
    fields: Vec<egui::Id>,
}

// Radio buttons and menus between dimensions are in egui's normal focus
// order. While typing, skip to the next visible number in this layer.
// At either end keep normal Tab navigation, so focus can leave the form.
fn tab(ui: &egui::Ui, key: egui::Id) {
    let pass = ui.ctx().cumulative_pass_nr();
    let focus = ui.memory(|m| m.focused());
    let step = ui.input(|i| {
        if i.key_pressed(egui::Key::Tab) && !i.modifiers.command && !i.modifiers.alt {
            Some(if i.modifiers.shift { -1 } else { 1 })
        } else {
            None
        }
    });
    let target = ui.data_mut(|data| {
        let order = data.get_temp_mut_or_default::<Order>(key);
        if pass == order.pass {
            return None;
        }
        let next = || {
            let from = focus?;
            let i = order.fields.iter().position(|&id| id == from)?;
            order.fields.get(i.checked_add_signed(step?)?).copied()
        };
        let target = (pass == order.pass + 1).then(next).flatten();
        order.pass = pass;
        order.fields.clear();
        target
    });
    if let Some(target) = target {
        ui.memory_mut(|m| {
            m.move_focus(egui::FocusDirection::None);
            m.request_focus(target);
        });
    }
}
