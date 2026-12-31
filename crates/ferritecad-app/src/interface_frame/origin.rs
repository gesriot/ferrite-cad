// SPDX-License-Identifier: MIT
//! A small origin trihedron while choosing a support. Use the same projected
//! directions as the axis indicator, with a sign choice that separates the
//! three quadrants. At grazing angles fall back to three labelled buttons.
use super::*;
use crate::sketch_mode::BasePlane;
use egui::{Color32, Rect, Stroke, vec2};

pub(super) fn show(
    ui: &mut egui::Ui,
    view: &mut workspace::View<'_>,
    camera: &ferritecad_viewport::Camera,
    rect: Rect,
) {
    let editor = &mut view.sections.sketch;
    let choosing = editor
        .target
        .as_ref()
        .is_some_and(commands::bar::Target::plane);
    let Some(source) = view.scene.edit_source else {
        return;
    };
    let empty = view.scene.definitions.is_empty() && source.built_sketches.is_empty();
    if view.sections.creating
        || view.sections.closing_form
        || view.sections.model_confirmation.is_some()
        || (!choosing
            && (!view.scene.definitions.is_empty()
                || editor.active()
                || !matches!(view.sections.model_available, Ok(commands::Access::Idle))))
        || source.refusal.is_some()
        || rect.width() < 150.
        || rect.height() < 100.
    {
        return;
    }
    let Some(path) = view.scene.document else {
        return;
    };
    let size = (rect.width().min(rect.height()) * 0.29).min(if empty { 175. } else { 72. });
    let centre = if empty {
        rect.center()
    } else {
        rect.right_top() + vec2(-size - 18., size + 32.)
    };
    let (right, up) = camera.screen_axes();
    let dir = camera.direction();
    let [x, y, z] = std::array::from_fn(|i| vec2(right[i], -up[i]) * (dir[i].signum() * size));
    let flat = size < 65. || dir.iter().any(|d| d.abs() < 0.32);
    let lang = ferritecad_ui::Language::from_ui(ui);
    let painter = ui.painter().with_clip_rect(rect);
    if empty {
        painter.text(
            centre - vec2(0., if flat { 36. } else { size + 30. }),
            egui::Align2::CENTER_CENTER,
            crate::language::tr!(lang, "Choose a plane to sketch"),
            egui::FontId::proportional(15.),
            ui.visuals().text_color(),
        );
    }
    let mut choice = None;
    for (i, (plane, (a, b), colour)) in BasePlane::ALL
        .into_iter()
        .zip([(x, y), (x, z), (y, z)])
        .zip(if ui.visuals().dark_mode {
            [
                Color32::from_rgb(115, 188, 255),
                Color32::from_rgb(123, 218, 162),
                Color32::from_rgb(255, 144, 122),
            ]
        } else {
            [
                Color32::from_rgb(0, 72, 152),
                Color32::from_rgb(0, 91, 62),
                Color32::from_rgb(156, 45, 28),
            ]
        })
        .map(|((plane, axes), colour)| (plane, axes, colour))
        .enumerate()
    {
        let at = if flat {
            egui::pos2(
                rect.center().x + (i as f32 - 1.) * 46.,
                if empty { centre.y } else { rect.top() + 48. },
            )
        } else {
            centre + (a + b) * 0.58
        };
        let label = Rect::from_center_size(at, vec2(38., 24.));
        let button = control(
            ui,
            label,
            plane.action(ferritecad_ui::Language::English),
            plane.action(lang),
        );
        let points = [centre, centre + a, centre + a + b, centre + b];
        let inside = |p| {
            !flat
                && ui
                    .ctx()
                    .layer_id_at(p)
                    .is_none_or(|l| l.order == egui::Order::Background)
                && Hit::Plane(centre, a, b).contains(p)
        };
        let hot = button.hovered()
            || button.has_focus()
            || ui.ctx().pointer_hover_pos().is_some_and(inside);
        if !flat {
            let mut corners = points;
            if a.rot90().dot(b) > 0. {
                corners.reverse()
            }
            painter.add(egui::Shape::convex_polygon(
                corners.to_vec(),
                colour.gamma_multiply(if hot { 0.35 } else { 0.12 }),
                Stroke::new(if hot { 2.5 } else { 1. }, colour),
            ));
            overlay(ui.ctx(), Hit::Plane(centre, a, b));
        }
        let ink = ui.visuals().extreme_bg_color;
        painter.rect_filled(label, 5., if hot { colour } else { ink });
        painter.text(
            at,
            egui::Align2::CENTER_CENTER,
            plane.name(),
            egui::FontId::proportional(14.),
            if hot { ink } else { colour },
        );
        // A click can start anywhere in the quadrilateral. egui clears
        // press_origin on release, so keep the press with this button.
        let (pressed, released, clicked, point) = ui.input(|input| {
            let p = &input.pointer;
            (
                p.primary_pressed(),
                p.primary_released(),
                p.primary_clicked(),
                p.interact_pos(),
            )
        });
        let over = point.is_some_and(inside);
        let id = button.id.with("plane press");
        if pressed {
            ui.ctx().data_mut(|d| d.insert_temp(id, over));
        }
        let picked = released
            && ui
                .ctx()
                .data_mut(|d| d.remove_temp::<bool>(id))
                .unwrap_or_default();
        if button.clicked() || (clicked && picked && over) {
            choice = Some(plane);
        }
    }
    if let Some(plane) = choice
        && editor.viewport.begin_base(path, source, plane, lang)
    {
        editor.target = None;
        ui.ctx().request_repaint();
    }
}
