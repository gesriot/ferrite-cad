// SPDX-License-Identifier: MIT
//! Session-wide appearance, resolved by egui on each system theme event.
use egui::{Color32, Context, Theme, ThemePreference};
use ferritecad_types::Unit;
use ferritecad_viewport_gpu::WindowStyle;

pub(crate) fn configure(ctx: &Context) {
    for theme in [Theme::Light, Theme::Dark] {
        ctx.style_mut_of(theme, |style| {
            style.interaction.tooltip_delay = 0.22;
            let v = &mut style.visuals;
            let pair = |light, dark| if theme == Theme::Light { light } else { dark };
            let rgb = Color32::from_rgb;
            v.panel_fill = pair(rgb(248, 250, 252), rgb(28, 32, 39));
            v.window_fill = v.panel_fill;
            v.extreme_bg_color = pair(Color32::WHITE, rgb(17, 21, 28));
            v.hyperlink_color = pair(rgb(0, 69, 151), rgb(129, 201, 255));
            v.selection.bg_fill = pair(rgb(202, 226, 255), rgb(21, 67, 124));
            v.selection.stroke.color = pair(rgb(3, 43, 99), Color32::WHITE);
            v.weak_text_color = Some(pair(rgb(79, 92, 111), rgb(170, 186, 203)));
            v.warn_fg_color = pair(rgb(126, 65, 0), rgb(255, 201, 113));
            v.error_fg_color = pair(rgb(159, 29, 44), rgb(255, 152, 145));
            v.disabled_alpha = 0.68;
            let w = &mut v.widgets;
            w.noninteractive.fg_stroke.color = pair(rgb(40, 52, 69), rgb(219, 226, 236));
            w.inactive.fg_stroke.color = pair(rgb(30, 46, 68), rgb(222, 232, 245));
            w.active.weak_bg_fill = pair(rgb(189, 213, 243), rgb(41, 64, 92));
            w.active.bg_fill = w.active.weak_bg_fill;
        });
    }
}

pub(crate) fn unit(source: Option<&crate::sketch_facts::Source>) -> Unit {
    source.map_or(Unit::Millimeter, |s| s.sketch_units.length_unit())
}

pub(crate) fn picture(ctx: &Context, unit: Unit) -> WindowStyle {
    WindowStyle {
        light: ctx.theme() == Theme::Light,
        pixels_per_point: ctx.pixels_per_point(),
        unit,
    }
}

pub(crate) fn menu(ui: &mut egui::Ui) {
    let lang = ferritecad_ui::Language::from_ui(ui);
    let current = ui.ctx().options(|o| o.theme_preference);
    let system = ferritecad_ui::Text::new("System", "Системная").get(lang);
    ui.menu_button(crate::language::tr!(lang, "Theme"), |ui| {
        for (preference, label) in [
            (ThemePreference::System, system),
            (ThemePreference::Light, crate::language::tr!(lang, "Light")),
            (ThemePreference::Dark, crate::language::tr!(lang, "Dark")),
        ] {
            if ui.selectable_label(current == preference, label).clicked() {
                ui.ctx().set_theme(preference);
                ui.close();
                ui.ctx()
                    .request_discard("refresh window and scene together");
            }
        }
    })
    .response
    .on_hover_text(crate::language::tr!(
        lang,
        "Choose a theme or follow the system setting."
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sketch_mode::tests::widgets::{clicks, rect};

    fn contrast(a: Color32, b: Color32) -> f32 {
        let luminance = |c: Color32| {
            let [r, g, b, _] = egui::Rgba::from(c).to_array();
            0.2126 * r + 0.7152 * g + 0.0722 * b
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn picture_labels_icons_and_tips_have_contrast_in_both_themes() {
        let ctx = Context::default();
        configure(&ctx);
        for theme in [Theme::Light, Theme::Dark] {
            ctx.set_theme(theme);
            let style = ctx.global_style();
            let v = &style.visuals;
            for ink in [
                v.text_color(),
                v.weak_text_color(),
                v.strong_text_color(),
                v.error_fg_color,
                v.warn_fg_color,
            ] {
                for background in [v.panel_fill, v.window_fill] {
                    assert!(contrast(ink, background) >= 4.5, "{theme:?} text {ink:?}");
                }
            }
            let w = &v.widgets;
            for (name, ink, background) in [
                ("ribbon", w.inactive.fg_stroke.color, v.panel_fill),
                (
                    "button",
                    w.inactive.fg_stroke.color,
                    w.inactive.weak_bg_fill,
                ),
                ("hover", w.hovered.fg_stroke.color, w.hovered.weak_bg_fill),
                ("active", w.active.fg_stroke.color, w.active.weak_bg_fill),
                ("selected", v.selection.stroke.color, v.selection.bg_fill),
                ("menu", w.open.fg_stroke.color, w.open.weak_bg_fill),
            ] {
                let text = contrast(ink, background);
                let icon = contrast(v.hyperlink_color, background);
                println!("{theme:?} {name} label {text:.2} icon {icon:.2}");
                assert!(text >= 4.5 && icon >= 3., "{theme:?} {name} {text} {icon}");
            }
        }
    }

    #[test]
    fn picture_menu_follows_the_system_and_honours_overrides() {
        let ctx = Context::default();
        configure(&ctx);
        let frame = |system_theme, events| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    system_theme: Some(system_theme),
                    events,
                    ..Default::default()
                },
                menu,
            );
            out.textures_delta.clear();
            assert_eq!(
                picture(&ctx, Unit::Inch).light,
                !ctx.global_style().visuals.dark_mode
            );
            out
        };
        use Theme::{Dark, Light};
        frame(Light, vec![]);
        assert!(picture(&ctx, Unit::Inch).light);
        frame(Dark, vec![]);
        assert!(!picture(&ctx, Unit::Inch).light);
        for (system, choice, expected) in [
            (Dark, "Light", Light),
            (Light, "Dark", Dark),
            (Light, "System", Light),
        ] {
            let at = rect(&frame(system, vec![]), "Theme", false).center();
            frame(system, clicks(at));
            let out = frame(system, vec![]);
            frame(system, clicks(rect(&out, choice, false).center()));
            frame(system, vec![]);
            assert_eq!(ctx.theme(), expected);
        }
        frame(Dark, vec![]);
        assert_eq!(ctx.theme(), Dark);
    }
}
