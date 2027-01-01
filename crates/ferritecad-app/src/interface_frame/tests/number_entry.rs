// SPDX-License-Identifier: MIT
//! Inspect the field after every key and two idle frames. A successful
//! parse alone cannot catch a focus jump or an overwritten decimal point.
use egui::accesskit::Role;
use egui::{Event, Key, Modifiers};

pub(crate) fn fields(ctx: &egui::Context, output: &egui::FullOutput) -> Vec<egui::Id> {
    let tree = output
        .platform_output
        .accesskit_update
        .as_ref()
        .expect("widget tree");
    let ids: std::collections::HashSet<_> = tree
        .nodes
        .iter()
        .filter(|(_, n)| matches!(n.role(), Role::TextInput | Role::SpinButton))
        .map(|(id, _)| *id)
        .collect();
    let mut fields = ctx.viewport(|v| {
        v.prev_pass
            .widgets
            .layers()
            .flat_map(|(_, widgets)| widgets)
            .filter(|r| r.enabled && ids.contains(&r.id.accesskit_id()))
            .map(|r| (r.id, r.rect, r.layer_id))
            .collect::<Vec<_>>()
    });
    ctx.memory(|m| fields.retain(|r| m.allows_interaction(r.2)));
    fields.sort_by(|a, b| {
        a.1.top()
            .total_cmp(&b.1.top())
            .then_with(|| a.1.left().total_cmp(&b.1.left()))
    });
    fields.dedup_by_key(|f| f.0);
    fields.into_iter().map(|(id, _, _)| id).collect()
}

pub(crate) fn type_number(
    ctx: &egui::Context,
    id: egui::Id,
    form: &str,
    mut step: impl FnMut(Vec<Event>) -> Vec<String>,
) {
    ctx.memory_mut(|m| m.request_focus(id));
    step(vec![]);
    let select = [true, false].map(|pressed| Event::Key {
        key: Key::A,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    });
    step(select.into());
    let mut prefix = String::new();
    for digit in "40.5".chars() {
        prefix.push(digit);
        let shown = step(vec![Event::Text(digit.to_string())]);
        assert_eq!(
            ctx.memory(|m| m.focused()),
            Some(id),
            "{form} lost focus after {prefix}"
        );
        assert!(
            shown.contains(&prefix),
            "{form} changed {prefix} to {shown:?}"
        );
    }
}

pub(crate) fn shown(ctx: &egui::Context, id: egui::Id, output: &egui::FullOutput) -> Vec<String> {
    let Some(response) = ctx.read_response(id) else {
        return Vec::new();
    };
    output
        .shapes
        .iter()
        .filter_map(|s| {
            let egui::Shape::Text(t) = &s.shape else {
                return None;
            };
            let visible = t.visual_bounding_rect().intersect(s.clip_rect);
            (visible.is_positive() && response.rect.intersects(visible))
                .then(|| t.galley.text().to_owned())
        })
        .collect()
}

/// Standalone dialogs that are drawn outside the normal window frame.
pub(crate) fn single(name: &str, mut show: impl FnMut(&mut egui::Ui)) {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut frame = |events| {
        let mut out = ctx.run_ui(
            egui::RawInput {
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200., 900.),
                )),
                ..Default::default()
            },
            |ui| show(ui),
        );
        out.textures_delta.clear();
        out
    };
    frame(vec![]);
    frame(vec![]);
    let ids = fields(&ctx, &frame(vec![]));
    assert_eq!(ids.len(), 1, "{name}");
    type_number(&ctx, ids[0], name, |events| {
        frame(events);
        frame(vec![]);
        shown(&ctx, ids[0], &frame(vec![]))
    });
}
