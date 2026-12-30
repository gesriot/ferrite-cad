// SPDX-License-Identifier: MIT
//! A fresh focus replaces the entire value. Further clicks edit in place.
use egui::{
    TextEdit, Widget,
    text::{CCursor, CCursorRange},
};

#[derive(Clone, Copy, Default)]
struct Group {
    focus_first: bool,
    left_field: bool,
    incomplete: bool,
}

fn group_id(ui: &egui::Ui) -> egui::Id {
    egui::Id::new(("operation numbers", ui.layer_id()))
}

/// Track only the enabled dimensions drawn by this form in this pass.
/// Return whether Enter can submit them. A focused control outside this
/// group keeps its Enter. A trailing decimal separator needs another digit.
/// The form still validates all expressions and their dependencies.
pub fn number_group(
    ui: &mut egui::Ui,
    focus_first: bool,
    draw: impl FnOnce(&mut egui::Ui),
) -> bool {
    let free = !ui.ctx().egui_wants_keyboard_input();
    let key = group_id(ui);
    let previous = ui.data_mut(|d| {
        let old = d.get_temp::<Group>(key);
        d.insert_temp(
            key,
            Group {
                focus_first,
                ..Default::default()
            },
        );
        old
    });
    draw(ui);
    let group = ui.data_mut(|d| {
        let group = d.remove_temp::<Group>(key).unwrap_or_default();
        if let Some(old) = previous {
            d.insert_temp(key, old);
        }
        group
    });
    (free || group.left_field) && !group.incomplete
}

/// Use the same focus behaviour for literals and dimensional expressions.
pub fn number(input: TextEdit<'_>) -> impl Widget + '_ {
    move |ui: &mut egui::Ui| {
        let key = egui::Id::new(("number fields", ui.layer_id()));
        tab(ui, key);
        let mut out = input.show(ui);
        let response = out.response.response;
        if response.enabled() && response.sense.is_focusable() {
            let group = group_id(ui);
            // Enter leaves the number to nobody. After Tab another control has
            // the focus, and a quick Enter belongs to that control alone.
            let lost = response.lost_focus() && ui.memory(|m| m.focused()).is_none();
            let first = ui.data_mut(|d| {
                d.get_temp_mut_or_default::<Order>(key)
                    .fields
                    .push(response.id);
                let Some(mut g) = d.get_temp::<Group>(group) else {
                    return false;
                };
                let focus = std::mem::take(&mut g.focus_first);
                g.left_field |= lost;
                g.incomplete |= out.galley.text().trim_end().ends_with(['.', ',']);
                d.insert_temp(group, g);
                focus
            });
            if first {
                response.request_focus();
            }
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

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Key, Modifiers, RawInput};

    fn frame(ctx: &Context, value: &mut String, focus: bool, events: Vec<Event>) -> bool {
        let mut result = false;
        let mut out = ctx.run_ui(
            RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                result = number_group(ui, focus, |ui| {
                    ui.add(number(TextEdit::singleline(value)));
                });
            },
        );
        out.textures_delta.clear();
        result
    }

    #[test]
    fn first_field_replaces_the_default_and_enter_requires_complete_digits() {
        for (text, complete) in [("42", true), ("4.", false), ("4,", false), ("4.5", true)] {
            let ctx = Context::default();
            let mut value = String::from("10");
            frame(&ctx, &mut value, true, vec![]);
            frame(&ctx, &mut value, false, vec![]);
            assert!(ctx.text_edit_focused());
            let enter = Event::Key {
                key: Key::Enter,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            assert_eq!(
                frame(
                    &ctx,
                    &mut value,
                    false,
                    vec![Event::Text(text.into()), enter]
                ),
                complete
            );
            assert_eq!(value, text);
            assert_eq!(frame(&ctx, &mut value, false, vec![]), complete);
        }
    }
}
