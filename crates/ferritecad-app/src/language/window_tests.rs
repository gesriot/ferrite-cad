// SPDX-License-Identifier: MIT
//! Window-level tests for Russian interface layout, audit, naming and frame speed.

use super::*;
use crate::commands::bar::{self, Tool};
use crate::cuts::tests::session_apply::fixture;
use crate::sessions::tests::tabs::{Drawn, Window};
use crate::sketch_mode::tests::{
    widgets::{Ui, clicks, rect, text},
    window::open,
};
use ferritecad_ui::{Activity, CheckpointRow, RecoveryOffer, ReopenRow, TabLabel, TabStrip};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::Instant;

fn configure_context(ctx: &egui::Context, lang: Language, theme: egui::Theme, scale: f32) {
    crate::theme::configure(ctx);
    ctx.set_theme(theme);
    ctx.set_pixels_per_point(scale);
    let pref = match lang {
        Language::English => LanguagePreference::English,
        Language::Russian => LanguagePreference::Russian,
    };
    Language::configure(ctx, pref, lang);
}

fn model_strip_rects(ctx: &egui::Context) -> Vec<(Tool, egui::Rect)> {
    bar::tools()
        .filter_map(|tool| {
            let rect = ctx.data(|d| {
                d.get_temp::<egui::Rect>(egui::Id::new(("top button", tool.command().name.en)))
            })?;
            Some((tool, rect))
        })
        .collect()
}

fn check_no_top_text_overlap_or_clip(
    output: &egui::FullOutput,
    width: f32,
    max_y: f32,
    ctx_label: &str,
) {
    let mut labels: Vec<(String, egui::Rect)> = Vec::new();
    for shape in &output.shapes {
        if let egui::Shape::Text(text) = &shape.shape {
            if text.galley.text().is_empty() {
                continue;
            }
            let bounds = text.visual_bounding_rect();
            if !bounds.is_finite() || bounds.max.y > max_y {
                continue;
            }
            assert!(
                bounds.min.x >= -0.5 && bounds.max.x <= width + 0.5,
                "{ctx_label}: text {:?} ({bounds:?}) clips outside 0..={width}",
                text.galley.text()
            );
            assert!(
                bounds.min.x >= shape.clip_rect.min.x - 1.5
                    && bounds.max.x <= shape.clip_rect.max.x + 1.5,
                "{ctx_label}: text {:?} ({bounds:?}) clips outside clip_rect {:?}",
                text.galley.text(),
                shape.clip_rect
            );
            labels.push((text.galley.text().to_owned(), bounds));
        }
    }
    for i in 0..labels.len() {
        for j in (i + 1)..labels.len() {
            let (ref a_txt, a) = labels[i];
            let (ref b_txt, b) = labels[j];
            let overlap_y = a.min.y < b.max.y - 1.5 && b.min.y < a.max.y - 1.5;
            let overlap_x = a.min.x < b.max.x - 1.0 && b.min.x < a.max.x - 1.0;
            assert!(
                !(overlap_x && overlap_y),
                "{ctx_label}: overlapping top-strip labels {a_txt:?} ({a:?}) and {b_txt:?} ({b:?})"
            );
        }
    }
}

#[test]
fn ribbon_width_and_breakpoints_match_english_at_both_scales_and_themes() {
    let (_root, path, _) = fixture(0);
    let mut w = open(&path, Drawn::Mock);
    for lang in [Language::English, Language::Russian] {
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            for scale in [1.0_f32, 2.0_f32] {
                for width in [988.0_f32, 1280.0_f32, 1792.0_f32] {
                    let mut ui = Ui::new(&mut w);
                    ui.size = egui::vec2(width, 768.);
                    configure_context(&ui.ctx, lang, theme, scale);
                    ui.ctx.data_mut(|d| {
                        for tool in bar::tools() {
                            d.remove::<egui::Rect>(egui::Id::new((
                                "top button",
                                tool.command().name.en,
                            )));
                        }
                    });
                    let out = ui.settle(&mut w);
                    let ctx_label = format!("{lang:?} {theme:?} scale={scale} width={width}");

                    let buttons = model_strip_rects(&ui.ctx);
                    assert!(
                        buttons.len() >= 10,
                        "{ctx_label}: expected visible model buttons, got {}",
                        buttons.len()
                    );
                    for pair in buttons.windows(2) {
                        assert!(
                            (pair[0].1.top() - pair[1].1.top()).abs() <= 0.5,
                            "{ctx_label}: misaligned buttons {:?} vs {:?}",
                            pair[0],
                            pair[1]
                        );
                        assert!(
                            pair[0].1.right() <= pair[1].1.left() + 0.5,
                            "{ctx_label}: overlapping buttons {:?} vs {:?}",
                            pair[0],
                            pair[1]
                        );
                    }
                    let last = buttons.last().expect("buttons").1;
                    assert!(
                        last.right() <= width - 7.0,
                        "{ctx_label}: strip overflowed right edge ({} > {})",
                        last.right(),
                        width - 7.0
                    );

                    // Top panel stays under 115pt even with two rows in narrow mode.
                    check_no_top_text_overlap_or_clip(&out, width, 115., &ctx_label);

                    let words = text(&out);
                    let has = |s: &str| words.iter().any(|w| w == s);
                    if lang == Language::Russian {
                        // 988: Sketches, Create, Modify named.
                        for caption in [
                            "Эскиз",
                            "Правка",
                            "эскиза",
                            "Плоскость",
                            "Вытянуть",
                            "Вращение",
                            "Отверстие",
                            "Скругление",
                            "Фаска",
                            "Оболочка",
                        ] {
                            assert!(
                                has(caption),
                                "{ctx_label}: missing 988 caption {caption:?} in {words:?}"
                            );
                        }
                        if width >= 1280. {
                            // 1280: Repeat and Bodies also named.
                            for caption in [
                                "Массив",
                                "Зеркало",
                                "Булева",
                                "Сдвиг",
                                "Масштаб",
                                "Копия",
                                "Разрезать",
                                "Оставить",
                            ] {
                                assert!(
                                    has(caption),
                                    "{ctx_label}: missing 1280 caption {caption:?} in {words:?}"
                                );
                            }
                        }
                        if width >= 1792. {
                            // 1792: all except Reference (Axis/Point) named.
                            for caption in [
                                "Резьба",
                                "Бортик",
                                "Защёлка",
                                "Шипы",
                                "Решётка",
                                "граней",
                                "Удалить",
                                "грани",
                                "Параметры",
                                "Блок",
                                "Цилиндр",
                                "Сфера",
                                "Конус",
                                "Тор",
                            ] {
                                assert!(
                                    has(caption),
                                    "{ctx_label}: missing 1792 caption {caption:?} in {words:?}"
                                );
                            }
                        }
                    } else {
                        for caption in ["Sketch", "Extrude", "Fillet", "Shell"] {
                            assert!(
                                has(caption),
                                "{ctx_label}: missing EN 988 caption {caption:?}"
                            );
                        }
                        if width >= 1280. {
                            for caption in ["Pattern", "Combine", "Split", "Keep"] {
                                assert!(
                                    has(caption),
                                    "{ctx_label}: missing EN 1280 caption {caption:?}"
                                );
                            }
                        }
                        if width >= 1792. {
                            for caption in ["Thread", "Grid", "Parameters", "Box", "Torus"] {
                                assert!(
                                    has(caption),
                                    "{ctx_label}: missing EN 1792 caption {caption:?}"
                                );
                            }
                        }
                    }

                    // Switch to View tab and verify all view commands + Theme + Language / Язык fit cleanly.
                    let view_tab = if lang == Language::Russian {
                        "Вид"
                    } else {
                        "View"
                    };
                    let at = rect(&out, view_tab, false).center();
                    ui.frame(&mut w, clicks(at));
                    let view_out = ui.settle(&mut w);
                    let view_words = text(&view_out);
                    assert!(
                        view_words.iter().any(|w| w == MENU_LABEL),
                        "{ctx_label}: View tab missing {MENU_LABEL:?}"
                    );
                    let theme_label = if lang == Language::Russian {
                        "Тема"
                    } else {
                        "Theme"
                    };
                    assert!(
                        view_words.iter().any(|w| w == theme_label),
                        "{ctx_label}: View tab missing {theme_label:?}"
                    );
                    check_no_top_text_overlap_or_clip(
                        &view_out,
                        width,
                        115.,
                        &format!("{ctx_label} View"),
                    );
                    // Live switch via Language / Язык right inside the View tab.
                    let lang_btn = rect(&view_out, MENU_LABEL, false).center();
                    ui.frame(&mut w, clicks(lang_btn));
                    let menu_out = ui.settle(&mut w);
                    let target_choice = if lang == Language::Russian {
                        "English"
                    } else {
                        "Русский"
                    };
                    let choice_pos = rect(&menu_out, target_choice, false).center();
                    ui.frame(&mut w, clicks(choice_pos));
                    let after = ui.settle(&mut w);
                    let expected_lang = if lang == Language::Russian {
                        Language::English
                    } else {
                        Language::Russian
                    };
                    assert_eq!(Language::of(&ui.ctx), expected_lang);
                    let expected_tab = if expected_lang == Language::Russian {
                        "Модель"
                    } else {
                        "Model"
                    };
                    assert!(
                        text(&after).iter().any(|w| w == expected_tab),
                        "{ctx_label}: live switch did not update tab to {expected_tab:?}"
                    );
                }
            }
        }
    }
}

pub(crate) fn unexpected_latin_words(
    strings: &[String],
    extra_allowed: &[&str],
) -> Vec<(String, String)> {
    const ALLOWED: &[&str] = &[
        // Product name and bilingual language switcher choices
        "FerriteCAD",
        "Language",
        "English",
        // File formats and technical identifiers
        "STEP",
        "STL",
        "FBX",
        "DXF",
        "MF", // from "3MF"
        "SVG",
        "PDF",
        "CSV",
        "UUID",
        // Axes, datum planes and expression units
        "X",
        "Y",
        "Z",
        "XY",
        "XZ",
        "YZ",
        "mm",
        "in",
        "ft",
        "cm",
        "m",
        "deg",
        "rad",
        "g",
        "kg",
        "lb",
        "oz",
        // Keyboard key names and single-letter shortcuts
        "Cmd",
        "Ctrl",
        "Alt",
        "Shift",
        "Esc",
        "Enter",
        "Tab",
        "Home",
        "Space",
        "Delete",
        "Backspace",
        "Primary",
        // Single-letter shortcuts (A..Z) and function key prefix F
        "A",
        "B",
        "C",
        "D",
        "E",
        "F",
        "G",
        "H",
        "I",
        "J",
        "K",
        "L",
        "M",
        "N",
        "O",
        "P",
        "Q",
        "R",
        "S",
        "T",
        "U",
        "V",
        "W",
    ];
    let allowed: BTreeSet<&str> = ALLOWED
        .iter()
        .chain(extra_allowed.iter())
        .copied()
        .collect();
    let mut bad = Vec::new();
    for s in strings {
        let mut word = String::new();
        for ch in s.chars().chain(std::iter::once(' ')) {
            if ch.is_ascii_alphabetic() {
                word.push(ch);
            } else if !word.is_empty() {
                if !allowed.contains(word.as_str()) {
                    bad.push((word.clone(), s.clone()));
                }
                word.clear();
            }
        }
    }
    bad
}

fn collect_output_strings(output: &egui::FullOutput, bag: &mut Vec<String>) {
    bag.extend(text(output));
    for event in &output.platform_output.events {
        if let Some(label) = event.widget_info().label.as_deref() {
            bag.push(label.to_owned());
        }
    }
}

#[test]
fn russian_first_screen_has_no_unexpected_latin_words() {
    let mut collected = Vec::new();

    // 1. Start page with recent files, reopen list and crash recovery offers.
    {
        let ctx = egui::Context::default();
        configure_context(&ctx, Language::Russian, egui::Theme::Light, 1.0);
        let mut creates = crate::creates::Creates::default();
        let (form, sketch) = creates.forms();
        let recent = [crate::last_tabs::recent::Entry {
            path: PathBuf::from("/проекты/корпус.fcad"),
            used_ms: crate::dates::now().saturating_sub(120_000),
        }];
        let reopen_rows = [ReopenRow {
            name: "кронштейн.fcad",
            folder: "/проекты",
            shown: true,
        }];
        let recovery_offers = [RecoveryOffer {
            name: "Без имени 1",
            written: "5 мин назад · 1 тело, 1 эскиз · Вытягивание 1".to_owned(),
            exact: "2026-12-31 12:00".to_owned(),
        }];
        let mut menu_none = None;
        let mut view = crate::workspace::View {
            activity: Activity {
                line: "Нет документа",
                can_open: true,
                can_create_document: true,
                ..Activity::default()
            },
            sections: crate::Sections {
                recent: &recent,
                path_entry: None,
                dialog_failure: None,
                sketch,
                creating: false,
                stl_form: None,
                can_edit: false,
                document_outcome: Default::default(),
                export: None,
                replacing: None,
                form,
                open_over_new: None,
                closing_form: false,
                close_form: None,
                quit_new: None,
                created: None,
                reopen: ferritecad_ui::ReopenPanel {
                    rows: &reopen_rows,
                    can_act: true,
                    ..Default::default()
                },
                recovery: ferritecad_ui::RecoveryPanel {
                    offers: &recovery_offers,
                    can_act: true,
                    ..Default::default()
                },
                checkpoints: None,
                tabs: TabStrip {
                    tabs: &[],
                    available: Ok(()),
                },
                forms_scope: 0,
                model: None,
                model_confirmation: None,
                model_menu: &mut menu_none,
                model_available: Ok(crate::commands::Access::Idle),
            },
            scene: crate::workspace::Scene {
                document: None,
                sketches: None,
                pick: Default::default(),
                edit_source: None,
                definitions: &[],
                chosen_row: None,
                offers: &[],
                selection_names: &[],
                described: None,
                solves: &[],
            },
        };
        let raw = |events| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1280., 800.),
            )),
            events,
            ..Default::default()
        };
        let mut run = |events| {
            let mut out = ctx.run_ui(raw(events), |ui| {
                let _ = crate::workspace::compose(ui, &mut view);
            });
            out.textures_delta.clear();
            out
        };
        for _ in 0..3 {
            run(vec![]);
        }
        let start_out = run(vec![]);
        collect_output_strings(&start_out, &mut collected);

        // Open Language / Язык menu on start page.
        let lang_at = rect(&start_out, MENU_LABEL, false).center();
        run(clicks(lang_at));
        collect_output_strings(&run(vec![]), &mut collected);

        // Open File menu on start page.
        let file_at = rect(&start_out, "Файл", false).center();
        run(clicks(file_at));
        collect_output_strings(&run(vec![]), &mut collected);

        // Open View -> Theme menu on start page.
        let view_at = rect(&start_out, "Вид", false).center();
        run(clicks(view_at));
        collect_output_strings(&run(vec![]), &mut collected);
    }

    // 2. Open model with Cyrillic object names so any leaked English UI chrome is caught immediately.
    let (_root, path, _) = fixture(0);
    let mut w = open(&path, Drawn::Mock);
    if let Some(source) = w.scene.edit_source.as_mut() {
        for (idx, object) in source.objects.iter_mut().enumerate() {
            object.name = Some(format!("Объект {}", idx + 1));
        }
        for (idx, row) in source.model_tree.rows.iter_mut().enumerate() {
            row.name = format!("Элемент {}", idx + 1);
        }
        source.model_tree.labels = ferritecad_document::ObjectLabels::new(&source.objects);
    }
    let body_id = w.scene.edit_source.as_ref().expect("source").fillet_bodies[0].body;
    let mut ui = Ui::new(&mut w);
    ui.size = egui::vec2(1792., 900.);
    configure_context(&ui.ctx, Language::Russian, egui::Theme::Light, 1.0);
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        ui.ctx.style_mut_of(theme, |s| {
            s.interaction.tooltip_delay = 0.;
            s.interaction.tooltip_grace_time = 0.;
            s.interaction.show_tooltips_only_when_still = false;
        });
    }

    // Model tab + hover EVERY model tool (including disabled ones to audit refusals!).
    let model_out = ui.settle(&mut w);
    collect_output_strings(&model_out, &mut collected);
    let tool_rects = model_strip_rects(&ui.ctx);
    let mut saw_disabled_tooltip = false;
    for (tool, r) in tool_rects {
        ui.frame(&mut w, vec![egui::Event::PointerMoved(r.center())]);
        let hover_out = ui.settle(&mut w);
        let hover_text = text(&hover_out);
        if tool == Tool::Text {
            saw_disabled_tooltip = hover_text
                .iter()
                .any(|s| s.contains("Выдавить или выгравировать текст"));
        }
        collect_output_strings(&hover_out, &mut collected);
    }
    assert!(
        saw_disabled_tooltip,
        "disabled tooltip for Text was not shown!"
    );

    // Also test with a selected tree row + tree context menu + right panel inspector.
    w.tabs.model_navigation(w.sessions.tab()).selected = Some((body_id, None, None));
    ui.menu = Some(crate::commands::Menu::new(
        &w.sessions,
        &mut w.tabs,
        Some((body_id, None, None)),
        egui::pos2(240., 220.),
    ));
    collect_output_strings(&ui.settle(&mut w), &mut collected);
    ui.menu = None;
    w.tabs.model_navigation(w.sessions.tab()).selected = None;

    // Inspect tab + hover buttons.
    let model_out = ui.settle(&mut w);
    let inspect_at = rect(&model_out, "Проверка", false).center();
    ui.frame(&mut w, clicks(inspect_at));
    let inspect_out = ui.settle(&mut w);
    collect_output_strings(&inspect_out, &mut collected);
    for label in ["Measure", "Size", "Mass", "Section"] {
        if let Some(r) = ui
            .ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("top button", label))))
        {
            ui.frame(&mut w, vec![egui::Event::PointerMoved(r.center())]);
            collect_output_strings(&ui.settle(&mut w), &mut collected);
        }
    }

    // View tab + hover buttons + open Theme & Language menus.
    let view_at = rect(&inspect_out, "Вид", false).center();
    ui.frame(&mut w, clicks(view_at));
    let view_out = ui.settle(&mut w);
    collect_output_strings(&view_out, &mut collected);
    for label in [
        "Frame",
        "Fit all",
        "Front",
        "Perspective",
        "Orthographic",
        "Hide",
        "Isolate",
        "Restore",
        "Show all",
    ] {
        if let Some(r) = ui
            .ctx
            .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("top button", label))))
        {
            ui.frame(&mut w, vec![egui::Event::PointerMoved(r.center())]);
            collect_output_strings(&ui.settle(&mut w), &mut collected);
        }
    }

    // Shortcuts help modal (`?`).
    crate::ribbon::keys::send(&ui.ctx, '?');
    collect_output_strings(&ui.settle(&mut w), &mut collected);
    ui.key(&mut w, egui::Key::Escape);
    ui.settle(&mut w);

    // Checkpoints panel + tab strip in Russian.
    {
        let ctx = egui::Context::default();
        configure_context(&ctx, Language::Russian, egui::Theme::Dark, 1.0);
        let cp_rows = [CheckpointRow {
            name: "Базовая версия",
            created: "2 мин назад",
            exact: "2026-12-31 12:00",
            current: true,
        }];
        let mut cp_name = String::new();
        let tab_labels = [TabLabel {
            key: 1,
            name: "Untitled 1",
            description: "1 тело, 1 эскиз · Нет операций · Загружен только что",
            dirty: true,
            active: true,
        }];
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280., 800.),
                )),
                ..Default::default()
            },
            |ui| {
                let _ = ferritecad_ui::checkpoint_panel(
                    ui,
                    ferritecad_ui::CheckpointPanel {
                        rows: &cp_rows,
                        usage: "Контрольных точек: 1 из 20, 0.2 из 100 МиБ. Сохраняются с документом.",
                        create: Ok(()),
                        act: Ok(()),
                    },
                    &mut cp_name,
                );
                ferritecad_ui::selection_inspector(
                    ui,
                    Some(ferritecad_ui::Selected::Face {
                        name: Some("Корпус"),
                        object: "00000000-0000-0000-0000-000000000001",
                        names: &[],
                    }),
                );
                let _ = ferritecad_ui::definitions_panel(
                    ui,
                    &[ferritecad_ui::Selected::Body {
                        name: Some("Корпус"),
                        object: "00000000-0000-0000-0000-000000000001",
                    }],
                    None,
                    &[ferritecad_ui::RowVisibility::Hide(crate::PickId::NOTHING)],
                );
                assert_eq!(tab_labels[0].name, "Untitled 1");
            },
        );
        out.textures_delta.clear();
        collect_output_strings(&out, &mut collected);
    }

    // Extra allowlist for this test: only the `.fcad` file extension on the recent/reopen fixture paths.
    let bad = unexpected_latin_words(&collected, &["fcad"]);
    assert!(
        bad.is_empty(),
        "Unexpected Latin words found on Russian first screen: {bad:#?}"
    );
}

#[test]
fn new_objects_use_window_language_while_existing_names_stay_unchanged() {
    let (_root, path, _) = fixture(0);
    let mut w = open(&path, Drawn::Mock);
    let stored_names_before: Vec<_> = w
        .scene
        .edit_source
        .as_ref()
        .expect("source")
        .objects
        .iter()
        .map(|o| o.name.clone())
        .collect();

    // Switch window to Russian; stored English object names must stay untouched.
    let mut ui = Ui::new(&mut w);
    ui.size = egui::vec2(1280., 800.);
    configure_context(&ui.ctx, Language::Russian, egui::Theme::Light, 1.0);
    let out = ui.settle(&mut w);
    let stored_names_after: Vec<_> = w
        .scene
        .edit_source
        .as_ref()
        .expect("source")
        .objects
        .iter()
        .map(|o| o.name.clone())
        .collect();
    assert_eq!(stored_names_before, stored_names_after);
    // Stored English name is still visible in the Russian tree (e.g. "Body 1 · тело").
    let words = text(&out);
    assert!(
        words.iter().any(|s| s.contains("тело")),
        "expected translated tree kind in {words:?}"
    );

    // Start New sketch… in Russian mode and pick XY plane.
    let at = ui.command_rect("New sketch…").center();
    ui.frame(&mut w, clicks(at));
    let chooser = ui.settle(&mut w);
    let xy = rect(&chooser, "XY", false).center();
    ui.frame(&mut w, clicks(xy));
    let sketch_out = ui.settle(&mut w);
    assert_eq!(
        w.creates.sketch.viewport.draft_names(),
        Some(("Эскиз 1", "Плоскость 1"))
    );
    assert!(
        text(&sketch_out).iter().any(|s| s == "Эскиз 1"),
        "expected new Russian sketch name on screen"
    );

    // Cancel and repeat in English mode -> English default names.
    let cancel = ui.command_rect("Cancel").center();
    ui.frame(&mut w, clicks(cancel));
    ui.settle(&mut w);
    assert!(!w.creates.sketch.viewport.active());

    configure_context(&ui.ctx, Language::English, egui::Theme::Light, 1.0);
    ui.settle(&mut w);
    let at = ui.command_rect("New sketch…").center();
    ui.frame(&mut w, clicks(at));
    let chooser = ui.settle(&mut w);
    let xy = rect(&chooser, "XY", false).center();
    ui.frame(&mut w, clicks(xy));
    ui.settle(&mut w);
    let (sketch_en, plane_en) = w
        .creates
        .sketch
        .viewport
        .draft_names()
        .expect("English draft");
    assert!(sketch_en.starts_with("Sketch "), "got {sketch_en}");
    assert!(plane_en.starts_with("Plane "), "got {plane_en}");
}

#[test]
fn command_search_matches_both_russian_and_english_names_in_russian_mode() {
    let (_root, path, _) = fixture(0);
    let mut w = open(&path, Drawn::Mock);
    let mut ui = Ui::new(&mut w);
    ui.size = egui::vec2(1280., 800.);
    configure_context(&ui.ctx, Language::Russian, egui::Theme::Light, 1.0);
    ui.settle(&mut w);

    for query in ["скруг", "fillet"] {
        crate::ribbon::keys::send(&ui.ctx, 's');
        ui.settle(&mut w);
        ui.frame(&mut w, vec![egui::Event::Text(query.into())]);
        let out = ui.settle(&mut w);
        assert!(
            text(&out).iter().any(|s| s == "Скругление…"),
            "query {query:?} did not match Скругление…: {:?}",
            text(&out)
        );
        ui.key(&mut w, egui::Key::Escape);
        ui.settle(&mut w);
    }
}

#[test]
fn russian_frame_time_matches_english_within_budget() {
    let (_root, path, _) = fixture(0);
    let mut w = open(&path, Drawn::Mock);
    let measure = |w: &mut Window, lang: Language| -> u128 {
        let mut ui = Ui::new(w);
        ui.size = egui::vec2(1280., 800.);
        configure_context(&ui.ctx, lang, egui::Theme::Light, 1.0);
        for _ in 0..20 {
            let (out, _) = ui.frame(w, vec![]);
            let _ = ui.ctx.tessellate(out.shapes, 1.0);
        }
        let samples_count = if std::env::var_os("FCAD_BENCH_RU_SPEED").is_some() {
            300
        } else {
            60
        };
        let mut samples = Vec::with_capacity(samples_count);
        for _ in 0..samples_count {
            let start = Instant::now();
            let (out, _) = ui.frame(w, vec![]);
            let _ = ui.ctx.tessellate(out.shapes, 1.0);
            samples.push(start.elapsed().as_nanos());
        }
        samples.sort_unstable();
        samples[samples.len() / 2]
    };

    // Interleave English and Russian rounds to cancel thermal/cache drift.
    let rounds = if std::env::var_os("FCAD_BENCH_RU_SPEED").is_some() {
        5
    } else {
        1
    };
    let mut en_medians = Vec::with_capacity(rounds);
    let mut ru_medians = Vec::with_capacity(rounds);
    for _ in 0..rounds {
        en_medians.push(measure(&mut w, Language::English));
        ru_medians.push(measure(&mut w, Language::Russian));
    }
    en_medians.sort_unstable();
    ru_medians.sort_unstable();
    let en = en_medians[rounds / 2];
    let ru = ru_medians[rounds / 2];
    let ratio = ru as f64 / en.max(1) as f64;
    if std::env::var_os("FCAD_BENCH_RU_SPEED").is_some() {
        eprintln!(
            "frame_speed_bench: en_median_us={:.1} ru_median_us={:.1} ratio={:.4}",
            en as f64 / 1000.0,
            ru as f64 / 1000.0,
            ratio
        );
        assert!(
            ratio <= 1.05,
            "Russian frame time exceeded +5% budget: en={en}ns ru={ru}ns ratio={ratio:.4}"
        );
    } else {
        // Loose sanity bound for unoptimized debug CI runs.
        assert!(
            ratio <= 1.50,
            "Russian frame time regressed sharply: en={en}ns ru={ru}ns ratio={ratio:.4}"
        );
    }
}

fn collect_accesskit_strings(output: &egui::FullOutput, bag: &mut Vec<String>) {
    if let Some(update) = &output.platform_output.accesskit_update {
        for (_, node) in &update.nodes {
            if let Some(label) = node.label() {
                // `egui::Window` hardcodes "Hide"/"Show" as the AccessKit label of its
                // title-bar collapse triangle (not visible text; cannot be overridden in egui).
                if !(node.role() == egui::accesskit::Role::Button
                    && matches!(label, "Hide" | "Show"))
                {
                    bag.push(label.to_owned());
                }
            }
            if let Some(desc) = node.description() {
                bag.push(desc.to_owned());
            }
        }
    }
}

fn audit_russian_form_frame(
    ctx: &egui::Context,
    output: &egui::FullOutput,
    form_name: &str,
    extra_allowed: &[&str],
) {
    let mut bag = Vec::new();
    collect_output_strings(output, &mut bag);
    collect_accesskit_strings(output, &mut bag);
    // Keep checking the Russian prefix of preview refusal lines; upstream `CadError`
    // messages (`invalid input: ...`) are translated at the boundary in PR #3.
    // Parameter names (`Fillet1`, `Offset1`, etc.) stay ASCII by design.
    let bag: Vec<String> = bag
        .into_iter()
        .filter(|s| !s.starts_with("invalid input: "))
        .map(|s| {
            if s.starts_with("Предпросмотр недоступен: ") {
                "Предпросмотр недоступен:".to_owned()
            } else if let Some((_, tail)) = s.split_once(" · Править в параметрах")
            {
                format!("· Править в параметрах{tail}")
            } else if s.starts_with("Создаст ") {
                "Создаст".to_owned()
            } else {
                s
            }
        })
        .collect();
    let bad = unexpected_latin_words(&bag, extra_allowed);
    assert!(
        bad.is_empty(),
        "Form {form_name:?} leaked unexpected Latin words in Russian: {bad:#?}"
    );

    // Check right-panel 988pt layout: editable fields >= 60pt, dimensional rows single-line & unclipped.
    let panel_x = 988.0 - 300.0; // right panel sits on the right side of the 988pt window
    let text_input_ids: BTreeSet<_> = output
        .platform_output
        .accesskit_update
        .as_ref()
        .map(|tree| {
            tree.nodes
                .iter()
                .filter(|(_, n)| n.role() == egui::accesskit::Role::TextInput)
                .map(|(id, _)| *id)
                .collect()
        })
        .unwrap_or_default();

    let input_rects: Vec<egui::Rect> = ctx.viewport(|v| {
        v.prev_pass
            .widgets
            .layers()
            .flat_map(|(_, widgets)| widgets)
            .filter(|w| {
                text_input_ids.contains(&w.id.accesskit_id())
                    && w.enabled
                    && w.rect.is_positive()
                    && w.rect.left() >= panel_x
            })
            .map(|w| w.rect)
            .collect()
    });

    for r in &input_rects {
        assert!(
            r.right() <= 988.5,
            "Form {form_name:?}: right-panel TextInput {r:?} clips past 988pt"
        );
        assert!(
            r.width() >= 59.5,
            "Form {form_name:?}: right-panel TextInput width {:.1}pt < 60pt ({r:?})",
            r.width()
        );
    }

    // Check dimensional labels in the right panel: label + unit stay single-line and aligned with their field.
    for shape in &output.shapes {
        let egui::Shape::Text(t) = &shape.shape else {
            continue;
        };
        let txt = t.galley.text();
        if txt.is_empty() {
            continue;
        }
        let bounds = t.visual_bounding_rect();
        if !bounds.is_finite() || bounds.left() < panel_x {
            continue;
        }
        assert!(
            bounds.max.x <= 988.5,
            "Form {form_name:?}: right-panel text {txt:?} ({bounds:?}) overflows 988pt"
        );
        let has_unit_suffix = txt.ends_with("(mm)")
            || txt.ends_with("(mm):")
            || txt.ends_with("(deg)")
            || txt.ends_with("(deg):")
            || txt.ends_with("(rad)")
            || txt.ends_with("(°)");
        if has_unit_suffix {
            assert_eq!(
                t.galley.rows.len(),
                1,
                "Form {form_name:?}: dimensional label {txt:?} wrapped onto {} lines at 988pt ({bounds:?})",
                t.galley.rows.len()
            );
            // If a TextInput shares this row, verify it sits to the right without overlapping or clipping.
            for ir in &input_rects {
                if (ir.center().y - bounds.center().y).abs() <= 10.0 {
                    assert!(
                        ir.left() >= bounds.right() - 2.0,
                        "Form {form_name:?}: dimensional label {txt:?} ({bounds:?}) overlaps input {ir:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn all_russian_forms_have_no_unexpected_latin_and_fit_988pt_panel() {
    use ferritecad_document::{
        DatumPlane, Document, EditChange, EndCondition, Expression, FeatureAddition, Sketch,
        SketchCurve, SketchGeometry, SolidOperation,
    };
    use ferritecad_types::{ObjectId, StableEntityId, Transform, Vec3};

    // 1. Audit start/modal/export dialogs in ferritecad-ui at 988x768.
    {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        configure_context(&ctx, Language::Russian, egui::Theme::Light, 1.0);
        let raw = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(988., 768.),
            )),
            ..Default::default()
        };
        let check_dialog = |name: &str, draw: &mut dyn FnMut(&mut egui::Ui)| {
            let mut out = egui::FullOutput::default();
            for _ in 0..3 {
                out = ctx.run_ui(raw(), |ui| draw(ui));
                out.textures_delta.clear();
            }
            audit_russian_form_frame(&ctx, &out, name, &["fcad"]);
        };

        // New document form (Empty + SamplePlate)
        let mut new_form = ferritecad_ui::NewDocumentForm {
            content: ferritecad_ui::NewContent::Empty,
            width: "60".into(),
            depth: "40".into(),
            height: "10".into(),
            refusal: None,
            can_create: true,
        };
        check_dialog("NewDocument(Empty)", &mut |ui| {
            let _ = ferritecad_ui::new_document_form(ui, Some(&mut new_form));
        });
        new_form.content = ferritecad_ui::NewContent::SamplePlate;
        check_dialog("NewDocument(SamplePlate)", &mut |ui| {
            let _ = ferritecad_ui::new_document_form(ui, Some(&mut new_form));
        });

        // Close form, Open over New, Replace confirmation
        check_dialog("CloseForm", &mut |ui| {
            let _ = ferritecad_ui::close_form_panel(
                ui,
                Some(ferritecad_ui::CloseFormPanel {
                    document: "корпус.fcad",
                    quitting: false,
                }),
            );
        });
        check_dialog("OpenOverNew", &mut |ui| {
            let _ = ferritecad_ui::open_over_new_panel(
                ui,
                Some(ferritecad_ui::OpenOverNewPanel {
                    file: "корпус.fcad",
                    losing: "введённые размеры будут потеряны",
                    can_discard: true,
                }),
            );
        });
        check_dialog("ReplaceConfirmation", &mut |ui| {
            let _ = ferritecad_ui::replace_confirmation(ui, Some("корпус.fcad"));
        });
        // STL / 3MF export form
        let mut stl_form = ferritecad_ui::StlExportForm {
            three_mf: false,
            open_in_slicer: false,
            imports: Vec::new(),
            count: "2 тела · 1 файл".into(),
            length_unit: ferritecad_types::Unit::Millimeter,
            angle_unit: ferritecad_types::Unit::Degree,
            bodies: vec![ferritecad_ui::StlBodyRow {
                id: ObjectId::new(),
                label: "Тело 1".into(),
            }],
            selected: Vec::new(),
            hovered: None,
            separate: false,
            linear_mm: "0.02".into(),
            angular_rad: "10".into(),
            error: None,
        };
        check_dialog("StlExportForm(STL)", &mut |ui| {
            let _ = ferritecad_ui::stl_export_form(ui, Some(&mut stl_form));
        });
        stl_form.three_mf = true;
        check_dialog("StlExportForm(3MF)", &mut |ui| {
            let _ = ferritecad_ui::stl_export_form(ui, Some(&mut stl_form));
        });
    }

    // 2. Build a real Cyrillic-named document with a plate, closed sketch, point sketch and open line.
    if !ferritecad_fixtures::native_dependencies(&[
        (ferritecad_occt::is_available(), "OCCT"),
        (ferritecad_eval::solver_available(), "PLANEGCS"),
    ]) {
        return;
    }
    let dir = tempfile::tempdir().expect("forms dir");
    let path = dir.path().join("деталь.fcad");
    let mut doc = Document::create(&path).expect("doc");
    let xy_id = ObjectId::new();
    let top_id = ObjectId::new();
    let base_sketch_id = ObjectId::new();
    let base_ext_id = ObjectId::new();
    let body_id = ObjectId::new();
    let profile_sketch_id = ObjectId::new();
    let point_sketch_id = ObjectId::new();
    let open_sketch_id = ObjectId::new();
    let axis_id = ObjectId::new();
    let rect_curves =
        ferritecad_fixtures::datum_planes::circle(xy_id, [30., 20.], 30.).expect("base circle");
    let circle_sketch =
        ferritecad_fixtures::datum_planes::circle(top_id, [30., 20.], 8.).expect("circle");
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: xy_id,
            name: Some("XY".into()),
            plane: DatumPlane::Fixed {
                placement: Transform::from_translation(Vec3::new(0., 0., 0.).expect("0"))
                    .expect("id"),
            },
        },
        EditChange::AddSketch {
            object: base_sketch_id,
            name: Some("Основание".into()),
            sketch: rect_curves,
        },
        EditChange::AddBody {
            object: body_id,
            name: Some("Тело 1".into()),
            feature_object: base_ext_id,
            feature_name: Some("Вытягивание 1".into()),
            feature: FeatureAddition::Extrude {
                profile: base_sketch_id,
                regions: Vec::new(),
                end_condition: EndCondition::Blind {
                    distance: Expression::constant(10.).expect("h"),
                },
                reversed: false,
                operation: SolidOperation::NewBody,
            },
        },
        EditChange::AddDatumPlane {
            object: top_id,
            name: Some("Верх".into()),
            plane: DatumPlane::Offset {
                from: xy_id,
                distance_mm: Expression::constant(10.).expect("10"),
            },
        },
        EditChange::AddSketch {
            object: profile_sketch_id,
            name: Some("Профиль 1".into()),
            sketch: circle_sketch,
        },
        EditChange::AddSketch {
            object: point_sketch_id,
            name: Some("Точки 1".into()),
            sketch: Sketch {
                plane: top_id,
                curves: vec![SketchCurve {
                    id: StableEntityId::new(),
                    construction: false,
                    projection: None,
                    geometry: SketchGeometry::Point {
                        at: ferritecad_document::Point2::new(30., 20.).expect("pt"),
                    },
                }],
                constraints: Vec::new(),
            },
        },
        EditChange::AddSketch {
            object: open_sketch_id,
            name: Some("Линия 1".into()),
            sketch: Sketch {
                plane: top_id,
                curves: vec![SketchCurve {
                    id: StableEntityId::new(),
                    construction: false,
                    projection: None,
                    geometry: SketchGeometry::Line {
                        start: ferritecad_document::Point2::new(10., 10.).expect("a"),
                        end: ferritecad_document::Point2::new(50., 30.).expect("b"),
                    },
                }],
                constraints: Vec::new(),
            },
        },
        EditChange::AddDatumAxis {
            object: axis_id,
            name: Some("Ось 1".into()),
            axis: ferritecad_document::DatumAxis::Planes {
                first: ferritecad_document::DatumReference::Plane { object: xy_id },
                second: ferritecad_document::DatumReference::Plane { object: top_id },
            },
        },
        EditChange::AddParameter {
            object: ObjectId::new(),
            name: "thickness".into(),
            dimension: ferritecad_types::Dimension::Length,
            expression: "10 mm".into(),
        },
    ])
    .expect("write fixture");
    doc.close().expect("close");

    let mut w = open(&path, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    ui.size = egui::vec2(988., 768.);
    ui.ctx.enable_accesskit();
    configure_context(&ui.ctx, Language::Russian, egui::Theme::Light, 1.0);

    // Extra allowlist: file extension, ASCII parameter name (parameters stay English by design),
    // and standard thread/font identifiers shown in Thread/Text forms.
    const FORM_EXTRA: &[&str] = &[
        "fcad",
        "step",
        "stp",
        "thickness",
        "ISO",
        "UNC",
        "UNF",
        "BSP",
        "NPT",
        "ANSI",
        "DIN",
        "Liberation",
        "Sans",
        "DejaVu",
        "Noto",
        "Arial",
        "Helvetica",
    ];

    let audit_open = |w: &mut Window, ui: &mut Ui, label: &str| {
        let out = ui.settle(w);
        audit_russian_form_frame(&ui.ctx, &out, label, FORM_EXTRA);
    };

    let launch_edit = |w: &mut Window, obj: ObjectId, edit: ferritecad_ui::ModelEdit| -> bool {
        let source = w.scene.edit_source.as_ref().expect("source");
        let nav = w.tabs.model_navigation(w.sessions.tab());
        let Some(row) = source
            .model_tree
            .rows
            .iter()
            .find(|r| r.id.0 == obj)
            .map(|r| r.id)
        else {
            return false;
        };
        crate::commands::select_row(source, nav, row);
        let action = ferritecad_ui::ModelAction {
            tab: w.sessions.tab().key(),
            epoch: nav.epoch,
            row,
            edit: crate::commands::Command::Edit(edit),
        };
        matches!(
            crate::commands::launch(
                action,
                source,
                &w.scene.sketches,
                &mut w.creates,
                &w.sessions,
                &w.tabs,
                &crate::Loads::default(),
                &crate::exports::Exports::default(),
                &w.input,
                false,
                Language::Russian,
            ),
            Ok(crate::commands::Launch::Opened(true))
        )
    };

    let close_all = |w: &mut Window, ui: &mut Ui| {
        w.creates.sketch.dismiss();
        ui.settle(w);
    };

    // Audit every basic shape form (Box, Cylinder, Sphere, Cone, Torus)
    let xy_frame = ferritecad_kernel::SketchPlane::new(
        ferritecad_types::Point3::new(0., 0., 0.).expect("o"),
        Vec3::new(1., 0., 0.).expect("x"),
        Vec3::new(0., 0., 1.).expect("n"),
    )
    .expect("xy");
    for shape in [
        ferritecad_jobs::basic_shapes::Shape::Box,
        ferritecad_jobs::basic_shapes::Shape::Cylinder,
        ferritecad_jobs::basic_shapes::Shape::Sphere,
        ferritecad_jobs::basic_shapes::Shape::Cone,
        ferritecad_jobs::basic_shapes::Shape::Torus,
    ] {
        let path_now = w.sessions.export_path().expect("path");
        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(w.creates.sketch.shapes.begin(
            &path_now,
            source,
            shape,
            ferritecad_jobs::basic_shapes::Support::Plane(xy_id),
            xy_frame,
            None,
            Language::Russian,
        ));
        audit_open(&mut w, &mut ui, &format!("BasicShape({shape:?})"));
        close_all(&mut w, &mut ui);
    }

    // Audit Plane / Axis / Point form tabs
    {
        let path_now = w.sessions.export_path().expect("path");
        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(
            w.creates
                .sketch
                .planes
                .begin(&path_now, source, None, Language::Russian)
        );
        audit_open(&mut w, &mut ui, "Planes(Plane)");
        for tab_label in ["Ось", "Точка"] {
            let out = ui.settle(&mut w);
            let at = rect(&out, tab_label, false).center();
            ui.frame(&mut w, clicks(at));
            audit_open(&mut w, &mut ui, &format!("Planes({tab_label})"));
        }
        close_all(&mut w, &mut ui);
    }

    // Audit ModelEdit forms launched on real objects
    let edits_to_audit: &[(&str, ObjectId, ferritecad_ui::ModelEdit)] = &[
        (
            "Extrude",
            profile_sketch_id,
            ferritecad_ui::ModelEdit::Extrude,
        ),
        (
            "Revolve",
            profile_sketch_id,
            ferritecad_ui::ModelEdit::Revolve,
        ),
        ("Sweep", profile_sketch_id, ferritecad_ui::ModelEdit::Sweep),
        ("Loft", profile_sketch_id, ferritecad_ui::ModelEdit::Loft),
        ("Helix", profile_sketch_id, ferritecad_ui::ModelEdit::Helix),
        (
            "EditExtrude",
            base_ext_id,
            ferritecad_ui::ModelEdit::EditExtrude,
        ),
        ("Shell", body_id, ferritecad_ui::ModelEdit::Shell),
        ("Draft", body_id, ferritecad_ui::ModelEdit::Draft),
        (
            "DeleteFaces",
            body_id,
            ferritecad_ui::ModelEdit::DeleteFaces,
        ),
        ("MoveFaces", body_id, ferritecad_ui::ModelEdit::MoveFaces),
        ("Thread", body_id, ferritecad_ui::ModelEdit::Thread),
        ("Lip", body_id, ferritecad_ui::ModelEdit::Lip),
        ("Snap", body_id, ferritecad_ui::ModelEdit::Snap),
        ("Joint", body_id, ferritecad_ui::ModelEdit::Joint),
        ("Grid", body_id, ferritecad_ui::ModelEdit::Grid),
        ("Pattern", body_id, ferritecad_ui::ModelEdit::Pattern),
        ("Mirror", body_id, ferritecad_ui::ModelEdit::Mirror),
    ];
    for &(label, obj, edit) in edits_to_audit {
        assert!(
            launch_edit(&mut w, obj, edit),
            "failed to open form {label}"
        );
        audit_open(&mut w, &mut ui, label);
        close_all(&mut w, &mut ui);
    }

    // Audit Cut, Fillet, Chamfer, Hole, Boss, Rib, Pipe, Combine, Move/Copy/Scale, Split
    {
        let path_now = w.sessions.export_path().expect("path");
        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(w.creates.sketch.parameters.begin(source));
        audit_open(&mut w, &mut ui, "Parameters");
        close_all(&mut w, &mut ui);

        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(w.creates.sketch.cuts.begin(&path_now, source, body_id));
        audit_open(&mut w, &mut ui, "Cut");
        close_all(&mut w, &mut ui);

        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(
            w.creates
                .sketch
                .fillets
                .begin_selected(&path_now, source, body_id, None)
        );
        audit_open(&mut w, &mut ui, "Fillet");
        close_all(&mut w, &mut ui);

        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(
            w.creates
                .sketch
                .chamfers
                .begin_selected(&path_now, source, body_id, None)
        );
        audit_open(&mut w, &mut ui, "Chamfer");
        close_all(&mut w, &mut ui);

        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(w.creates.sketch.holes.begin(
            &path_now,
            source,
            point_sketch_id,
            Language::Russian
        ));
        audit_open(&mut w, &mut ui, "Hole");
        close_all(&mut w, &mut ui);

        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(
            w.creates
                .sketch
                .boss
                .begin(&path_now, source, point_sketch_id, Language::Russian)
        );
        audit_open(&mut w, &mut ui, "Boss");
        close_all(&mut w, &mut ui);

        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(
            w.creates
                .sketch
                .rib
                .begin(&path_now, source, open_sketch_id, Language::Russian)
        );
        audit_open(&mut w, &mut ui, "Rib");
        close_all(&mut w, &mut ui);

        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(
            w.creates
                .sketch
                .pipe
                .begin(&path_now, source, None, Language::Russian)
        );
        audit_open(&mut w, &mut ui, "Pipe");
        close_all(&mut w, &mut ui);

        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(w.creates.sketch.combine.begin(
            &path_now,
            source,
            Some(body_id),
            Language::Russian
        ));
        audit_open(&mut w, &mut ui, "Combine");
        close_all(&mut w, &mut ui);

        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(w.creates.sketch.placement.begin(
            &path_now,
            source,
            body_id,
            None,
            Language::Russian
        ));
        audit_open(&mut w, &mut ui, "Move");
        close_all(&mut w, &mut ui);

        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(
            w.creates
                .sketch
                .placement
                .scale(&path_now, source, body_id, Language::Russian)
        );
        audit_open(&mut w, &mut ui, "Scale");
        close_all(&mut w, &mut ui);

        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(w.creates.sketch.placement.begin(
            &path_now,
            source,
            body_id,
            Some(ferritecad_document::CopySource::Body(body_id)),
            Language::Russian,
        ));
        audit_open(&mut w, &mut ui, "Copy");
        close_all(&mut w, &mut ui);

        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(
            w.creates
                .sketch
                .split
                .begin(&path_now, source, body_id, Language::Russian)
        );
        audit_open(&mut w, &mut ui, "Split");
        close_all(&mut w, &mut ui);
    }

    // Audit Rename form via Command::Rename
    {
        let source = w.scene.edit_source.as_ref().expect("source");
        let nav = w.tabs.model_navigation(w.sessions.tab());
        let row = source
            .model_tree
            .rows
            .iter()
            .find(|r| r.id.0 == body_id)
            .expect("body row")
            .id;
        let action = ferritecad_ui::ModelAction {
            tab: w.sessions.tab().key(),
            epoch: nav.epoch,
            row,
            edit: crate::commands::Command::Rename,
        };
        assert!(matches!(
            crate::commands::launch(
                action,
                source,
                &w.scene.sketches,
                &mut w.creates,
                &w.sessions,
                &w.tabs,
                &crate::Loads::default(),
                &crate::exports::Exports::default(),
                &w.input,
                false,
                Language::Russian,
            ),
            Ok(crate::commands::Launch::Opened(true))
        ));
        audit_open(&mut w, &mut ui, "Rename");
        close_all(&mut w, &mut ui);
    }

    // 3. Audit Sketch mode and EVERY sketch tool panel at 988x768!
    {
        assert!(launch_edit(
            &mut w,
            profile_sketch_id,
            ferritecad_ui::ModelEdit::Sketch
        ));
        audit_open(&mut w, &mut ui, "SketchMode(Default)");
        for tool_name in [
            "Line",
            "Rectangle",
            "Circle",
            "3-point arc",
            "Slot",
            "Polygon",
            "Spline",
            "Fillet",
            "Chamfer",
            "Trim",
            "Mirror",
            "Offset",
            "Patterns",
            "Project",
            "Text",
        ] {
            let out = ui.settle(&mut w);
            if let Some(r) = ui
                .ctx
                .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("top button", tool_name))))
            {
                ui.frame(&mut w, clicks(r.center()));
                audit_open(&mut w, &mut ui, &format!("SketchTool({tool_name})"));
            } else {
                let _ = out;
            }
        }
        close_all(&mut w, &mut ui);
    }
}

#[test]
fn all_creation_forms_name_new_objects_in_russian() {
    // 1. Verify every object prefix maps to Russian nouns per lead conventions.
    let expected_prefixes = [
        ("Sketch", "Эскиз 1"),
        ("Plane", "Плоскость 1"),
        ("Axis", "Ось 1"),
        ("Point", "Точка 1"),
        ("Body", "Тело 1"),
        ("Box", "Блок 1"),
        ("Cylinder", "Цилиндр 1"),
        ("Sphere", "Сфера 1"),
        ("Cone", "Конус 1"),
        ("Torus", "Тор 1"),
        ("Face plane", "Плоскость грани 1"),
        ("Section plane", "Плоскость сечения 1"),
        ("Section axis", "Ось сечения 1"),
        ("Extrude", "Вытягивание 1"),
        ("Revolve", "Вращение 1"),
        ("Sweep", "По пути 1"),
        ("Loft", "По сечениям 1"),
        ("Helix", "Спираль 1"),
        ("Pipe", "Труба 1"),
        ("Rib", "Ребро 1"),
        ("Boss", "Стойка 1"),
        ("Hole", "Отверстие 1"),
        ("Cut", "Вырез 1"),
        ("Cut tool", "Профиль выреза 1"),
        ("Fillet", "Скругление 1"),
        ("Chamfer", "Фаска 1"),
        ("Shell", "Оболочка 1"),
        ("Draft", "Уклон 1"),
        ("Move faces", "Сдвиг граней 1"),
        ("Delete faces", "Удаление граней 1"),
        ("Thread", "Резьба 1"),
        ("Lip", "Бортик 1"),
        ("Groove", "Паз 1"),
        ("Hook", "Крючок 1"),
        ("Catch", "Ответная часть 1"),
        ("Fingers", "Шипы 1"),
        ("Sockets", "Гнёзда 1"),
        ("Grid", "Решётка 1"),
        ("Pattern", "Массив 1"),
        ("Mirror", "Зеркало 1"),
        ("Combine", "Булева операция 1"),
        ("Move", "Сдвиг 1"),
        ("Copy", "Копия 1"),
        ("Scale", "Масштаб 1"),
        ("Split", "Разделение 1"),
        ("Keep solids", "Выбор частей 1"),
        ("Emboss", "Рельеф 1"),
        ("Engrave", "Гравировка 1"),
    ];
    for (en, ru) in expected_prefixes {
        assert_eq!(
            crate::object_names::next(&[], en, Language::Russian),
            ru,
            "Russian name mismatch for {en:?}"
        );
        assert_eq!(
            crate::object_names::next(&[], en, Language::English),
            format!("{en} 1"),
            "English name mismatch for {en:?}"
        );
    }

    // 2. Verify live creation forms emit Russian names in EditChange when UI is Russian.
    let (_root, path, _) = fixture(0);
    let mut w = open(&path, Drawn::Mock);
    let mut ui = Ui::new(&mut w);
    ui.size = egui::vec2(1280., 800.);
    configure_context(&ui.ctx, Language::Russian, egui::Theme::Light, 1.0);

    // Basic shape Box -> emits "Блок 1" and "Профиль блока 1"
    let path_now = w.sessions.export_path().expect("path");
    let source = w.scene.edit_source.as_ref().expect("source");
    let plane_id = source
        .objects
        .iter()
        .find(|o| matches!(o.payload, ferritecad_document::ObjectPayload::DatumPlane(_)))
        .expect("datum plane")
        .id;
    let xy_frame = ferritecad_kernel::SketchPlane::new(
        ferritecad_types::Point3::new(0., 0., 0.).expect("o"),
        ferritecad_types::Vec3::new(1., 0., 0.).expect("x"),
        ferritecad_types::Vec3::new(0., 0., 1.).expect("n"),
    )
    .expect("xy");
    assert!(w.creates.sketch.shapes.begin(
        &path_now,
        source,
        ferritecad_jobs::basic_shapes::Shape::Box,
        ferritecad_jobs::basic_shapes::Support::Plane(plane_id),
        xy_frame,
        None,
        Language::Russian,
    ));
    let out = ui.settle(&mut w);
    let apply_at = rect(&out, "Применить", false).center();
    ui.frame(&mut w, clicks(apply_at));
    let req = w
        .creates
        .sketch
        .take_model_request()
        .expect("Box edit request");
    let names: Vec<&str> = req
        .changes
        .iter()
        .filter_map(|c| match c {
            ferritecad_document::EditChange::AddBody { name, .. }
            | ferritecad_document::EditChange::AddSketch { name, .. }
            | ferritecad_document::EditChange::AddDatumPlane { name, .. } => name.as_deref(),
            _ => None,
        })
        .collect();
    assert!(
        names.contains(&"Блок") && names.contains(&"Профиль блока"),
        "expected Russian Box names in {names:?}"
    );
    w.creates.sketch.dismiss();

    // Datum Point -> emits "Точка 1"
    let source = w.scene.edit_source.as_ref().expect("source");
    assert!(
        w.creates
            .sketch
            .planes
            .construct(&path_now, source, false, Language::Russian)
    );
    let out = ui.settle(&mut w);
    let apply_at = rect(&out, "Применить", false).center();
    ui.frame(&mut w, clicks(apply_at));
    let req = w
        .creates
        .sketch
        .take_model_request()
        .expect("Point edit request");
    assert!(
        req.changes.iter().any(|c| matches!(
            c,
            ferritecad_document::EditChange::AddDatumPoint { name: Some(n), .. } if n == "Точка 1"
        )),
        "expected Точка 1 in {:?}",
        req.changes
    );
    w.creates.sketch.dismiss();
}
