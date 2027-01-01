// SPDX-License-Identifier: MIT
//! Play the numbered instructions in the book against the window. Only the
//! platform file choosers are replaced with paths in the test directory.
use super::*;
use egui::{Event, Key, Modifiers, Rect};
use std::fs;

mod assembly;
mod capture;
mod drawing;
mod geometry;
mod joint;
mod lip;
mod pipe;
mod printed;
mod random_hands;
mod repeat;
mod russian;
mod sizes;
mod snap;

const SIZE: (u32, u32) = (1792, 960);

struct Lesson {
    frame: WindowFrame,
    renderer: Renderer,
    interface: egui_wgpu::Renderer,
    output: egui::FullOutput,
    exports: exports::Exports,
    files: tempfile::TempDir,
    clicks: usize,
    keys: usize,
    expect_refusal: bool,
    defer_sheet: bool,
    save: bool,
    export: bool,
}

impl Drop for Lesson {
    fn drop(&mut self) {
        self.output.textures_delta.clear();
    }
}

impl Lesson {
    fn new() -> Option<Self> {
        if !ferritecad_fixtures::native_dependencies(&[
            (ferritecad_occt::is_available(), "OCCT"),
            (ferritecad_eval::solver_available(), "PLANEGCS"),
        ]) {
            return None;
        }
        let renderer = match Renderer::new() {
            Ok(r) => r,
            Err(e) if e.kind() == ferritecad_types::ErrorKind::Unsupported => {
                ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
                return None;
            }
            Err(e) => panic!("renderer: {e}"),
        };
        let mut window = Window::new(Drawn::Native, None);
        window.input.resize(SIZE.0, SIZE.1);
        let ctx = egui::Context::default();
        theme::configure(&ctx);
        ctx.set_theme(egui::Theme::Light);
        let frame = WindowFrame {
            window,
            snapshot: Arc::new(SnapshotBuilder::new().build()),
            ctx,
            viewport_ready: false,
            frame_number: 0,
        };
        let interface =
            egui_wgpu::Renderer::new(renderer.device(), capture::FORMAT, Default::default());
        Some(Self {
            frame,
            renderer,
            interface,
            output: Default::default(),
            exports: Default::default(),
            files: tempfile::tempdir().expect("destinations"),
            clicks: 0,
            keys: 0,
            expect_refusal: false,
            defer_sheet: false,
            save: false,
            export: false,
        })
    }

    fn compose(
        &mut self,
        events: Vec<Event>,
        size: (u32, u32),
        confirmation: Option<&commands::Confirmation>,
    ) -> workspace::Answers {
        let w = &mut self.frame.window;
        w.scene.sketches.visibility(
            w.scene.visibility.hidden_in(&self.frame.snapshot),
            &w.scene.catalogue,
            w.scene.edit_source.as_ref(),
        );
        if let Some(picker) = w.creates.sketch.shells.picker() {
            picker.bind_snapshot(
                &w.scene,
                &self.frame.snapshot,
                w.sessions.export_source().map(|s| s.version()),
            );
            w.creates
                .sketch
                .shells
                .bind_stock(&w.scene, &self.frame.snapshot);
        }
        let loads = Loads::default();
        w.creates
            .set_can_create(can_create(&w.creates, &loads, &self.exports, &w.sessions));
        let apply = numeric::can_apply(&w.creates, &loads, &self.exports, &w.sessions);
        w.creates.sketch.set_model_apply(apply);
        w.creates.sketch.inspect(&w.sessions, &self.frame.ctx);
        if w.creates.sketch.viewport.needs_face_extent() {
            w.creates
                .sketch
                .viewport
                .face_extent(w.scene.selection.bounds(&self.frame.snapshot));
        }
        w.creates
            .sketch
            .shapes
            .initial_view(&mut w.input)
            .expect("shape view");
        w.creates.sketch.viewport.look(&mut w.input);
        let (mut output, answers, ..) =
            self.frame
                .compose(events, size, 1., &mut self.exports, confirmation);
        self.output.textures_delta.append(output.textures_delta);
        output.textures_delta = std::mem::take(&mut self.output.textures_delta);
        self.output = output;
        answers
    }

    fn send(&mut self, events: Vec<Event>) {
        let answers = self.compose(events, SIZE, None);
        let w = &mut self.frame.window;
        let c = answers.chosen;
        assert_eq!(c.tool_refusal, None);
        if c.undo_document || c.redo_document {
            let (address, path) = w
                .sessions
                .begin_move(c.undo_document)
                .expect("history entry");
            let (tx, rx) = mpsc::channel();
            w.sessions.draw_staged(address, move |result| {
                tx.send(result).expect("history sender")
            });
            let scene = rx.recv().expect("history reply").expect("scene");
            self.frame.snapshot = install(w, &path, scene, sessions::Bind::Staged);
            assert!(w.sessions.finish_scene(address, Ok(())));
        }
        if c.new_document {
            assert!(open_new(
                &mut w.tabs,
                &mut w.sessions,
                &mut w.creates,
                &mut w.input,
                creates::open_form
            ));
        }
        let content = c
            .example
            .map(|e| e.content())
            .or_else(|| creates::answer_form(&mut w.creates, &mut w.input, answers.asked));
        if let Some(content) = content {
            let (_, candidate) = creates::tests::run_to_completion(
                &mut w.creates,
                &mut w.input,
                w.private.path(),
                content,
            );
            let creates::Candidate { scene, session } = candidate.expect("new document");
            let path = session.current().path().to_owned();
            self.frame.snapshot = install(w, &path, scene, sessions::Bind::Open(Box::new(session)));
            creates::finish_shown(&mut w.creates, &mut w.input, Ok(()));
        }
        if let Some(view) = c.view {
            w.input.handle(ViewportEvent::Look(view), false);
        }
        if c.frame_all {
            frame_scene(&w.scene.visibility, &self.frame.snapshot, &mut w.input).expect("fit all");
        }
        if let Some(action) = c.model {
            let launch = commands::launch(
                action,
                w.scene.edit_source.as_ref().expect("model"),
                &w.scene.sketches,
                &mut w.creates,
                &w.sessions,
                &w.tabs,
                &Loads::default(),
                &self.exports,
                &w.input,
                false,
            )
            .expect("edit feature");
            assert!(matches!(launch, commands::Launch::Opened(true)));
        }
        self.save |= c.save;
        match c.stl {
            ferritecad_ui::StlChoice::Begin => {
                let lease = w.sessions.export_source().expect("accepted model");
                let alias = w.sessions.suggestion().expect("saved path");
                assert!(self.exports.ask_stl_for(
                    lease.path(),
                    &alias,
                    Some(lease.clone()),
                    (stl_bodies(&w.scene), None),
                    w.scene.edit_source.as_ref().expect("model").sketch_units,
                    &mut w.input
                ));
            }
            ferritecad_ui::StlChoice::Save => self.export = true,
            _ => {}
        }
        if !self.defer_sheet
            && let Some(request) = w.creates.sketch.take_model_request()
        {
            if std::mem::take(&mut self.expect_refusal) {
                assert!(!sketch_mode::tests::window::apply(w, request));
            } else {
                self.frame.publish(request.expected, request.changes);
            }
        }
    }

    fn settle(&mut self) {
        for _ in 0..5 {
            self.send(vec![]);
        }
        let start = Instant::now();
        while sketch_mode::tests::window::solving(&self.frame.window) {
            assert!(start.elapsed() < Duration::from_secs(30), "sketch solver");
            std::thread::yield_now();
            self.send(vec![]);
        }
    }

    fn visible(&self) -> Vec<(&str, Rect)> {
        self.output
            .shapes
            .iter()
            .filter_map(|s| {
                let egui::Shape::Text(t) = &s.shape else {
                    return None;
                };
                let r = t.visual_bounding_rect().intersect(s.clip_rect);
                (r.height() > 5. && r.width() > 1.).then_some((t.galley.text(), r))
            })
            .collect()
    }

    fn rect(&self, label: &str) -> Rect {
        let items = self.visible();
        items
            .iter()
            .rev()
            .find(|(t, _)| *t == label)
            .unwrap_or_else(|| panic!("missing {label:?}: {items:?}"))
            .1
    }

    fn click(&mut self, rect: Rect) {
        let at = rect.center();
        self.send(vec![Event::PointerMoved(at)]);
        self.send(vec![button(at, true)]);
        self.send(vec![button(at, false)]);
        self.clicks += 1;
    }

    fn key(&mut self, key: Key, modifiers: Modifiers) {
        self.send(
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    modifiers,
                    pressed,
                    physical_key: None,
                    repeat: false,
                })
                .into(),
        );
        self.keys += 1 + usize::from(modifiers.command);
    }

    fn pick(&mut self, world: [f64; 3]) {
        let w = &mut self.frame.window;
        let [x, y] = w
            .input
            .camera()
            .project_point(world)
            .expect("point in view");
        let (x, y) = w.input.region().window((x as f32, y as f32));
        assert!(
            w.input.region().contains((x, y)),
            "off screen {world:?} ({x},{y})"
        );
        for event in [
            ViewportEvent::PointerMoved { x, y },
            ViewportEvent::PointerPressed(PointerButton::Primary),
            ViewportEvent::PointerReleased(PointerButton::Primary),
        ] {
            w.input.handle(event, false);
        }
        self.clicks += 1;
        let (x, y) = w.input.take_pick().expect("viewport click");
        assert!(sketch_mode::input_editable(&w.creates, &w.sessions));
        if w.creates.sketch.shapes.active() {
            w.creates
                .sketch
                .shapes
                .place(w.input.camera(), [x.into(), y.into()]);
        } else if !w
            .creates
            .sketch
            .viewport
            .take_click(&mut w.input, [x, y], false, true)
        {
            let snapshot = &self.frame.snapshot;
            let prepared = self.renderer.prepare(snapshot.clone()).expect("prepare");
            let hit = self
                .renderer
                .pointer_hit(
                    &prepared,
                    w.input.camera(),
                    &w.scene.visibility,
                    x.round() as u32,
                    y.round() as u32,
                    1.,
                )
                .expect("hit");
            w.scene.selection = selection_at(
                hit,
                snapshot,
                &w.scene.faces,
                &w.scene.edges,
                &w.scene.vertices,
            );
            assert!(
                matches!(w.scene.selection, Selection::Face(_)),
                "face at {world:?}: {hit:?}"
            );
            if let Some(picker) = w.creates.sketch.shells.picker() {
                picker.click_at(
                    &w.scene,
                    snapshot,
                    w.sessions.export_source().map(|s| s.version()),
                    w.scene.selection.marked(),
                    w.input.camera().pixel_ray([x.into(), y.into()]),
                );
                return;
            }
            if let Some(target) = &mut w.creates.sketch.target {
                target.picture();
                w.tabs.model_navigation(w.sessions.tab()).picture = true;
                return;
            }
            let source = w.scene.edit_source.as_ref().expect("source");
            let nav = w.tabs.model_navigation(w.sessions.tab());
            nav.picture = true;
            if let Some(key) =
                commands::picked_row(source, &w.scene.selection, &w.scene.catalogue, snapshot)
                    .expect("tree row")
            {
                commands::select_row(source, nav, key);
            }
        }
    }

    fn step(&mut self, name: &str, step: &str) {
        let label = || step.split("**").nth(1).expect("control in bold");
        let value = || step.split('`').nth(1).expect("literal value");
        let action = step.split_once(' ').expect("action").0;
        match action {
            "Choose" => {
                let name = label();
                // Ignore commands remembered from an earlier tab or tool.
                let id = egui::Id::new(("top button", name));
                self.frame.ctx.data_mut(|d| d.remove::<Rect>(id));
                self.send(vec![]);
                let rect = self
                    .frame
                    .ctx
                    .data(|d| d.get_temp::<Rect>(id))
                    .unwrap_or_else(|| panic!("missing ribbon command {name:?}"));
                let caption = match name {
                    "New sketch…" => "Sketch",
                    _ => name.trim_end_matches('…'),
                };
                assert!(
                    self.visible()
                        .iter()
                        .any(|(t, r)| *t == caption && rect.contains(r.center())),
                    "missing caption {caption:?}"
                );
                self.click(rect);
            }
            "Click" => self.click(self.rect(label())),
            "Select" => {
                geometry::before(
                    &self.frame.window.sessions.export_path().expect("model"),
                    name,
                );
                let rect = self
                    .visible()
                    .into_iter()
                    .find(|(t, r)| *t == label() && r.left() < 260. && r.top() > 80.)
                    .expect("model row")
                    .1;
                self.click(rect);
            }
            "Switch" => {
                let rect = self
                    .visible()
                    .into_iter()
                    .find(|(t, r)| *t == label() && r.top() < 80.)
                    .expect("tab")
                    .1;
                self.click(rect);
            }
            "Set" => {
                let field = self.rect(label());
                let old = self
                    .visible()
                    .into_iter()
                    .filter(|(t, r)| *t == value() && r.left() > field.left())
                    .min_by_key(|(_, r)| (field.center().y - r.center().y).abs() as u32)
                    .expect("old value on the labelled row")
                    .1;
                assert!(
                    (field.center().y - old.center().y).abs() < 32.,
                    "value for {}",
                    label()
                );
                let new = step.split('`').nth(3).expect("replacement number");
                self.click(old);
                self.send(vec![Event::Text(new.into())]);
                self.keys += new.chars().count();
                self.settle();
                self.rect(new);
            }
            "Type" => {
                assert!(self.frame.ctx.text_edit_focused(), "selected number");
                self.send(vec![Event::Text(value().into())]);
                self.keys += value().chars().count();
                self.settle();
                self.rect(value());
            }
            "Press" => {
                let key = Key::from_name(label()).expect("key");
                if key == Key::H {
                    assert!(self.frame.window.creates.sketch.viewport.active());
                    assert!(!self.frame.ctx.egui_wants_keyboard_input());
                    crate::ribbon::keys::send(&self.frame.ctx, 'h');
                    self.send(vec![]);
                    self.keys += 1;
                } else {
                    self.key(key, Modifiers::NONE);
                }
            }
            "Pick" => self.pick(match label() {
                "top face" => [30., 20., 10.],
                "cylindrical wall" => [6., -8., 10.],
                "round top" => [0., 0., 20.],
                "L-shaped face" => [25., 4., 24.],
                "lid top" => [92., 20., 7.],
                "front face" => [37., 0., 12.],
                _ => panic!("{step}"),
            }),
            "Place" => {
                let (x, y) = value().split_once(", ").expect("grid point");
                let point = ferritecad_kernel::PlanarPoint::new(
                    x.parse().expect("x"),
                    y.parse().expect("y"),
                )
                .expect("grid point");
                let world = if let Selection::Face(face) = &self.frame.window.scene.selection {
                    let p = face
                        .sketch_plane()
                        .expect("flat face")
                        .to_model(point)
                        .expect("position");
                    [p.x, p.y, p.z]
                } else {
                    [point.x, point.y, 0.]
                };
                let text = format!("{:.6}, {:.6} mm", point.x, point.y);
                self.pick(world);
                self.settle();
                self.rect(&text);
            }
            "Save" => {
                assert!(std::mem::take(&mut self.save), "Save dialog");
                assert_eq!(value(), format!("{name}.fcad"));
                let path = self.files.path().join(value());
                assert!(
                    self.frame
                        .window
                        .save(ferritecad_jobs::SaveTarget::As(path))
                        .published
                );
                self.settle();
                self.rect(value());
            }
            "Write" => {
                assert!(std::mem::take(&mut self.export), "STL dialog");
                let intent = self.exports.stl_intent().expect("STL options");
                assert_eq!(intent.separate, name == "box");
                assert_eq!(intent.alias, self.files.path().join(format!("{name}.fcad")));
                let path = if intent.separate {
                    self.files.path().to_owned()
                } else {
                    assert_eq!(value(), format!("{name}.stl"));
                    self.files.path().join(value())
                };
                let result =
                    exports::run_stl_export(&intent, &path, false, &OperationContext::default())
                        .expect("write STL");
                assert!(result.complete);
            }
            _ => panic!("unknown action {step}"),
        }
    }

    fn inspect(&mut self, name: &str) {
        if std::env::var_os("FCAD_CAPTURE_DIRECTIONS").is_some() {
            self.capture(name);
            self.settle();
        }
    }

    fn check_hole_caption(&mut self) {
        let caption = self
            .visible()
            .iter()
            .find(|(t, r)| t.starts_with("Clearance for M5") && r.left() < 230.)
            .expect("hole row")
            .0
            .to_owned();
        let complete = |lesson: &Self| {
            lesson.output.shapes.iter().any(|s| {
                matches!(&s.shape, egui::Shape::Text(t) if t.galley.text() == caption
                && s.clip_rect.contains_rect(t.visual_bounding_rect()))
            })
        };
        let at = self.rect(&caption).center();
        self.send(vec![Event::PointerMoved(at)]);
        for _ in 0..45 {
            self.send(vec![]);
        }
        assert!(complete(self), "hover must reveal the full name");
        self.inspect("hole-caption");
        self.send(vec![Event::PointerGone]);
        crate::workspace::restore_widths(&self.frame.ctx, [340., 300.]);
        for _ in 0..20 {
            self.send(vec![]);
        }
        assert!(complete(self), "wide panel must fit the whole name");
        self.inspect("wide-tree");
    }

    fn play(&mut self, name: &str) {
        let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/first-parts");
        let page = fs::read_to_string(docs.join(format!("{name}.md"))).expect("lesson");
        self.settle();
        self.rect("No document is open.");
        let mut number = 0;
        for line in page.lines() {
            if let Some((n, step)) = line.split_once(". ")
                && let Ok(n) = n.parse::<usize>()
            {
                number += 1;
                assert_eq!(number, n);
                eprintln!("{line}");
                self.step(name, step);
                self.settle();
                if step.starts_with("Press **H**") {
                    assert!(self.frame.window.creates.sketch.holes.active());
                }
                if step.starts_with("Choose **Line**") {
                    self.inspect("grid-and-guides");
                } else if step.starts_with("Set **X (mm)**") {
                    self.inspect("box-position");
                } else if step.starts_with("Set **Width (mm)**") && name == "shaft" {
                    self.rect("-6");
                    self.rect("-2");
                    self.inspect("centred-box");
                }
            } else if line.starts_with("![") {
                self.send(vec![Event::PointerGone]);
                self.settle();
                if line.contains("bracket-rib.png") {
                    assert!(
                        !self
                            .visible()
                            .iter()
                            .any(|(s, _)| s.starts_with("Open ends"))
                    );
                }
                self.capture(
                    line.split_once("../images/")
                        .expect("image")
                        .1
                        .strip_suffix(".png)")
                        .expect("PNG"),
                );
                self.settle();
            }
        }
        eprintln!("{name}: {} clicks, {} keys", self.clicks, self.keys);
        geometry::check(self.files.path(), name);
    }
}

#[test]
fn box_and_lid() {
    if let Some(mut l) = Lesson::new() {
        l.play("box");
    }
}

#[test]
fn ribbed_bracket() {
    if let Some(mut l) = Lesson::new() {
        l.play("bracket");
        l.check_hole_caption();
    }
}

#[test]
fn threaded_shaft() {
    if let Some(mut l) = Lesson::new() {
        l.play("shaft");
    }
}

fn on_plate(command: &str) -> Option<Lesson> {
    let mut l = Lesson::new()?;
    l.settle();
    for step in [
        "Click **Plate**",
        "Pick **top face**",
        "Choose **New sketch…**",
        "Choose **Point**",
        "Place at `30, 20`",
        "Choose **Finish**",
        command,
    ] {
        l.step("plate", step);
        l.settle();
    }
    Some(l)
}

#[test]
fn a_boss_grows_out_of_the_picked_face() {
    let Some(mut l) = on_plate("Choose **Boss…**") else {
        return;
    };
    l.rect("Out of part");
    l.inspect("boss-outward");
    l.click(l.rect("Flip direction"));
    l.settle();
    l.rect("Into part");
    l.expect_refusal = true;
    l.click(l.rect("Apply"));
    l.settle();
    assert!(!l.expect_refusal);
    l.rect("The boss cannot join the part on this side. Flip direction or check its position.");
    l.click(l.rect("Flip direction"));
    l.settle();
    l.click(l.rect("Apply"));
    l.settle();
    assert!(!l.frame.window.creates.sketch.boss.active());
}

#[test]
fn drilling_away_from_a_face_offers_a_single_click_back_into_the_part() {
    let Some(mut l) = on_plate("Choose **Hole…**") else {
        return;
    };
    let shaft = |lesson: &Lesson| {
        lesson
            .output
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::LineSegment {
                    points: [a, b],
                    stroke,
                } = &s.shape
                    && stroke.width == 2.5
                    && (a.distance(*b) - 48.).abs() < 0.1
                {
                    Some(*b - *a)
                } else {
                    None
                }
            })
            .expect("visible direction arrow for a through hole")
    };
    l.rect("Into part");
    let into = shaft(&l);
    l.click(l.rect("Flip direction"));
    l.settle();
    assert!(into.dot(shaft(&l)) < 0.);
    l.expect_refusal = true;
    l.click(l.rect("Apply"));
    l.settle();
    assert!(!l.expect_refusal);
    l.rect("No material on this side. Flip direction to drill into the part.");
    l.inspect("hole-outward");
    l.click(l.rect("Flip direction"));
    l.settle();
    l.rect("Into part");
    assert!(
        !l.visible()
            .iter()
            .any(|(s, _)| s.starts_with("No material"))
    );
    l.inspect("hole-inward");
    l.click(l.rect("Apply"));
    l.settle();
    assert!(!l.frame.window.creates.sketch.holes.active());
}

#[test]
fn slow_step_names_the_file_and_cancel_drops_the_pending_reply() {
    let Some(mut l) = Lesson::new() else { return };
    l.settle();
    l.click(l.rect("Plate"));
    l.settle();
    let w = &mut l.frame.window;
    let version = w.sessions.export_source().expect("plate").version();
    let (token, reply) = w.creates.sketch.step.hold_file_read(version);
    l.settle();
    l.rect("Reading STEP…");
    assert!(!l.visible().iter().any(|(s, _)| s.contains("permission")));
    l.frame
        .window
        .creates
        .sketch
        .step
        .advance_read(Duration::from_secs(2));
    l.settle();
    assert!(l.visible().iter().any(|(s, _)| s.contains("flange.step")));
    assert!(l.visible().iter().any(|(s, _)| s.contains("permission")));
    l.capture("waiting-for-step");
    l.settle();
    l.click(l.rect("Cancel"));
    assert!(token.is_cancelled());
    assert!(!reply());
    assert!(!l.frame.window.creates.sketch.step.active());
    assert_eq!(
        l.frame
            .window
            .sessions
            .export_source()
            .expect("unchanged")
            .version(),
        version
    );
}

#[test]
fn fewer_clicks_hole_accepts_generated_centres_and_escape_keeps_the_sketch() {
    let Some(mut l) = Lesson::new() else {
        return;
    };
    l.settle();
    for step in [
        "Click **Plate**",
        "Pick **top face**",
        "Choose **New sketch…**",
        "Press **H**",
    ] {
        l.step("plate", step);
        l.settle();
    }
    assert!(l.frame.window.creates.sketch.viewport.active());
    l.rect("Place a point before opening Hole.");
    for step in [
        "Choose **Patterns**",
        "Click **Add pattern**",
        "Press **H**",
    ] {
        l.step("plate", step);
        l.settle();
    }
    assert!(l.frame.window.creates.sketch.holes.active());
    let finished = sketch_mode::tests::window::version(&l.frame.window);
    l.key(Key::Escape, Modifiers::NONE);
    l.settle();
    assert!(!l.frame.window.creates.sketch.active());
    assert_eq!(
        sketch_mode::tests::window::version(&l.frame.window),
        finished
    );
}

#[test]
fn fewer_clicks_section_and_single_body_readout_leave_selection_empty() {
    let Some(mut l) = Lesson::new() else {
        return;
    };
    l.settle();
    l.step("plate", "Click **Plate**");
    l.settle();
    let start = Instant::now();
    loop {
        let w = &mut l.frame.window;
        let nav = w.tabs.model_navigation(w.sessions.tab());
        w.sessions
            .measure_selection(&w.scene, &l.frame.snapshot, nav, &l.frame.ctx);
        l.send(vec![]);
        if l.visible().iter().any(|(s, _)| s.contains("24000 mm³")) {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "plate measurements"
        );
        std::thread::yield_now();
    }
    for shown in [true, false] {
        crate::ribbon::keys::send(&l.frame.ctx, 'x');
        l.settle();
        let w = &mut l.frame.window;
        assert_eq!(w.input.section.is_some(), shown);
        assert!(matches!(w.scene.selection, Selection::Nothing));
        assert!(w.tabs.model_navigation(w.sessions.tab()).selected.is_none());
    }
}

fn start_outline(l: &mut Lesson, drawing: &str) {
    l.settle();
    for step in ["Click **New**", "Click **Create document**"] {
        l.step("shaft", step);
        l.settle();
    }
    let w = &mut l.frame.window;
    assert!(w.creates.sketch.viewport.begin_base(
        w.scene.document.as_ref().expect("document"),
        w.scene.edit_source.as_ref().expect("source"),
        sketch_mode::BasePlane::Xy
    ));
    l.settle();
    let button = l.rect("Import outline…");
    l.click(button);
    let editor = &mut l.frame.window.creates.sketch.viewport;
    assert!(editor.take_outline_picker());
    let file = l.files.path().join("seal.svg");
    fs::write(&file, drawing).expect("outline");
    assert!(editor.read_outline(file));
    let now = Instant::now();
    while !l.visible().iter().any(|(s, _)| *s == "Insert") {
        l.send(vec![]);
        assert!(now.elapsed() < Duration::from_secs(10));
    }
    l.settle();
}

#[test]
fn outline_open_ends_zoom_and_recheck_before_insert() {
    let Some(mut l) = Lesson::new() else { return };
    start_outline(
        &mut l,
        r#"<svg width="60mm" height="34mm" viewBox="0 0 60 34">
        <path d="M0 0H60 M60 .01V34H0V.04"/></svg>"#,
    );
    l.rect("Join gaps up to");
    l.rect("2 ends joined · largest gap 0.01 mm");
    let before = *l.frame.window.input.camera();
    l.capture("outline-open");
    l.settle();
    l.click(l.rect("2 open ends · Zoom"));
    l.settle();
    let camera = l.frame.window.input.camera();
    assert!(camera.distance() < before.distance() / 100.);
    assert!((camera.target()[0] + 30.).abs() < 1e-4);
    l.capture("outline-zoom");
    l.settle();
    l.click(l.rect("0.020"));
    l.send(vec![Event::Text("0.05".into())]);
    l.key(Key::Enter, Modifiers::NONE);
    let start = Instant::now();
    while !l.visible().iter().any(|(s, _)| *s == "0 open ends") {
        l.send(vec![]);
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "recheck: {:?}",
            l.visible()
        );
    }
    l.rect("4 ends joined · largest gap 0.04 mm");
    l.click(l.rect("Resume placement"));
    l.settle();
    assert_eq!(*l.frame.window.input.camera(), before);
    l.capture("outline-joined");
}

#[test]
fn outline_extrusion_refusal_labels_the_reported_curves_after_leaving_the_tree() {
    let Some(mut l) = Lesson::new() else { return };
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../ferritecad-ui/assets/FerriteCAD.svg");
    start_outline(&mut l, &fs::read_to_string(file).expect("icon"));
    l.capture("outline-icon");
    l.settle();
    l.click(l.rect("Insert"));
    let now = Instant::now();
    while l.frame.window.creates.sketch.viewport.importing_outline() {
        l.send(vec![]);
        assert!(now.elapsed() < Duration::from_secs(10));
    }
    l.settle();
    l.step("shaft", "Choose **Finish**");
    l.settle();
    l.step("shaft", "Choose **Extrude…**");
    l.settle();
    l.click(l.rect("Sketch 1"));
    l.send(vec![Event::PointerGone]);
    l.settle();
    l.capture("outline-refusal");
    l.settle();
    let text = l.visible();
    let reason = text
        .iter()
        .find(|(t, _)| t.contains("meet at a branch"))
        .unwrap_or_else(|| panic!("missing refusal {text:?}"))
        .0;
    let mut numbers = Vec::new();
    for part in reason.split("Line ").skip(1) {
        let number = part.split_whitespace().next().expect("line number");
        l.rect(&format!("Line {number}"));
        numbers.push(number);
    }
    numbers.sort_unstable();
    assert_eq!(numbers, ["18", "20", "5"]);
    assert!(text.iter().any(|(t, _)| t.contains("Remove duplicates")));
}

#[test]
fn outline_highlights_repeated_lines_and_preserves_a_real_branch() {
    let Some(mut l) = Lesson::new() else { return };
    start_outline(
        &mut l,
        r#"<svg width="60mm" height="34mm" viewBox="0 0 60 34">
        <path d="M0 0H60V34H0Z M60 0H0 M12 0H35 M0 0L12 14"/></svg>"#,
    );
    let wait = |l: &mut Lesson, label: &str| {
        let now = Instant::now();
        while !l.visible().iter().any(|(s, _)| *s == label) {
            l.send(vec![]);
            assert!(now.elapsed() < Duration::from_secs(10), "{:?}", l.visible());
        }
        l.settle();
    };
    l.rect("Remove duplicates");
    l.capture("outline-overlap");
    l.settle();
    l.click(l.rect("Remove duplicates"));
    wait(&mut l, "Restore original lines");
    l.capture("outline-clean");
    l.settle();
    let branch = l
        .visible()
        .into_iter()
        .find(|(s, _)| s.starts_with("Branch · "))
        .expect("real branch")
        .0;
    let labels = branch
        .trim_start_matches("Branch · ")
        .split(", ")
        .collect::<Vec<_>>();
    assert_eq!(labels.len(), 3);
    for label in labels {
        l.rect(label);
    }
    l.click(l.rect("Restore original lines"));
    wait(&mut l, "Remove duplicates");
    l.click(l.rect("Remove duplicates"));
    wait(&mut l, "Restore original lines");
    l.click(l.rect("Insert"));
    wait(&mut l, "Import outline…");
}

#[test]
fn outline_preview_and_insert_on_an_empty_sketch() {
    let Some(mut l) = Lesson::new() else { return };
    start_outline(
        &mut l,
        r#"<svg width="60mm" height="34mm" viewBox="0 0 60 34">
        <rect width="60" height="34" rx="6"/><path d="M17 17C17 4 43 4 43 17S17 30 17 17Z"/>
        <circle cx="7" cy="7" r="2"/><circle cx="7" cy="27" r="2"/>
        <circle cx="53" cy="7" r="2"/><circle cx="53" cy="27" r="2"/></svg>"#,
    );
    l.capture("outline-preview");
    l.settle();
    l.pick([0., 0., 0.]);
    let now = Instant::now();
    while l.frame.window.creates.sketch.viewport.importing_outline() {
        l.send(vec![]);
        assert!(now.elapsed() < Duration::from_secs(10));
    }
    l.settle();
    l.rect("Import outline…");
    l.capture("outline-inserted");
    l.settle();
    l.step("shaft", "Choose **Finish**");
    l.settle();
    assert!(!l.frame.window.creates.sketch.viewport.active());
    assert_eq!(
        l.frame
            .window
            .scene
            .edit_source
            .as_ref()
            .expect("model")
            .built_sketches
            .len(),
        1
    );
}

#[test]
fn part_sizes_check_in_background_then_switch_next_to_the_part_name() {
    use ferritecad_document::{Document, SizeTable};
    use ferritecad_types::Dimension;
    let Some(mut l) = Lesson::new() else {
        return;
    };
    let path = l.files.path().join("Mount.fcad");
    let mut doc = Document::create(&path).expect("document");
    let plate = ferritecad_fixtures::result_sets::plate(&mut doc).expect("plate");
    doc.write_changes(&[
        EditChange::AddParameter {
            object: ObjectId::new(),
            name: "depth".into(),
            dimension: Dimension::Length,
            expression: "10 mm".into(),
        },
        EditChange::SetExpressionText {
            object: plate.base,
            slot: ExpressionSlot::ExtrudeDistance,
            source: "depth".into(),
        },
    ])
    .expect("driver");
    let sizes = SizeTable::from_csv(
        "Size,depth\nSlim,5 mm\nStandard,\nTall,18 mm\nTrial,-2 mm",
        &doc.objects().expect("objects"),
        None,
    )
    .expect("table");
    doc.write_changes(&[EditChange::SetSizes(Box::new(sizes))])
        .expect("sizes");
    doc.close().expect("saved");
    l.frame = WindowFrame::open(&path);
    l.frame.window.input.resize(SIZE.0, SIZE.1);
    l.frame.ctx.set_theme(egui::Theme::Light);
    l.settle();
    let w = &mut l.frame.window;
    w.creates
        .sketch
        .parameters
        .begin(w.scene.edit_source.as_ref().expect("source"));
    l.settle();
    l.click(l.rect("Check all"));
    let start = Instant::now();
    loop {
        l.send(vec![]);
        if l.visible().iter().any(|(t, _)| t.contains("Failed")) {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "check results: {:?}",
            l.visible()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    l.settle();
    l.capture("part-sizes");
    l.click(l.rect("Close"));
    l.settle();
    l.click(l.rect("Slim"));
    l.settle();
    for _ in 0..12 {
        l.send(vec![]);
    }
    l.rect("⚠ Trial");
    l.capture("part-sizes-list");
    let at = l.rect("Tall").center();
    l.send(vec![Event::PointerMoved(at)]);
    l.send(vec![button(at, true)]);
    let answer = l.compose(vec![button(at, false)], SIZE, None);
    let request = answer.chosen.parameter.expect("size selection");
    let source = l
        .frame
        .window
        .scene
        .edit_source
        .as_ref()
        .expect("old scene");
    assert_eq!(source.sizes.as_ref().expect("table").active, "Slim");
    let version = source.version;
    l.frame.publish(version, vec![request.size_change()]);
    l.settle();
    l.rect("Tall");
    let w = &mut l.frame.window;
    let source = w.scene.edit_source.as_ref().expect("new scene");
    assert_eq!(
        source
            .expression_slot(plate.base, ExpressionSlot::ExtrudeDistance)
            .expect("depth")
            .expression
            .value(),
        18.
    );
    w.creates.sketch.sheet.create(Default::default());
    l.sheet_ready();
    l.click(l.rect("Save sheet"));
    l.sheet_ready();
    l.click(l.rect("Auto"));
    l.sheet_ready();
    l.rect("18");
    l.capture("part-sizes-sheet");
}
