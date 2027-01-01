// SPDX-License-Identifier: MIT
#![allow(clippy::panic)]
use std::cell::Cell;

mod first_parts;

#[cfg(all(fcad_memory_stress, target_os = "macos", not(debug_assertions)))]
pub(crate) mod stress;

thread_local! {
    static ROWS: Cell<usize> = const { Cell::new(0) };
}

pub(crate) fn count_rows(rows: usize) {
    ROWS.set(ROWS.get() + rows);
}

use super::*;
use crate::sessions::tests::tabs::{Drawn, Window};
use ferritecad_bench::corpus::frame_bodies;
use ferritecad_document::{EditChange, ExpressionSlot};
use ferritecad_types::ObjectId;
use serde_json::{Value, json};
use std::sync::mpsc;
use std::time::Duration;

thread_local! {
    static REVEAL: Cell<Option<&'static str>> = const { Cell::new(None) };
}

/// Position the outer Actions scroll area during setup, before sampling its nested widgets.
pub(crate) fn reveal(ui: &egui::Ui, section: &'static str) {
    if REVEAL.get() == Some(section) {
        ui.scroll_to_cursor_animation(Some(egui::Align::Min), egui::style::ScrollAnimation::none());
    }
}

struct WindowFrame {
    window: Window,
    snapshot: Arc<RenderSnapshot>,
    ctx: egui::Context,
    viewport_ready: bool,
    frame_number: u64,
}

fn install(
    w: &mut Window,
    path: &Path,
    scene: LoadedScene,
    bind: sessions::Bind,
) -> Arc<RenderSnapshot> {
    let mut snapshot = None;
    w.present_with(path, Ok(scene), bind, |picture, _| {
        snapshot = Some(picture);
        Ok(())
    })
    .expect("publish scene and version together");
    snapshot.expect("accepted CPU snapshot")
}

struct Sample {
    phases: [Duration; 3],
    rows: usize,
    shapes: usize,
    vertices: usize,
    pointed: Option<usize>,
    clicked: Option<usize>,
    targets: Vec<egui::Pos2>,
}

impl Sample {
    fn report(&self) -> Value {
        let [prepare, layout, tessellate] = self.phases.map(|d| d.as_nanos() as u64);
        json!({
            "prepare_ns": prepare, "layout_ns": layout, "tessellate_ns": tessellate,
            "total_ns": prepare + layout + tessellate, "rows": self.rows,
            "shapes": self.shapes, "vertices": self.vertices,
        })
    }
}

impl WindowFrame {
    fn open(path: &Path) -> Self {
        let native =
            ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]);
        let mut w = Window::new(if native { Drawn::Native } else { Drawn::Mock }, None);
        let (scene, tab) = if native {
            sessions::open_for_view(w.private.path(), path, &OperationContext::default())
                .expect("open with the window's OCCT loader")
        } else {
            let session = ferritecad_jobs::DocumentSession::open_in(
                w.private.path(),
                path,
                Default::default(),
            )
            .expect("open document");
            let (scene, tab, _) =
                sessions::test_open::observed(session).expect("open on mock kernel");
            (scene, tab)
        };
        let path = tab.current().path().to_owned();
        w.input.resize(2560, 1600);
        let snapshot = install(&mut w, &path, scene, sessions::Bind::Open(Box::new(tab)));
        let ctx = egui::Context::default();
        theme::configure(&ctx);
        Self {
            window: w,
            snapshot,
            ctx,
            viewport_ready: false,
            frame_number: 0,
        }
    }

    fn change_height(&mut self, feature: ObjectId, height: f64) {
        let w = &mut self.window;
        let version = w
            .sessions
            .export_source()
            .expect("current version")
            .version();
        let change = EditChange::constant(feature, ExpressionSlot::ExtrudeDistance, height)
            .expect("valid distance");
        self.publish(version, vec![change]);
    }

    fn publish(&mut self, version: ferritecad_document::DocumentVersion, changes: Vec<EditChange>) {
        let w = &mut self.window;
        let (tx, rx) = mpsc::channel();
        let address = w
            .sessions
            .apply(version, changes, move |_, reply| {
                tx.send(reply).expect("edit receiver");
            })
            .expect("start edit");
        let answer = w
            .sessions
            .finish_apply(address, rx.recv().expect("edit reply"));
        let sessions::Edited::Show(path) = answer else {
            panic!("window edit: {answer:?} {}", w.sessions.status);
        };
        let (tx, rx) = mpsc::channel();
        w.sessions.draw_staged(address, move |result| {
            tx.send(result).expect("scene receiver");
        });
        let loaded = rx.recv().expect("scene reply").expect("rebuilt scene");
        self.snapshot = install(w, &path, loaded, sessions::Bind::Staged);
        assert!(w.sessions.finish_scene(address, Ok(())));
        let current = w
            .sessions
            .export_source()
            .expect("published version")
            .version();
        assert_ne!(current, version);
        assert_eq!(
            w.scene.edit_source.as_ref().expect("shown facts").version,
            current
        );
    }

    fn compose(
        &mut self,
        events: Vec<egui::Event>,
        size: (u32, u32),
        scale: f32,
        exports: &mut exports::Exports,
        confirmation: Option<&commands::Confirmation>,
    ) -> (egui::FullOutput, workspace::Answers, Duration, Duration) {
        let w = &mut self.window;
        let tab = w.sessions.tab();
        let available = commands::availability(
            &w.creates,
            &w.sessions,
            &w.tabs,
            &Loads::default(),
            exports,
            &w.input,
            confirmation.is_some(),
        );
        let tab_rows = w.tabs.labels(&w.sessions);
        let labels: Vec<_> = tab_rows
            .iter()
            .map(|(tab, name, dirty, active)| ferritecad_ui::TabLabel {
                description: "",
                key: tab.key(),
                name,
                dirty: *dirty,
                active: *active,
            })
            .collect();
        let dirty = w.sessions.dirty();
        // The panel is laid out before a click can open or finish a chooser.
        let operation = w.creates.sketch.operation_open();
        let settled = can_begin_new(&w.creates, &Loads::default(), exports) && !w.sessions.busy();
        let (line, document_line) = w.sessions.activity_rows(&self.ctx, "Ready");
        let activity = Activity {
            line: &line,
            can_open: can_open(
                &w.creates,
                &w.sessions,
                &w.input,
                &restores::Restores::default(),
            ),
            can_cancel_document: w.sessions.busy(),
            dirty,
            can_create_document: can_leave_tab(
                &w.creates,
                &Loads::default(),
                exports,
                &w.sessions,
                &w.input,
            ),
            can_save: settled && w.sessions.can_save(),
            can_save_as: settled && w.sessions.can_save_as(),
            can_undo_document: settled && !operation && w.sessions.can_undo(),
            can_redo_document: settled && !operation && w.sessions.can_redo(),
            can_export: can_export(&w.scene) && settled,
            can_export_stl: can_export_stl(&w.scene) && settled && !exports.configuring_stl(),
            can_frame_scene: w.scene.visibility.bounds(&self.snapshot).is_some(),
            orthographic: w.input.projection() == Projection::Orthographic,
            document_line: &document_line,
            ..Default::default()
        };
        let creating = w.creates.running() || w.sessions.busy();
        let available_tabs = crate::tab_availability(
            &w.creates,
            &Loads::default(),
            exports,
            &w.sessions,
            &w.input,
        );
        let close = crate::close_window::plan_close(
            &w.tabs,
            &w.sessions,
            &w.creates,
            exports,
            None,
            ferritecad_ui::Language::of(&self.ctx),
            Instant::now(),
        );
        let (form, sketch) = w.creates.forms();
        let sections = Sections {
            recent: &[],
            path_entry: None,
            dialog_failure: None,
            sketch,
            creating,
            stl_form: exports.presentation().1,
            can_edit: true,
            document_outcome: w.sessions.outcome(),
            export: None,
            replacing: None,
            form,
            open_over_new: None,
            closing_form: false,
            close_form: None,
            close_window: close.as_ref().and_then(crate::close_window::Plan::modal),
            created: None,
            reopen: Default::default(),
            recovery: Default::default(),
            checkpoints: None,
            tabs: ferritecad_ui::TabStrip {
                tabs: &labels,
                available: available_tabs,
            },
            forms_scope: tab.key(),
            model: w
                .sessions
                .has_session()
                .then(|| (tab.key(), w.tabs.model_navigation(tab))),
            model_available: available,
            model_confirmation: confirmation,
            model_menu: &mut None,
        };
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(size.0 as f32 / scale, size.1 as f32 / scale),
            )),
            time: Some(self.frame_number as f64 / 60.),
            events,
            ..Default::default()
        };
        raw.viewports
            .get_mut(&egui::ViewportId::ROOT)
            .expect("root viewport")
            .native_pixels_per_point = Some(scale);
        self.frame_number += 1;
        let ctx = &self.ctx;
        let snapshot = &self.snapshot;
        ROWS.set(0);
        let start = Instant::now();
        prepare(&w.scene, snapshot, |scene| {
            let prep = start.elapsed();
            let begin = Instant::now();
            let (output, answers, placement) = layout(
                ctx,
                raw,
                workspace::View {
                    activity,
                    sections,
                    scene,
                },
                Viewport {
                    hovered: w.scene.hovered,
                    drawing: None,
                    size,
                    input: &mut w.input,
                    ready: &mut self.viewport_ready,
                    visibility: &w.scene.visibility,
                    snapshot,
                    preview: None,
                },
            );
            placement.expect("layout");
            (output, answers, prep, begin.elapsed())
        })
    }

    fn frame(&mut self, events: Vec<egui::Event>, locate: Option<&str>) -> Sample {
        let w = &mut self.window;
        #[cfg(all(fcad_memory_stress, target_os = "macos", not(debug_assertions)))]
        let size = w.gpu.as_ref().map_or((2560, 1600), |gpu| gpu.size);
        #[cfg(not(all(fcad_memory_stress, target_os = "macos", not(debug_assertions))))]
        let size = (2560, 1600);
        #[cfg(all(fcad_memory_stress, target_os = "macos", not(debug_assertions)))]
        if let Some(gpu) = &mut w.gpu {
            let apply = numeric::can_apply(
                &w.creates,
                &Loads::default(),
                &exports::Exports::default(),
                &w.sessions,
            );
            w.creates.sketch.sweeps.set_apply(apply);
            self.snapshot = Arc::clone(gpu.picture.snapshot());
            sketch_mode::sync(
                &mut gpu.renderer,
                &mut gpu.picture,
                &mut w.scene.sketches,
                &w.creates.sketch.viewport,
                &w.scene.visibility,
                &w.scene.catalogue,
                w.scene.edit_source.as_ref(),
            )
            .expect("synchronise sketch drawing");
            w.creates.sketch.viewport.look(&mut w.input);
        }
        let operation = w.creates.sketch.operation_open();
        let (mut output, answers, prep, layout_time) =
            self.compose(events, size, 2., &mut exports::Exports::default(), None);
        let w = &mut self.window;
        let ctx = &self.ctx;
        let snapshot = &self.snapshot;
        let mut sample = {
            #[cfg(all(fcad_memory_stress, target_os = "macos", not(debug_assertions)))]
            if let Some(gpu) = &mut w.gpu {
                gpu.renderer.set_window_style(theme::picture(
                    ctx,
                    theme::unit(w.scene.edit_source.as_ref()),
                ));
                gpu.model(&w.input, &w.scene);
            }
            let shapes = output.shapes.len();
            let targets = locate
                .map(|label| text_positions(&output, label))
                .unwrap_or_default();
            let begin = Instant::now();
            let primitives = ctx.tessellate(output.shapes, ctx.pixels_per_point());
            let tessellation = begin.elapsed();
            #[cfg(all(fcad_memory_stress, target_os = "macos", not(debug_assertions)))]
            if let Some(gpu) = &mut w.gpu {
                gpu.interface(
                    ctx.pixels_per_point(),
                    &primitives,
                    &mut output.textures_delta,
                );
            }
            output.textures_delta.clear();
            let vertices = primitives
                .iter()
                .map(|p| match &p.primitive {
                    egui::epaint::Primitive::Mesh(m) => m.vertices.len(),
                    egui::epaint::Primitive::Callback(_) => 0,
                })
                .sum();
            Sample {
                phases: [prep, layout_time, tessellation],
                rows: ROWS.get(),
                shapes,
                vertices,
                pointed: answers.pointed_row,
                clicked: answers.chosen.definition,
                targets,
            }
        };
        if let Some(row) = answers.chosen.definition {
            select_definition_row(&mut w.scene.selection, snapshot, &mut w.input, row);
            assert_eq!(w.scene.chosen(snapshot).map(|(i, _)| i), Some(row));
        }
        let hovered = answers
            .pointed_row
            .and_then(|row| snapshot.pick_of(row))
            .map_or(Hovered::Nothing, Hovered::Definition);
        hover(&mut w.scene.hovered, snapshot, hovered);
        assert_eq!(ctx.pixels_per_point(), 2.);
        if operation {
            assert_eq!(sample.rows, 0, "form replaces the definitions list");
        } else {
            assert!(sample.rows == 0 || sample.rows >= w.scene.catalogue.len());
        }
        assert!(sample.shapes > 0 && sample.vertices > 0);
        if matches!(locate, Some("XY" | "XZ" | "YZ")) {
            sample.targets.retain(|p| answers.central.contains(*p));
        } else {
            sample.targets.retain(|p| p.x > answers.central.right());
        }
        sample.targets.sort_by(|a, b| a.y.total_cmp(&b.y));
        sample
    }

    fn expose(&mut self, section: &'static str, label: &str) -> Vec<egui::Pos2> {
        REVEAL.set(Some(section));
        self.frame(vec![], None);
        REVEAL.set(None);
        for _ in 0..24 {
            self.frame(vec![], None);
        }
        let positions = self.frame(vec![], Some(label)).targets;
        assert!(
            !positions.is_empty(),
            "expected visible {label} in {section}"
        );
        positions
    }
}

/// Use visible text clipped to the real widget, including the inner scroll area.
fn text_positions(output: &egui::FullOutput, label: &str) -> Vec<egui::Pos2> {
    output
        .shapes
        .iter()
        .filter_map(|shape| {
            let egui::Shape::Text(text) = &shape.shape else {
                return None;
            };
            if !text.galley.text().starts_with(label) {
                return None;
            }
            let bounds = text.visual_bounding_rect();
            let visible = bounds.intersect(shape.clip_rect);
            let readable = visible.height() > 9. || shape.clip_rect.contains_rect(bounds);
            (visible.width() > 3. && readable).then(|| visible.center())
        })
        .collect()
}

fn button(at: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    }
}

#[test]
fn measurement_buttons_copy_only_the_displayed_number() {
    let ctx = egui::Context::default();
    let m = ferritecad_ui::Dimension {
        primary: Some(("Angle", "30°".into())),
        minimum: "0.125 in".into(),
        delta: "ΔZ 0.125 in".into(),
        points: [[0.; 3]; 2],
        angle: None,
    };
    let mut nav = ferritecad_ui::ModelNavigation {
        dimension: Some(m),
        ..Default::default()
    };
    let mut frame = |events| {
        let mut output = ctx.run_ui(
            egui::RawInput {
                events,
                ..Default::default()
            },
            |ui| {
                crate::dimension::details(ui, &mut nav);
            },
        );
        output.textures_delta.clear();
        output
    };
    for (label, number) in [("30°", "30"), ("0.125 in", "0.125")] {
        let at = text_positions(&frame(vec![]), label)[0];
        frame(vec![egui::Event::PointerMoved(at)]);
        frame(vec![button(at, true)]);
        let output = frame(vec![button(at, false)]);
        assert!(matches!(
            output.platform_output.commands.as_slice(),
            [egui::OutputCommand::CopyText(value)] if value == number
        ));
    }
}

fn scenarios(
    path: &Path,
    feature: Option<ObjectId>,
    samples: usize,
    constrained: bool,
    mut record: impl FnMut(&str, usize, Sample),
) {
    let mut frame = WindowFrame::open(path);
    let source = frame
        .window
        .scene
        .edit_source
        .as_ref()
        .expect("accepted scene");
    let slots = &source.expression_slots;
    let form_feature = slots
        .iter()
        .find(|s| s.slot == ExpressionSlot::ExtrudeDistance && s.refusal.is_none())
        .expect("editable extrusion")
        .object;
    let feature = feature.unwrap_or(form_feature);
    if constrained {
        assert_eq!(
            frame.window.scene.sketch_solves.len(),
            frame.window.scene.catalogue.len()
        );
    }
    for _ in 0..5 {
        frame.frame(vec![], None);
    }
    // Exercise the visibility list in its expanded state.
    let visibility = frame.frame(vec![], Some("Visibility")).targets[0];
    frame.frame(vec![egui::Event::PointerMoved(visibility)], None);
    frame.frame(vec![button(visibility, true)], None);
    frame.frame(vec![button(visibility, false)], None);
    for _ in 0..15 {
        frame.frame(vec![], None);
    }
    // Warm each interaction, including the click and the first frame of an edited revision.
    let warmup = 3;
    let mut collect = |name, i: usize, sample| {
        if i >= warmup {
            record(name, i - warmup, sample);
        }
    };
    for i in 0..samples + warmup {
        collect("redraw", i, frame.frame(vec![], None));
    }
    let positions = frame.expose("definitions", "Plate #");
    for i in 0..samples + warmup {
        let mut at = positions[i % positions.len()];
        at.x += (i % 3) as f32;
        let sample = frame.frame(vec![egui::Event::PointerMoved(at)], None);
        assert!(
            sample.pointed.is_some(),
            "pointer at {at:?} is on a definition; visible labels {positions:?}"
        );
        collect("hover", i, sample);
    }
    let at = positions[0];
    let mut paged_rows = std::collections::BTreeSet::new();
    for i in 0..samples + warmup {
        let direction = if i % 8 < 4 { -1. } else { 1. };
        let events = vec![
            egui::Event::PointerMoved(at),
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Page,
                phase: egui::TouchPhase::Move,
                delta: egui::vec2(0., direction),
                modifiers: Default::default(),
            },
        ];
        let sample = frame.frame(events, None);
        paged_rows.extend(sample.pointed);
        collect("page", i, sample);
    }
    if frame.window.scene.catalogue.len() >= 100 {
        assert!(
            paged_rows.len() > 1,
            "paging moves definitions under the pointer"
        );
    }
    frame.expose("definitions", "Plate #");
    for i in 0..samples + warmup {
        let positions = frame.frame(vec![], Some("Plate #")).targets;
        let at = positions[i % positions.len()];
        let pointed = frame
            .frame(vec![egui::Event::PointerMoved(at)], None)
            .pointed;
        assert!(
            pointed.is_some(),
            "locate the definition before pressing at {at:?}"
        );
        frame.frame(vec![button(at, true)], None);
        let sample = frame.frame(vec![button(at, false)], None);
        assert_eq!(
            sample.clicked, pointed,
            "release selects the indicated definition"
        );
        collect("select", i, sample);
    }
    for i in 0..samples + warmup {
        frame.change_height(feature, if i % 2 == 0 { 7. } else { 8. });
        collect("revision", i, frame.frame(vec![], None));
    }
    let w = &mut frame.window;
    let source = w.scene.edit_source.as_ref().expect("current facts");
    let row = source
        .model_tree
        .rows
        .iter()
        .find(|row| row.id.0 == form_feature)
        .expect("extrusion row");
    assert!(w.creates.sketch.sweeps.begin_edit(
        w.scene.document.as_deref().expect("open file"),
        source,
        &w.scene.sketches,
        row.id,
    ));
    let value = source
        .expression_slot(form_feature, ExpressionSlot::ExtrudeDistance)
        .expect("saved distance")
        .expression
        .value()
        .to_string();
    let label = frame.expose("sweep distance", "Distance (mm)")[0];
    let at = frame
        .frame(vec![], Some(&value))
        .targets
        .into_iter()
        .find(|p| p.y > label.y)
        .expect("visible distance below its label");
    for i in 0..samples + warmup {
        let point = egui::pos2(at.x + (i % 3) as f32, at.y);
        collect(
            "form",
            i,
            frame.frame(vec![egui::Event::PointerMoved(point)], None),
        );
    }
}

#[test]
fn six_interface_frames_on_three_bodies() {
    let dir = tempfile::tempdir().expect("fixture directory");
    let path = frame_bodies(dir.path(), 3, false).expect("three plates");
    let mut names = Vec::new();
    scenarios(&path, None, 1, false, |name, _, s| {
        if name == "form" {
            assert_eq!(s.rows, 0);
        } else {
            assert!(s.rows >= 3);
        }
        let row = s.report();
        for key in [
            "prepare_ns",
            "layout_ns",
            "tessellate_ns",
            "total_ns",
            "rows",
            "shapes",
            "vertices",
        ] {
            assert!(row[key].as_u64().is_some(), "missing {key}");
        }
        names.push(name.to_owned());
    });
    assert_eq!(
        names,
        ["redraw", "hover", "page", "select", "revision", "form"]
    );
}

#[cfg(not(debug_assertions))]
#[test]
#[ignore = "release frame measurements on generated native documents"]
fn measure_interface_frames() {
    use ferritecad_bench::corpus::{LongFamily, generate_long};
    use std::io::Write;
    let Some(output) = std::env::var_os("FCAD_UI_FRAME_OUTPUT") else {
        return;
    };
    assert!(
        ferritecad_occt::is_available(),
        "release measurements require OCCT"
    );
    let case = std::env::var("FCAD_UI_FRAME_CASE").expect("measurement case");
    let dir = tempfile::tempdir().expect("measurement directory");
    let constrained = case == "bodies_1000_constrained";
    if constrained {
        assert!(
            ferritecad_sketch_solver::is_available(),
            "constrained measurement requires PlaneGCS"
        );
    }
    let (path, feature) = match case.as_str() {
        "rework_1000" => {
            let long = generate_long(dir.path(), LongFamily::Rework, 1000).expect("long history");
            (long.path, long.features.last().copied())
        }
        "bodies_100" | "bodies_300" | "bodies_1000" | "bodies_1000_constrained" => {
            let n = case
                .split('_')
                .nth(1)
                .expect("count")
                .parse()
                .expect("number");
            (
                frame_bodies(dir.path(), n, constrained).expect("independent plates"),
                None,
            )
        }
        _ => panic!("unknown measurement case {case}"),
    };
    let mut file = std::fs::File::create_new(output).expect("fresh measurement file");
    // Each trial opens the same document in a fresh owner and interface context.
    for trial in 1..=3 {
        scenarios(
            &path,
            feature,
            50,
            constrained,
            |scenario, index, sample| {
                let mut line = sample.report();
                line["case"] = json!(case);
                line["trial"] = json!(trial);
                line["scenario"] = json!(scenario);
                line["frame"] = json!(index);
                writeln!(file, "{line}").expect("write frame");
            },
        );
    }
}

#[test]
fn first_view_clicks_each_base_plane_in_the_empty_window() {
    let dir = tempfile::tempdir().expect("user");
    let path = dir.path().join("empty.fcad");
    ferritecad_document::Document::create(&path)
        .expect("empty")
        .close()
        .expect("close");
    for on_label in [true, false] {
        for (label, normal) in [
            ("XY", [0., 0., 1.]),
            ("XZ", [0., -1., 0.]),
            ("YZ", [1., 0., 0.]),
        ] {
            let mut frame = WindowFrame::open(&path);
            for _ in 0..3 {
                frame.frame(vec![], None);
            }
            let at = frame.frame(vec![], Some(label)).targets[0];
            let at = if on_label {
                at
            } else {
                frame
                    .ctx
                    .data(|d| d.get_temp::<Vec<super::Hit>>(super::overlay_id()))
                    .expect("projected controls")
                    .iter()
                    .find_map(|hit| match *hit {
                        super::Hit::Plane(centre, a, b) if hit.contains(at) => {
                            Some(centre + 0.3 * a + 0.45 * b)
                        }
                        _ => None,
                    })
                    .expect("interior of the labelled plane")
            };
            assert!(super::over_control(&frame.ctx, at));
            frame.frame(vec![egui::Event::PointerMoved(at)], None);
            frame.frame(vec![button(at, true)], None);
            frame.frame(vec![button(at, false)], None);
            let w = &mut frame.window;
            assert!(w.creates.sketch.viewport.active(), "{label}");
            w.creates.sketch.viewport.look(&mut w.input);
            assert_eq!(w.input.camera().direction(), normal, "{label}");
            assert!(!w.sessions.dirty());
        }
    }
}

#[test]
fn first_view_axis_buttons_reverse_and_centre_resets_without_motion() {
    let dir = tempfile::tempdir().expect("user");
    let path = frame_bodies(dir.path(), 1, false).expect("plate");
    let mut frame = WindowFrame::open(&path);
    frame.ctx.all_styles_mut(|s| s.animation_time = 0.);
    for _ in 0..3 {
        frame.frame(vec![], None);
    }
    let iso = frame.window.input.camera().direction();
    for (index, normal) in [(0, [1., 0., 0.]), (1, [0., 1., 0.]), (2, [0., 0., 1.])] {
        for expected in [normal, normal.map(|x| -x), iso] {
            frame.frame(vec![], None);
            let bounds =
                indicator_bounds(clip(&frame.ctx, frame.window.input.region())).expect("indicator");
            let at = if expected == iso {
                bounds.center()
            } else {
                frame
                    .ctx
                    .data(|d| d.get_temp::<Vec<Hit>>(overlay_id()))
                    .expect("buttons")
                    .iter()
                    .filter_map(|h| {
                        if let Hit::Button(r) = h {
                            Some(r.center())
                        } else {
                            None
                        }
                    })
                    .nth(index)
                    .expect("axis")
            };
            frame.frame(vec![egui::Event::PointerMoved(at)], None);
            frame.frame(vec![button(at, true)], None);
            frame.frame(vec![button(at, false)], None);
            let direction = frame.window.input.camera().direction();
            assert!(
                direction
                    .into_iter()
                    .zip(expected)
                    .all(|(a, b)| (a - b).abs() < 1e-5),
                "{direction:?} vs {expected:?}"
            );
        }
    }
}

#[test]
fn first_view_sketch_brings_back_the_planes_on_a_part() {
    let dir = tempfile::tempdir().expect("user");
    let path = frame_bodies(dir.path(), 1, false).expect("plate");
    let mut frame = WindowFrame::open(&path);
    for _ in 0..3 {
        frame.frame(vec![], None);
    }
    assert!(frame.frame(vec![], Some("XZ")).targets.is_empty());
    let command = egui::Id::new(("top button", "New sketch…"));
    let at = frame
        .ctx
        .data(|d| d.get_temp::<egui::Rect>(command))
        .expect("Sketch")
        .center();
    frame.frame(vec![egui::Event::PointerMoved(at)], None);
    frame.frame(vec![button(at, true)], None);
    frame.frame(vec![button(at, false)], None);
    assert!(!frame.window.creates.sketch.viewport.active());
    assert!(frame.window.creates.sketch.target.is_some());
    let at = frame.frame(vec![], Some("XZ")).targets[0];
    frame.frame(vec![egui::Event::PointerMoved(at)], None);
    frame.frame(vec![button(at, true)], None);
    frame.frame(vec![button(at, false)], None);
    assert!(frame.window.creates.sketch.target.is_none());
    assert!(frame.window.creates.sketch.viewport.active());
    assert!(!frame.window.sessions.dirty());
}

#[test]
fn picture_inch_grid_caption_matches_the_floor() {
    use ferritecad_types::Unit;
    let root = tempfile::tempdir().expect("private document folder");
    let file = root.path().join("inches.fcad");
    let doc = ferritecad_document::Document::create_with(&file, Unit::Inch, Unit::Degree)
        .expect("inch document");
    doc.close().expect("publish");
    let source = crate::sketch_facts::read(&file).expect("document units");
    let unit = theme::unit(Some(&source));
    assert_eq!(unit, Unit::Inch);
    let ctx = egui::Context::default();
    theme::configure(&ctx);
    let mut input = ViewportInput::default();
    input.resize(800, 600);
    input.frame(([0., 0., 0.], [60., 40., 10.])).expect("plate");
    input.handle(
        ferritecad_ui::ViewportEvent::Look(ferritecad_viewport::StandardView::Top),
        false,
    );
    let region = input.region();
    let mut out = ctx.run_ui(Default::default(), |ui| {
        axes::controls(ui, &mut input, region, 0, true, unit);
    });
    let style = theme::picture(&ctx, unit);
    let (plan, step) = ferritecad_viewport::window_grid(input.camera(), style.unit).expect("grid");
    assert!((plan.minor / step - 25.4).abs() < 1e-4);
    assert_eq!(text_positions(&out, &format!("Grid  {step} in")).len(), 1);
    out.textures_delta.clear();
}
