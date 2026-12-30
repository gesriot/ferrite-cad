// SPDX-License-Identifier: MIT
use super::{
    draft::{Draft, dimension},
    rules::{Button, Selection},
};
use ferritecad_document::ExpressionSlot;
use ferritecad_types::StableEntityId;

pub(super) fn controls(
    ui: &mut egui::Ui,
    draft: &mut Draft,
    field: &mut Option<(StableEntityId, f64, String)>,
) {
    let available = ferritecad_eval::solver_available();
    // The selection determines whether we can add or convert a dimension.
    // Share one row so a redundancy notice still leaves Details visible.
    ui.horizontal_wrapped(|ui| {
        if let Some(report) = &draft.state.report {
            let n = report.degrees_of_freedom();
            ui.label(match n {
                0 => "Fully constrained".into(),
                1 => "1 degree of freedom".into(),
                n => format!("{n} degrees of freedom"),
            });
        }
        if let [Selection::Constraint(id)] = *draft.state.selected.as_slice()
            && let Some(c) = draft.state.constraints.iter().find(|c| c.id == id)
            && c.rule.measurement().is_some()
        {
            let reference = c.rule.is_reference();
            let text = if reference {
                "Make driving"
            } else {
                "Make reference"
            };
            if ui
                .add_enabled(!reference || available, egui::Button::new(text))
                .clicked()
            {
                draft.set_reference(id, !reference);
                *field = None;
            }
            return;
        }
        ui.menu_button("Reference", |ui| {
            for button in [
                Button::Distance,
                Button::Radius,
                Button::Diameter,
                Button::Angle,
            ] {
                let answer = button
                    .rule(&draft.state.curves, &draft.state.selected, true)
                    .and_then(|r| r.as_reference().map_err(|e| e.to_string()));
                let choice = ui.add_enabled(answer.is_ok(), egui::Button::new(button.label()));
                match answer {
                    Ok(rule) if choice.clicked() => {
                        draft.add_rule(rule, button);
                        ui.close();
                    }
                    Err(why) => {
                        choice.on_disabled_hover_text(why);
                    }
                    _ => {}
                }
            }
        });
    });
    draft.issues(ui);
    let [Selection::Constraint(id)] = *draft.state.selected.as_slice() else {
        *field = None;
        return;
    };
    let Some((slot, expr)) = draft
        .state
        .constraints
        .iter()
        .find(|c| c.id == id)
        .and_then(dimension)
    else {
        *field = None;
        return;
    };
    let expr = expr.clone();
    let value = expr.value();
    let mut diameter = draft.state.diameters.contains(&id);
    if matches!(slot, ExpressionSlot::Radius { .. }) {
        let was_diameter = diameter;
        ui.add_enabled_ui(available, |ui| {
            ui.horizontal(|ui| {
                ui.radio_value(&mut diameter, false, "Radius (R)");
                ui.radio_value(&mut diameter, true, "Diameter (Ø)");
            });
        });
        if diameter != was_diameter {
            draft.begin_step();
            if diameter {
                draft.state.diameters.insert(id);
            } else {
                draft.state.diameters.remove(&id);
            }
        }
    }
    let unit = crate::quantity::unit(draft.units, slot.dimension());
    let shown = if diameter { value * 2. } else { value };
    if field.as_ref().map(|(key, old, _)| (*key, *old)) != Some((id, shown)) {
        let rule = &draft
            .state
            .constraints
            .iter()
            .find(|c| c.id == id)
            .expect("selected")
            .rule;
        *field = Some((
            id,
            shown,
            super::rules::text(&expr, draft.units, diameter, rule),
        ));
    }
    let (_, _, text) = field.as_mut().expect("selected dimension");
    let submit = ui
        .horizontal(|ui| {
            ui.label(format!("Value ({unit})"));
            let can_set = ui.is_enabled() && available;
            let response = ui.add(
                egui::TextEdit::singleline(text)
                    .desired_width(80.)
                    .interactive(can_set),
            );

            ui.add_enabled(can_set, egui::Button::new("Set")).clicked()
                || (can_set
                    && response.lost_focus()
                    && ui.input(|i| i.key_pressed(egui::Key::Enter)))
        })
        .inner;
    if submit {
        draft.set_value(id, text);
        if draft.message.is_empty() {
            *field = None;
        }
    }
}

pub(super) fn rectangle(
    ui: &mut egui::Ui,
    draft: &mut Draft,
    first: ferritecad_document::Point2,
    fields: &mut Option<[String; 2]>,
) {
    ui.label("Pick the opposite corner or enter sizes.");
    if !ferritecad_eval::solver_available() {
        ui.small("Numbers only");
    }
    let focus = fields.is_none();
    let sizes = fields.get_or_insert_with(Default::default);
    let mut enter = false;
    for (i, label) in ["Width", "Height"].iter().enumerate() {
        ui.horizontal(|ui| {
            ui.add_sized(
                [85., 18.],
                egui::Label::new(format!("{label} ({})", draft.units.length_unit())),
            );
            let input = ui.add(
                egui::TextEdit::singleline(&mut sizes[i])
                    .desired_width(80.)
                    .interactive(ui.is_enabled()),
            );
            if focus && i == 0 && ui.is_enabled() {
                input.request_focus();
            }
            enter |= input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        });
    }
    if (ui.button("Place rectangle").clicked() || enter) && ui.is_enabled() {
        draft.sized_rectangle(first, sizes);
        if draft.pending.is_none() {
            *fields = None;
        }
    }
}
