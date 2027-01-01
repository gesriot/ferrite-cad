// SPDX-License-Identifier: MIT
use super::{
    draft::{Draft, dimension},
    rules::Selection,
};
use ferritecad_document::ExpressionSlot;
use ferritecad_types::StableEntityId;

pub(super) fn controls(
    ui: &mut egui::Ui,
    draft: &mut Draft,
    field: &mut Option<(StableEntityId, f64, String)>,
) {
    let lang = ferritecad_ui::Language::from_ui(ui);
    let available = ferritecad_eval::solver_available();
    if let Some(report) = &draft.state.report {
        let n = report.degrees_of_freedom();
        ui.label(crate::language::phrases::degrees_of_freedom(lang, n));
    }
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
                ui.radio_value(
                    &mut diameter,
                    false,
                    crate::language::tr!(lang, "Radius (R)"),
                );
                ui.radio_value(
                    &mut diameter,
                    true,
                    crate::language::tr!(lang, "Diameter (Ø)"),
                );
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
            ui.label(format!("{} ({unit})", crate::language::tr!(lang, "Value")));
            let can_set = ui.is_enabled() && available;
            let response = ui.add(ferritecad_ui::number(
                egui::TextEdit::singleline(text)
                    .desired_width(80.)
                    .interactive(can_set),
            ));

            ui.add_enabled(
                can_set,
                egui::Button::new(crate::language::tr!(lang, "Set")),
            )
            .clicked()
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
