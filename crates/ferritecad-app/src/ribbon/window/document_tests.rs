// SPDX-License-Identifier: MIT
use super::*;
use crate::sketch_mode::tests::widgets::clicks;
use panel::{CLOSE_TAB, TabLabel};

fn frame(
    context: &egui::Context,
    strip: TabStrip<'_>,
    events: Vec<egui::Event>,
) -> (TabChoice, egui::FullOutput) {
    let raw = egui::RawInput {
        events,
        ..Default::default()
    };
    let mut choice = TabChoice::Waiting;
    let mut output = context.run_ui(raw, |ui| {
        ui.horizontal(|ui| choice = documents(ui, strip, false, |_| {}));
    });
    output.textures_delta.clear();
    (choice, output)
}

fn centers(output: &egui::FullOutput, label: &str) -> Vec<egui::Pos2> {
    output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) if text.galley.text() == label => {
                Some(text.visual_bounding_rect().center())
            }
            _ => None,
        })
        .collect()
}

fn texts(output: &egui::FullOutput) -> Vec<String> {
    output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

#[test]
fn tabs_show_names_marks_and_answer_with_their_key_only_when_available() {
    // Two copies of one document can have one name: keys tell them apart.
    let tabs = [
        TabLabel {
            description: "Plate for mounting",
            key: 41,
            name: "plate.fcad",
            dirty: true,
            active: false,
        },
        TabLabel {
            description: "",
            key: 7,
            name: "plate.fcad",
            dirty: false,
            active: true,
        },
        TabLabel {
            description: "",
            key: 9,
            name: "Untitled",
            dirty: true,
            active: false,
        },
    ];
    let reason = "Wait for the current operation to finish.";
    for available in [
        Ok(()),
        Err(TabBlock::Gesture),
        Err(TabBlock::Operation(reason)),
    ] {
        let strip = TabStrip {
            tabs: &tabs,
            available,
        };
        let context = egui::Context::default();
        let (_, output) = frame(&context, strip, Vec::new());
        let all = texts(&output);
        assert_eq!(centers(&output, "*plate.fcad").len(), 1, "{all:?}");
        assert_eq!(centers(&output, "plate.fcad").len(), 1, "{all:?}");
        assert_eq!(centers(&output, "*Untitled").len(), 1, "{all:?}");
        assert_eq!(centers(&output, CLOSE_TAB).len(), 3, "{all:?}");
        // The ribbon explains blocks on hover so the row never grows.
        assert!(!all.iter().any(|t| t == reason));
        let expected = |choice| {
            if available.is_ok() {
                choice
            } else {
                TabChoice::Waiting
            }
        };
        let dirty_copy = centers(&output, "*plate.fcad")[0];
        context.global_style_mut(|s| s.interaction.tooltip_delay = 0.);
        for _ in 0..3 {
            frame(&context, strip, vec![egui::Event::PointerMoved(dirty_copy)]);
        }
        let hover = texts(&frame(&context, strip, vec![]).1);
        let hint = match available {
            Ok(()) => tabs[0].description,
            Err(TabBlock::Gesture) => "Finish the current gesture first.",
            Err(TabBlock::Operation(why)) => why,
        };
        assert!(hover.iter().any(|t| t == hint), "{hover:?}");
        assert_eq!(
            frame(&context, strip, clicks(dirty_copy)).0,
            expected(TabChoice::Show(41))
        );
        let _ = frame(&context, strip, Vec::new());
        // Pressing the shown tab asks for nothing.
        let shown = centers(&output, "plate.fcad")[0];
        assert_eq!(frame(&context, strip, clicks(shown)).0, TabChoice::Waiting);
        let _ = frame(&context, strip, Vec::new());
        let third_close = centers(&output, CLOSE_TAB)[2];
        assert_eq!(
            frame(&context, strip, clicks(third_close)).0,
            expected(TabChoice::Close(9))
        );
    }
    // No document, no row.
    let context = egui::Context::default();
    let (_, output) = frame(
        &context,
        TabStrip {
            tabs: &[],
            available: Ok(()),
        },
        Vec::new(),
    );
    assert!(texts(&output).is_empty());
}

#[test]
fn command_buttons_route_one_press_and_stay_put_when_busy() {
    let ready = Activity {
        can_open: true,
        can_create_document: true,
        can_save: true,
        can_save_as: true,
        can_undo_document: true,
        can_redo_document: true,
        can_export: true,
        can_export_stl: true,
        dxf_sources: &["Profile"],
        can_frame_selection: true,
        can_frame_scene: true,
        can_hide: true,
        can_isolate: true,
        can_show_all: true,
        can_undo_visibility: true,
        ..Default::default()
    };
    let busy = Activity {
        progress: Some(0.5),
        can_cancel_document: true,
        can_cancel_export: true,
        can_cancel_create: true,
        ..Default::default()
    };
    for width in [988., 1280., 1920.] {
        let ctx = egui::Context::default();
        let frame = |activity, events| {
            let mut chosen = Chosen::default();
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 768.),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                let actions = files(activity);
                ui.horizontal(|ui| {
                    for action in &actions[..5] {
                        action.draw(ui, Tile::Quick, &mut chosen);
                    }
                });
                view_commands(ui, activity, &mut chosen);
                ui.vertical(|ui| {
                    ui.set_width(340.);
                    for action in &actions[5..] {
                        action.draw(ui, Tile::Menu, &mut chosen);
                    }
                });
            });
            out.textures_delta.clear();
            chosen.window
        };
        let bounds = |name| {
            ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("top button", name))))
                .expect("visible command")
        };
        let check = |name: &'static str, route: fn(&mut panel::Chosen)| {
            assert_eq!(frame(ready, vec![]), panel::Chosen::default());
            let rect = bounds(name);
            assert!(rect.left() >= 0. && rect.right() <= width, "{name}");
            let mut expected = panel::Chosen::default();
            route(&mut expected);
            assert_eq!(frame(ready, clicks(rect.center())), expected, "{name}");
            assert_eq!(frame(busy, vec![]), panel::Chosen::default());
            assert_eq!(bounds(name), rect);
            assert_eq!(
                frame(busy, clicks(rect.center())),
                panel::Chosen::default(),
                "{name}"
            );
        };
        for action in files(ready) {
            check(action.command.name.en, action.apply);
        }
        assert!(bounds("Export STEP…").bottom() <= bounds(panel::EXPORT_FBX).top());
        assert!(bounds(panel::EXPORT_FBX).bottom() <= bounds("Export STL…").top());
        check("Frame", |c| c.frame = true);
        check("Fit all", |c| c.frame_all = true);
        check("Hide", |c| c.hide = true);
        check("Show all", |c| c.show_all = true);
        check("Isolate", |c| c.isolate = true);
        check("Restore", |c| c.undo_visibility = true);
        for (orthographic, name) in [(true, "Orthographic"), (false, "Perspective")] {
            let state = Activity {
                orthographic,
                ..ready
            };
            frame(state, vec![]);
            let mut expected = panel::Chosen::default();
            expected.projection = true;
            assert_eq!(frame(state, clicks(bounds(name).center())), expected);
        }
    }
}
