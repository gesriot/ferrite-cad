// SPDX-License-Identifier: MIT
//! §31B: the window's layout, run as the window runs it.
//!
//! Every frame here goes through `workspace::compose`, the function
//! `Live::draw` calls, with real egui widgets and input and the window's own
//! owners (`Tabs`, `Sessions`, the forms, `ViewportInput`). The conversion of the
//! layout into the viewport's pixels is `workspace::region_of`. Nothing here
//! draws a layout of its own. There is no graphics device, so this checks
//! *where* things are and *who* gets a press; that the geometry in that place is
//! the right geometry is the device-backed gate beside the renderer and the
//! native one in `main.rs`.

use super::*;
use crate::workspace::{Answers, Scene, View, compose, region_of};
use crate::{Loads, Sections, claimed_by_interface, exports::Exports};
use ferritecad_ui::{Activity, Hover, PointerButton, TabLabel, TabStrip, ViewportEvent};
use ferritecad_viewport::PixelRect;

/// The window in logical points, as an ordinary display lays it out.
const SCREEN: (f32, f32) = (1024.0, 768.0);

/// What a frame is drawn with besides the owners.
#[derive(Clone, Copy)]
pub(in crate::sessions::tests::tabs) struct Content {
    /// Long sentences in every place the window prints one, and long lists, and
    /// every operation that can be stopped is running.
    loud: bool,
    /// A question that has to be answered first is open.
    modal: bool,
    /// What the last New and the last dialog said: one more group above the
    /// editors, drawn from nothing the editors own.
    outcomes: bool,
}

pub(in crate::sessions::tests::tabs) const QUIET: Content = Content {
    loud: false,
    modal: false,
    outcomes: false,
};
const LOUD: Content = Content {
    loud: true,
    modal: false,
    outcomes: false,
};

pub(in crate::sessions::tests::tabs) struct Laid {
    pub(in crate::sessions::tests::tabs) out: egui::FullOutput,
    pub(in crate::sessions::tests::tabs) answers: Answers,
}

/// An activity with every button on, so the whole toolbar is as wide as it gets.
fn busy_activity<'a>(line: &'a str, document_line: &'a str, running: bool) -> Activity<'a> {
    Activity {
        line,
        document_line,
        can_open: true,
        can_create_document: true,
        can_save: true,
        can_save_as: true,
        can_undo_document: true,
        can_redo_document: true,
        can_export: true,
        can_export_stl: true,
        can_frame_selection: true,
        can_frame_scene: true,
        can_hide: true,
        can_show_all: true,
        can_isolate: true,
        can_undo_visibility: true,
        // Every button that appears only while something runs.
        can_cancel_create: running,
        can_cancel_document: running,
        can_cancel_export: running,
        progress: running.then_some(0.5),
        dirty: true,
        ..Activity::default()
    }
}

/// A long run of words, as a failure message is.
fn sentence(words: usize) -> String {
    (0..words)
        .map(|n| format!("word{n}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// One frame of the whole interface, through the production layout.
pub(in crate::sessions::tests::tabs) fn frame(
    w: &mut Window,
    ctx: &egui::Context,
    screen: (f32, f32),
    pixels_per_point: f32,
    events: Vec<egui::Event>,
    content: Content,
) -> Laid {
    ctx.set_pixels_per_point(pixels_per_point);
    let line = if content.loud {
        sentence(400)
    } else {
        "Ready".to_owned()
    };
    let outcome = if content.loud {
        sentence(1500)
    } else {
        w.sessions
            .status
            .as_str(ferritecad_ui::Language::English)
            .to_owned()
    };
    // A path or an identifier is one word: it cannot wrap, so it must scroll.
    let token = "x".repeat(400);
    let definitions: Vec<_> = if content.loud {
        (0..400)
            .map(|_| ferritecad_ui::Selected::Body {
                name: Some("part"),
                object: "same",
            })
            .collect()
    } else {
        Vec::new()
    };
    let available = crate::tab_availability(
        &w.creates,
        &Loads::default(),
        &Exports::default(),
        &w.sessions,
        &w.input,
        ferritecad_ui::Language::English,
    );
    let tab_rows = w.tabs.labels(&w.sessions);
    let labels: Vec<TabLabel<'_>> = tab_rows
        .iter()
        .map(|(tab, name, dirty, active)| TabLabel {
            description: "",
            key: tab.key(),
            name,
            dirty: *dirty,
            active: *active,
        })
        .collect();
    let model_available = crate::commands::availability(
        &w.creates,
        &w.sessions,
        &w.tabs,
        &Loads::default(),
        &Exports::default(),
        &w.input,
        false,
        ferritecad_ui::Language::English,
    );
    let model = w.sessions.has_session().then(|| {
        (
            w.sessions.tab().key(),
            w.tabs.model_navigation(w.sessions.tab()),
        )
    });
    let forms_scope = if w.sessions.has_session() {
        w.sessions.tab().key()
    } else {
        0
    };
    let (form, sketch) = w.creates.forms();
    let recent = w
        .sessions
        .logical_path()
        .map(|path| crate::last_tabs::recent::Entry {
            path: path.with_file_name("other.fcad"),
            used_ms: 0,
        });
    let sections = Sections {
        recent: recent.as_slice(),
        path_entry: None,
        dialog_failure: (content.loud || content.outcomes).then_some(token.as_str()),
        sketch,
        creating: false,
        stl_form: None,
        can_edit: true,
        document_outcome: outcome.as_str().into(),
        export: None,
        replacing: None,
        form,
        open_over_new: None,
        closing_form: content.modal,
        close_form: content.modal.then_some(ferritecad_ui::CloseFormPanel {
            document: "plate.fcad",
            quitting: false,
        }),
        quit_new: None,
        created: (content.loud || content.outcomes).then_some(token.as_str()),
        reopen: Default::default(),
        recovery: Default::default(),
        checkpoints: None,
        tabs: TabStrip {
            tabs: &labels,
            available,
        },
        forms_scope,
        model,
        model_available,
        model_confirmation: None,
        model_menu: &mut None,
    };
    let mut view = View {
        activity: busy_activity(&line, &outcome, content.loud),
        sections,
        scene: Scene {
            document: w.scene.document.as_deref(),
            sketches: Some(&w.scene.sketches),
            pick: Default::default(),
            edit_source: w.scene.edit_source.as_ref(),
            definitions: &definitions,
            chosen_row: None,
            offers: &[],
            selection_names: &[],
            described: None,
            solves: &[],
        },
    };
    let raw = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(screen.0, screen.1),
        )),
        events,
        ..Default::default()
    };
    let mut answers = Answers::default();
    let mut out = ctx.run_ui(raw, |ui| answers = compose(ui, &mut view));
    out.textures_delta.clear();
    Laid { out, answers }
}

/// Frames until the panels have found their sizes.
fn settle(
    w: &mut Window,
    ctx: &egui::Context,
    screen: (f32, f32),
    pixels_per_point: f32,
    content: Content,
) -> Laid {
    let mut laid = frame(w, ctx, screen, pixels_per_point, vec![], content);
    for _ in 0..3 {
        laid = frame(w, ctx, screen, pixels_per_point, vec![], content);
    }
    laid
}

/// The physical pixels of the window the viewport covers, for a surface that is
/// `screen` points at `pixels_per_point`.
fn region(laid: &Laid, screen: (f32, f32), pixels_per_point: f32) -> PixelRect {
    region_of(
        laid.answers.central,
        pixels_per_point,
        (
            (screen.0 * pixels_per_point) as u32,
            (screen.1 * pixels_per_point) as u32,
        ),
    )
}

fn texts(out: &egui::FullOutput, label: &str) -> Vec<egui::Rect> {
    out.shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::epaint::Shape::Text(t) if t.galley.text() == label => {
                Some(egui::Rect::from_min_size(t.pos, t.galley.size()))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn actions_on_a_document_with_both_sweeps_offer_no_separate_numeric_editor() {
    use crate::curve_fixtures::{Drawing, put, rectangle};
    use ferritecad_document::{
        Body, Expression, ObjectPayload, Revolve, RevolveAxis, RevolveExtent, SolidOperation,
    };
    let mut f = Drawing::new(rectangle(), true);
    let turn = ObjectId::new();
    put(
        &mut f.doc,
        turn,
        "Sector",
        ObjectPayload::Revolve(Revolve {
            profile: f.sketch,
            regions: vec![],
            axis: RevolveAxis::SketchY,
            extent: RevolveExtent::Partial {
                angle: Expression::constant(1.).expect("radians"),
            },
            operation: SolidOperation::NewBody,
            previous: None,
        }),
    );
    put(
        &mut f.doc,
        ObjectId::new(),
        "Turned body",
        ObjectPayload::Body(Body {
            material: None,
            tip_feature: Some(turn),
            rollback: None,
        }),
    );
    let mut w = Window::new(Drawn::Mock, None);
    w.open(&f.path);
    let facts = w.scene.edit_source.as_ref().expect("accepted model");
    for (id, slot) in [
        (
            f.feature,
            ferritecad_document::ExpressionSlot::ExtrudeDistance,
        ),
        (turn, ferritecad_document::ExpressionSlot::RevolveAngle),
    ] {
        assert!(
            facts
                .expression_slot(id, slot)
                .expect("editable slot")
                .refusal
                .is_none()
        );
    }
    let ctx = egui::Context::default();
    let out = settle(&mut w, &ctx, (1280., 1400.), 1., QUIET).out;
    let labels = crate::sketch_mode::tests::widgets::text(&out);
    // The table is the one place for numbers. Its icon may stand without a name.
    let table = egui::Id::new(("top button", "Parameters…"));
    assert!(ctx.data(|d| d.get_temp::<egui::Rect>(table).is_some()));
    let retired: Vec<_> = labels
        .iter()
        .filter(|label| {
            label.as_str() == "Edit extrusion…" || label.starts_with("Edit Revolve angle ")
        })
        .collect();
    assert_eq!(retired, Vec::<&String>::new());
}

fn pointer(at: egui::Pos2, down: Option<bool>) -> Vec<egui::Event> {
    let mut events = vec![egui::Event::PointerMoved(at)];
    if let Some(pressed) = down {
        events.push(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        });
    }
    events
}

/// Whatever is painted, visibly, over the viewport.
fn painted_over(out: &egui::FullOutput, central: egui::Rect) -> Vec<String> {
    let inner = central.shrink(0.75);
    out.shapes
        .iter()
        .filter_map(|clipped| {
            let bounds = clipped
                .shape
                .visual_bounding_rect()
                .intersect(clipped.clip_rect);
            (bounds.is_positive() && bounds.intersects(inner))
                .then(|| format!("{:?} at {bounds:?}", clipped.shape))
        })
        .collect()
}

fn open_plates(w: &mut Window, heights: &[f64]) -> (tempfile::TempDir, Vec<PathBuf>) {
    let root = tempfile::tempdir().expect("root");
    let mut paths = Vec::new();
    for (n, height) in heights.iter().enumerate() {
        let path = root.path().join(format!("plate{n}.fcad"));
        plate(&path, *height);
        assert_eq!(w.open(&path), Opening::Load);
        paths.push(path);
    }
    (root, paths)
}

#[test]
fn long_messages_expand_below_the_viewport_and_never_paint_over_it() {
    let (_root, path, _) = crate::cuts::tests::session_apply::fixture(16);
    let mut w = Window::new(Drawn::Mock, None);
    super::drafts::model_tree::open_facts(&mut w, &path);
    let ctx = egui::Context::default();

    let quiet = settle(&mut w, &ctx, SCREEN, 1.0, QUIET);
    let central = quiet.answers.central;
    // Beside two panels and between two strips, and a real size: a window
    // 1024x768 is not left with a thumbnail.
    assert!(
        central.width() > 380.0 && central.height() > 520.0,
        "{central:?}"
    );
    assert!(
        central.min.x >= 160.0 && central.min.y > 20.0,
        "{central:?}"
    );
    assert!(
        central.max.x < SCREEN.0 && central.max.y < SCREEN.1,
        "{central:?}"
    );
    assert!(
        painted_over(&quiet.out, central).is_empty(),
        "{:?}",
        painted_over(&quiet.out, central)
    );

    // The top strip and all command tabs fit without scrolling.
    for label in ["Open…", "Inspect", "View"] {
        let shown: Vec<_> = quiet
            .out
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::epaint::Shape::Text(t) if t.galley.text() == label => {
                    let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
                    Some(clipped.clip_rect.contains_rect(rect))
                }
                _ => None,
            })
            .collect();
        assert_eq!(shown, [true], "{label} is not wholly in view");
    }
    eprintln!("viewport at 1024x768: {central:?}");

    // Four hundred words in the activity line, fifteen hundred in the document's
    // last outcome, four hundred definitions, sixteen Cuts in the Model tree:
    // only the height of the status strip changes.
    // And one object whose name, kind and note are each a paragraph long.
    for row in &mut w
        .scene
        .edit_source
        .as_mut()
        .expect("accepted catalogue")
        .model_tree
        .rows
    {
        row.name = sentence(60);
        row.kind = sentence(20);
        row.note = sentence(80);
    }
    let loud = settle(&mut w, &ctx, SCREEN, 1.0, LOUD);
    assert_eq!(loud.answers.central.min, central.min);
    assert_eq!(loud.answers.central.max.x, central.max.x);
    assert!(loud.answers.central.max.y < central.max.y);
    let over = painted_over(&loud.out, loud.answers.central);
    assert!(over.is_empty(), "painted over the viewport: {over:?}");
    // And the content is reachable: the words are drawn, in the status strip.
    assert!(
        loud.out.shapes.iter().any(|clipped| matches!(
            &clipped.shape,
            egui::epaint::Shape::Text(t) if t.galley.text().starts_with("word0 word1")
        )),
        "the long message was not drawn at all"
    );
    assert!(SCREEN.1 - loud.answers.central.max.y <= 110.);
}

#[test]
fn the_same_layout_at_two_pixels_per_point_is_the_same_rectangle_twice_as_large() {
    let mut w = Window::new(Drawn::Mock, None);
    let (_root, _paths) = open_plates(&mut w, &[12.0]);
    let one = settle(&mut w, &egui::Context::default(), SCREEN, 1.0, QUIET);
    let two = settle(&mut w, &egui::Context::default(), SCREEN, 2.0, QUIET);
    // The same points, so the same layout.
    assert_eq!(one.answers.central, two.answers.central);
    let a = region(&one, SCREEN, 1.0);
    let b = region(&two, SCREEN, 2.0);
    assert_eq!(
        (b.x(), b.y(), b.width(), b.height()),
        (2 * a.x(), 2 * a.y(), 2 * a.width(), 2 * a.height())
    );
    // A pointer at the same place in points is twice the pixels, and lands at
    // twice the place in the picture; the aspect is the same.
    let mut near = ViewportInput::new();
    near.set_region(a);
    let mut sharp = ViewportInput::new();
    sharp.set_region(b);
    let at = (a.x() as f32 + 30.0, a.y() as f32 + 20.0);
    near.handle(ViewportEvent::PointerMoved { x: at.0, y: at.1 }, false);
    sharp.handle(
        ViewportEvent::PointerMoved {
            x: at.0 * 2.0,
            y: at.1 * 2.0,
        },
        false,
    );
    assert_eq!(near.take_hover(), Hover::At(30.0, 20.0));
    assert_eq!(sharp.take_hover(), Hover::At(60.0, 40.0));
    assert_eq!(near.camera().aspect(), sharp.camera().aspect());
}

#[test]
fn start_page_buttons_reach_their_commands_at_988_points() {
    use crate::start_page::Example;

    let screen = (988., 768.);
    let ctx = egui::Context::default();
    let mut w = Window::new(Drawn::Mock, None);
    for label in [
        "New",
        "Open",
        "Plate",
        "Washer",
        "Angle bracket",
        "Import STEP…",
    ] {
        let laid = settle(&mut w, &ctx, screen, 1., QUIET);
        let buttons = texts(&laid.out, label);
        assert_eq!(buttons.len(), 1, "{label}");
        let at = buttons[0].center();
        let mut clicked = false;
        for down in [None, Some(true), Some(false)] {
            let press = frame(&mut w, &ctx, screen, 1., pointer(at, down), QUIET);
            let chosen = press.answers.chosen;
            clicked |= match label {
                "New" => chosen.new_document,
                "Open" => chosen.open,
                "Plate" => chosen.example == Some(Example::Plate),
                "Washer" => chosen.example == Some(Example::Washer),
                "Angle bracket" => chosen.example == Some(Example::Angle),
                _ => w.creates.sketch.step.active(),
            };
        }
        assert!(clicked, "{label}");
    }
}

#[test]
fn the_file_menu_opens_a_recent_path_with_a_document_on_screen() {
    let ctx = egui::Context::default();
    let mut w = Window::new(Drawn::Mock, None);
    let (_root, paths) = open_plates(&mut w, &[12.0]);
    let screen = (988., 768.);
    let mut click = |label| {
        let laid = settle(&mut w, &ctx, screen, 1., QUIET);
        let buttons = texts(&laid.out, label);
        assert_eq!(buttons.len(), 1, "{label}");
        let at = buttons[0].center();
        let mut answer = None;
        for down in [None, Some(true), Some(false)] {
            let frame = frame(&mut w, &ctx, screen, 1., pointer(at, down), QUIET);
            answer = answer.or(frame.answers.chosen.recent);
        }
        answer
    };
    assert_eq!(click("File"), None);
    assert_eq!(
        click("other.fcad"),
        Some(paths[0].with_file_name("other.fcad"))
    );
}

#[test]
fn an_empty_window_and_an_empty_document_stay_controllable() {
    let ctx = egui::Context::default();
    let mut empty = Window::new(Drawn::Mock, None);
    let laid = settle(&mut empty, &ctx, SCREEN, 1.0, QUIET);
    assert!(laid.answers.central.width() > 380.0, "{:?}", laid.answers);
    assert!(
        !texts(&laid.out, "No document is open.").is_empty(),
        "the Model panel says nothing about having no document"
    );
    // Open… is where a person finds it, and is pressed through the layout.
    let open = texts(&laid.out, "Open…");
    assert_eq!(open.len(), 1, "one Open… button");
    let mut pressed = false;
    for step in [None, Some(true), Some(false)] {
        let at = open[0].center();
        let events = match step {
            None => pointer(at, None),
            other => pointer(at, other),
        };
        pressed |= frame(&mut empty, &ctx, SCREEN, 1.0, events, QUIET)
            .answers
            .chosen
            .open;
    }
    assert!(pressed, "Open… did not answer a press");
    // New is the entry point for creating a document in an empty window.
    assert_eq!(texts(&laid.out, "New…").len(), 1);
    assert!(texts(&laid.out, "Create sketch + Extrude…").is_empty());

    // Opening the first document does not move the viewport: a model framed for
    // the empty window's rectangle is still framed for the one with a tab in it.
    let mut first = Window::new(Drawn::Mock, None);
    let (_root, _paths) = open_plates(&mut first, &[12.0]);
    let with_a_tab = settle(&mut first, &egui::Context::default(), SCREEN, 1.0, QUIET);
    eprintln!(
        "empty {:?} with one tab {:?}",
        laid.answers.central, with_a_tab.answers.central
    );
    assert_eq!(
        laid.answers.central, with_a_tab.answers.central,
        "the first tab moved the viewport"
    );

    // An empty document: no Body, no history, no rows. The window still has its
    // picture and every panel.
    let mut w = Window::new(Drawn::Mock, None);
    w.create(ferritecad_jobs::NewDocument::Empty)
        .expect("an empty document");
    let laid = settle(&mut w, &egui::Context::default(), SCREEN, 1.0, QUIET);
    assert!(laid.answers.central.width() > 380.0);
    assert!(laid.answers.chosen.model.is_none());
    assert!(
        !texts(&laid.out, "No stored model objects").is_empty()
            || !texts(&laid.out, "Model").is_empty(),
        "the Model panel is gone"
    );
    // A fast load can finish before the first layout. Its initial square
    // camera must be framed again for the real (narrow) viewport exactly once.
    let bounds = Some(([-30.0, -20.0, 0.0], [30.0, 20.0, 10.0]));
    let mut input = ViewportInput::new();
    input.frame_extent(bounds).expect("early load framing");
    let mut ready = false;
    crate::workspace::place_view(&mut input, PixelRect::new(0, 0, 0, 0), bounds, &mut ready)
        .expect("not yet drawable");
    assert!(!ready);
    let region = PixelRect::new(230, 106, 494, 602);
    crate::workspace::place_view(&mut input, region, bounds, &mut ready)
        .expect("first usable layout");
    assert!(ready);
    let mut expected = ViewportInput::new();
    expected.set_region(region);
    expected
        .frame_extent(bounds)
        .expect("frame at the right aspect");
    assert_eq!(input.camera(), expected.camera());

    // Later layout changes, including an empty/minimized viewport, only resize
    // the camera: they do not replace the user's view with another Frame all.
    let eye = input.camera().eye();
    let target = input.camera().target();
    for region in [
        PixelRect::new(0, 0, 0, 0),
        PixelRect::new(340, 120, 900, 400),
    ] {
        crate::workspace::place_view(&mut input, region, bounds, &mut ready).expect("later layout");
        assert_eq!(input.camera().eye(), eye);
        assert_eq!(input.camera().target(), target);
    }
}

/// Moves to `at` (in points) and then presses or releases there, as the window
/// is told: each event is judged by what the interface wanted at the end of the
/// last completed frame (`EventResponse::consumed` is that, for a press or a
/// release, and false for an idle move), and then a frame is run with it.
fn deliver(
    w: &mut Window,
    ctx: &egui::Context,
    pixels_per_point: f32,
    at: egui::Pos2,
    down: Option<bool>,
) {
    let tell = |w: &mut Window, event: ViewportEvent, consumed: bool, wants: bool| {
        let claimed = claimed_by_interface(&event, consumed, wants);
        let editable = crate::sketch_mode::input_editable(&w.creates, &w.sessions);
        w.creates
            .sketch
            .viewport
            .route(&mut w.input, event, claimed, editable, false);
    };
    let x = at.x * pixels_per_point;
    let y = at.y * pixels_per_point;
    let wants = ctx.egui_wants_pointer_input();
    tell(w, ViewportEvent::PointerMoved { x, y }, false, wants);
    let _ = frame(w, ctx, SCREEN, pixels_per_point, pointer(at, None), QUIET);
    let Some(pressed) = down else {
        return;
    };
    let wants = ctx.egui_wants_pointer_input();
    let button = PointerButton::Primary;
    let event = if pressed {
        ViewportEvent::PointerPressed(button)
    } else {
        ViewportEvent::PointerReleased(button)
    };
    tell(w, event, wants, wants);
    let laid = frame(w, ctx, SCREEN, pixels_per_point, pointer(at, down), QUIET);
    w.input.set_region(region(&laid, SCREEN, pixels_per_point));
}

impl Window {
    pub(crate) fn click_new_and_create(&mut self, ctx: &egui::Context) {
        let screen = (988., 768.);
        for label in ["New", ferritecad_ui::CREATE_DOCUMENT] {
            let laid = settle(self, ctx, screen, 1., QUIET);
            let at = texts(&laid.out, label)[0].center();
            let mut fired = false;
            for down in [None, Some(true), Some(false)] {
                let answer = frame(self, ctx, screen, 1., pointer(at, down), QUIET).answers;
                fired |= if label == "New" {
                    answer.chosen.new_document
                } else {
                    answer.asked == ferritecad_ui::NewChoice::Create
                };
            }
            assert!(fired, "{label}");
            if label == "New" {
                assert!(self.begin_new());
                self.creates.set_can_create(crate::can_create(
                    &self.creates,
                    &Loads::default(),
                    &Exports::default(),
                    &self.sessions,
                ));
            }
        }
        let request = self
            .answer_new(ferritecad_ui::NewChoice::Create)
            .expect("empty document");
        self.create_from_new(request, Ok(())).expect("create");
    }

    /// A real frame between press and release can invalidate the pending click.
    pub(crate) fn viewport_click(&mut self, ctx: &egui::Context, offset: egui::Vec2) -> [f32; 2] {
        let laid = settle(self, ctx, SCREEN, 1., QUIET);
        let before = region(&laid, SCREEN, 1.);
        self.input.set_region(before);
        let at = laid.answers.central.center() + offset;
        deliver(self, ctx, 1., at, Some(true));
        assert!(!self.can_leave());
        assert_eq!(self.input.region(), before, "a press moved the viewport");
        deliver(self, ctx, 1., at, Some(false));
        assert!(self.can_leave());
        let pick = self
            .input
            .take_pick()
            .expect("viewport click survived layout");
        assert_eq!(pick, before.local((at.x, at.y)));
        [pick.0, pick.1]
    }
}

#[test]
fn panels_keep_their_presses_and_the_viewport_keeps_its_own() {
    let mut w = Window::new(Drawn::Mock, None);
    let (_root, _paths) = open_plates(&mut w, &[12.0]);
    let ctx = egui::Context::default();
    let laid = settle(&mut w, &ctx, SCREEN, 1.0, QUIET);
    let central = laid.answers.central;
    w.input.set_region(region(&laid, SCREEN, 1.0));
    w.input.take_redraw();
    let before = *w.input.camera();

    // A press on each panel and strip, on the real widgets' own ground: the top
    // strip, the Model panel, the Actions panel, the status strip.
    for (what, at) in [
        (
            "top strip",
            egui::pos2(central.center().x, central.min.y - 8.0),
        ),
        (
            "Model panel",
            egui::pos2(central.min.x - 30.0, central.center().y),
        ),
        (
            "Actions panel",
            egui::pos2(central.max.x + 30.0, central.center().y),
        ),
        (
            "status strip",
            egui::pos2(central.center().x, central.max.y + 8.0),
        ),
    ] {
        deliver(&mut w, &ctx, 1.0, at, None);
        deliver(&mut w, &ctx, 1.0, at, Some(true));
        assert!(
            !w.input.is_dragging(),
            "a press on the {what} began a gesture"
        );
        deliver(&mut w, &ctx, 1.0, at, Some(false));
        assert_eq!(
            w.input.take_pick(),
            None,
            "a click on the {what} chose something"
        );
        assert_eq!(*w.input.camera(), before, "the {what} moved the camera");
    }

    // The real Open… button is a press that goes to the button.
    let open = texts(&laid.out, "Open…")[0].center();
    deliver(&mut w, &ctx, 1.0, open, None);
    let pressed = frame(&mut w, &ctx, SCREEN, 1.0, pointer(open, Some(true)), QUIET);
    let released = frame(&mut w, &ctx, SCREEN, 1.0, pointer(open, Some(false)), QUIET);
    assert!(
        pressed.answers.chosen.open || released.answers.chosen.open,
        "the button did not take the press"
    );

    // A click inside the viewport is the viewport's: nothing in a panel's way.
    let inside = central.center();
    deliver(&mut w, &ctx, 1.0, inside, None);
    assert!(!ctx.egui_wants_pointer_input(), "the viewport is egui's");
    deliver(&mut w, &ctx, 1.0, inside, Some(true));
    assert!(w.input.is_dragging());
    deliver(&mut w, &ctx, 1.0, inside, Some(false));
    let (x, y) = w.input.take_pick().expect("a click in the viewport asks");
    assert!((x - central.width() / 2.0).abs() < 1.0);
    assert!((y - central.height() / 2.0).abs() < 1.0);

    // A drag that began in the viewport goes on across the Actions panel, turns
    // the model, and does not pick where it ends.
    deliver(&mut w, &ctx, 1.0, inside, None);
    deliver(&mut w, &ctx, 1.0, inside, Some(true));
    let across = egui::pos2(central.max.x + 60.0, inside.y + 30.0);
    deliver(&mut w, &ctx, 1.0, across, None);
    assert_ne!(*w.input.camera(), before, "the drag stopped at the panel");
    assert!(w.input.is_dragging());
    deliver(&mut w, &ctx, 1.0, across, Some(false));
    assert!(!w.input.is_dragging());
    assert_eq!(w.input.take_pick(), None, "the end of a drag picked");
}

#[test]
fn dragging_a_panel_moves_the_viewport_and_what_was_asked_in_the_old_one_is_dropped() {
    let mut w = Window::new(Drawn::Mock, None);
    let (_root, _paths) = open_plates(&mut w, &[12.0]);
    let ctx = egui::Context::default();
    let laid = settle(&mut w, &ctx, SCREEN, 1.0, QUIET);
    let first = region(&laid, SCREEN, 1.0);
    w.input.set_region(first);
    w.input.take_redraw();

    // A click and a hover are waiting, asked in the first region.
    let inside = laid.answers.central.center();
    deliver(&mut w, &ctx, 1.0, inside, None);
    deliver(&mut w, &ctx, 1.0, inside, Some(true));
    deliver(&mut w, &ctx, 1.0, inside, Some(false));
    deliver(&mut w, &ctx, 1.0, inside, None);

    // The Model panel's edge is dragged 20 points to the right, and the Actions
    // panel's 20 to the right as well: the same size of viewport, further along.
    let central = laid.answers.central;
    let left_edge = egui::pos2(central.min.x, central.center().y);
    let right_edge = egui::pos2(central.max.x, central.center().y);
    for (edge, to) in [(left_edge, 20.0), (right_edge, 20.0)] {
        let mut at = edge;
        let _ = frame(&mut w, &ctx, SCREEN, 1.0, pointer(at, None), QUIET);
        let _ = frame(&mut w, &ctx, SCREEN, 1.0, pointer(at, Some(true)), QUIET);
        for step in 1..=4 {
            at = edge + egui::vec2(to * step as f32 / 4.0, 0.0);
            let _ = frame(&mut w, &ctx, SCREEN, 1.0, pointer(at, None), QUIET);
        }
        let _ = frame(&mut w, &ctx, SCREEN, 1.0, pointer(at, Some(false)), QUIET);
    }
    let moved = settle(&mut w, &ctx, SCREEN, 1.0, QUIET);
    let second = region(&moved, SCREEN, 1.0);
    assert_eq!(second.x(), first.x() + 20, "the Model panel did not move");
    assert_eq!(
        second.width(),
        first.width(),
        "moving both edges changed the size"
    );

    // Same size, different origin: pending asks are forgotten, not answered in
    // the new place.
    assert!(w.input.set_region(second));
    assert_eq!(w.input.take_pick(), None, "an old click survived the move");
    assert_eq!(w.input.take_hover(), Hover::Cleared);
    assert_eq!(w.input.camera().width(), first.width());
}

#[test]
fn each_tab_keeps_its_camera_across_a_layout_change_and_is_fitted_to_the_present_viewport() {
    let mut w = Window::new(Drawn::Mock, None);
    let (_root, paths) = open_plates(&mut w, &[12.0, 20.0]);
    let ctx = egui::Context::default();
    let laid = settle(&mut w, &ctx, SCREEN, 1.0, QUIET);
    let first = region(&laid, SCREEN, 1.0);
    w.input.set_region(first);
    let second_tab = w.sessions.tab();

    // Each tab is turned differently while it is the shown one.
    let turn = |w: &mut Window, dx: f32| {
        let at = (first.x() as f32 + 100.0, first.y() as f32 + 100.0);
        w.input
            .handle(ViewportEvent::PointerMoved { x: at.0, y: at.1 }, false);
        w.input
            .handle(ViewportEvent::PointerPressed(PointerButton::Primary), false);
        w.input.handle(
            ViewportEvent::PointerMoved {
                x: at.0 + dx,
                y: at.1 + 10.0,
            },
            false,
        );
        w.input.handle(
            ViewportEvent::PointerReleased(PointerButton::Primary),
            false,
        );
    };
    turn(&mut w, 60.0);
    let camera_b = *w.input.camera();
    let first_tab = w
        .tabs
        .labels(&w.sessions)
        .iter()
        .map(|(tab, ..)| *tab)
        .find(|tab| *tab != second_tab)
        .expect("the other tab");
    w.switch(first_tab);
    // Opening a tab frames it by its own picture, so it starts from its own view.
    turn(&mut w, -90.0);
    let camera_a = *w.input.camera();
    assert_ne!(camera_a.eye(), camera_b.eye());

    // The panels move while the other tab is shown: a different viewport.
    let narrow = egui::vec2(SCREEN.0 - 120.0, SCREEN.1);
    let relaid = settle(
        &mut w,
        &egui::Context::default(),
        (narrow.x, narrow.y),
        1.0,
        QUIET,
    );
    let present = region(&relaid, (narrow.x, narrow.y), 1.0);
    assert_ne!(present, first);
    w.input.set_region(present);

    // Back and forth: each tab's view is its own, and is fitted to where the
    // viewport is now, not where it was when the tab was left.
    w.switch(second_tab);
    assert_eq!(w.input.camera().eye(), camera_b.eye());
    assert_eq!(w.input.camera().target(), camera_b.target());
    assert_eq!(w.input.region(), present);
    assert_eq!(
        (w.input.camera().width(), w.input.camera().height()),
        (present.width(), present.height())
    );
    w.switch(first_tab);
    assert_eq!(w.input.camera().eye(), camera_a.eye());
    assert_eq!(w.input.region(), present);
    drop(paths);
}

#[test]
fn a_question_expands_the_status_strip_and_blocks_background_actions() {
    let mut w = Window::new(Drawn::Mock, None);
    let (_root, _paths) = open_plates(&mut w, &[12.0]);
    let ctx = egui::Context::default();
    let calm = settle(&mut w, &ctx, SCREEN, 1.0, QUIET);
    let asking = settle(
        &mut w,
        &ctx,
        SCREEN,
        1.0,
        Content {
            loud: false,
            modal: true,
            outcomes: false,
        },
    );
    assert_eq!(asking.answers.central.min, calm.answers.central.min);
    assert_eq!(asking.answers.central.right(), calm.answers.central.right());
    assert!(asking.answers.central.bottom() < calm.answers.central.bottom());
    assert!(!texts(&asking.out, "Answer the question in the right panel.").is_empty());
    assert!(!texts(&asking.out, "Question").is_empty());
    // The rest of the window is drawn and cannot be pressed.
    let open = texts(&asking.out, "Open…")[0].center();
    let mut pressed = false;
    for step in [None, Some(true), Some(false)] {
        let events = pointer(open, step);
        pressed |= frame(
            &mut w,
            &ctx,
            SCREEN,
            1.0,
            events,
            Content {
                loud: false,
                modal: true,
                outcomes: false,
            },
        )
        .answers
        .chosen
        .open;
    }
    assert!(
        !pressed,
        "a disabled button took a press during the question"
    );
}

#[test]
fn a_form_keeps_its_focus_and_text_when_the_groups_above_it_come_and_go() {
    let mut w = Window::new(Drawn::Mock, None);
    let (_root, _paths) = open_plates(&mut w, &[12.0]);
    w.open_extrude_form();
    let ctx = egui::Context::default();
    let laid = settle(&mut w, &ctx, SCREEN, 1.0, QUIET);

    let (feature, value) = w.distance_draft().expect("edit form");
    let before = value.to_owned();
    assert_eq!(feature, w.feature(), "the selected extrusion");
    let label = texts(&laid.out, "Distance (mm)");
    assert_eq!(label.len(), 1, "one distance field");
    let field = texts(&laid.out, &before)
        .into_iter()
        .find(|rect| rect.top() >= label[0].bottom())
        .expect("distance in the text field")
        .center();
    for step in [None, Some(true), Some(false)] {
        let _ = frame(&mut w, &ctx, SCREEN, 1.0, pointer(field, step), QUIET);
    }
    let _ = frame(
        &mut w,
        &ctx,
        SCREEN,
        1.0,
        vec![egui::Event::Text("7".to_owned())],
        QUIET,
    );
    let focused = ctx
        .memory(|memory| memory.focused())
        .expect("the field has focus");
    let typed = w.distance_draft().expect("open").1.to_owned();
    assert_ne!(typed, before, "the keystroke reached the field");

    // Preview delivery and unrelated outcomes must leave the editor alone.
    let preview = std::sync::Arc::new(
        settle(&mut w, &ctx, SCREEN, 1.0, QUIET)
            .answers
            .preview
            .expect("preview"),
    );
    w.creates.sketch.preview.feedback = crate::sessions::preview::Feedback::Ready(preview.clone());
    for content in [
        Content {
            outcomes: true,
            ..QUIET
        },
        QUIET,
        Content {
            outcomes: true,
            ..QUIET
        },
    ] {
        let _ = settle(&mut w, &ctx, SCREEN, 1.0, content);
        assert_eq!(
            ctx.memory(|memory| memory.focused()),
            Some(focused),
            "the field lost its identity when a group above it changed"
        );
        assert_eq!(w.distance_draft().expect("open").1, typed);
    }
    let ready = settle(&mut w, &ctx, SCREEN, 1., QUIET);
    assert_eq!(texts(&ready.out, "Preview shown.").len(), 1);
    w.creates.sketch.sweeps.set_apply(true);
    let enter = egui::Event::Key {
        key: egui::Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    };
    frame(&mut w, &ctx, SCREEN, 1., vec![enter], QUIET);
    assert_eq!(ctx.memory(|memory| memory.focused()), None);
    let request = w
        .creates
        .sketch
        .sweeps
        .take_request()
        .expect("one Enter applies the focused number");
    assert_eq!(request.expected, preview.expected);
    assert_eq!(request.changes, preview.changes);
}

#[test]
fn operation_fields_and_footer_stay_beside_the_viewport() {
    let mut w = Window::new(Drawn::Mock, None);
    let (_root, _) = open_plates(&mut w, &[12.0]);
    for screen in [(988., 768.), (1024., 768.)] {
        let ctx = egui::Context::default();
        let body = w.scene.edit_source.as_ref().expect("source").fillet_bodies[0].body;
        w.tabs.model_navigation(w.sessions.tab()).selected = Some((body, None, None));
        for command in ["Fillet…", "Chamfer…", "Cut…", "Pattern…", "Mirror…"] {
            w.sessions.status = "Previous action".into();
            let idle = settle(&mut w, &ctx, screen, 1., QUIET);
            let at = ctx
                .data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("top button", command))))
                .expect("visible command")
                .center();
            for pressed in [None, Some(true), Some(false)] {
                frame(&mut w, &ctx, screen, 1., pointer(at, pressed), QUIET);
            }
            assert!(w.creates.sketch.operation_open(), "{command}");
            let laid = settle(&mut w, &ctx, screen, 1., QUIET);
            let in_form = |frame: &Laid, label: &str| {
                texts(&frame.out, label).iter().any(|r| {
                    r.left() >= frame.answers.central.right()
                        && r.bottom() <= frame.answers.central.bottom()
                })
            };
            assert!(!in_form(&laid, "Previous action"));
            w.sessions.status = "Current refusal".into();
            let laid = settle(&mut w, &ctx, screen, 1., QUIET);
            assert!(in_form(&laid, "Current refusal"));
            let central = laid.answers.central;
            assert_eq!(central, idle.answers.central, "{command}");
            let overlaps = painted_over(&laid.out, central);
            assert!(overlaps.is_empty(), "{command}: {overlaps:?}");
            for label in ["Preview", "Apply", "Cancel"] {
                let labels = texts(&laid.out, label);
                assert_eq!(labels.len(), 1, "{command} {label}");
                let r = labels[0];
                assert!(
                    r.left() >= central.right()
                        && r.right() <= screen.0
                        && r.top() >= central.top()
                        && r.bottom() <= central.bottom(),
                    "{command} {label} {r:?}"
                );
            }
            let escape = egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Default::default(),
            };
            frame(&mut w, &ctx, screen, 1., vec![escape], QUIET);
            assert!(!w.creates.sketch.active(), "{command} kept the draft");
        }
    }
}

#[test]
fn quiet_panels_refusal_is_visible_then_the_strip_shrinks() {
    let mut w = Window::new(Drawn::Mock, None);
    let (_root, _) = open_plates(&mut w, &[12.]);
    for width in [988., 1280., 1920.] {
        let ctx = egui::Context::default();
        let screen = (width, 800.);
        w.sessions.status.clear();
        let quiet = settle(&mut w, &ctx, screen, 1., QUIET);
        assert!(screen.1 - quiet.answers.central.bottom() < 35.);
        w.sessions.status = "Cannot apply Fillet. Enter a smaller radius and try again.".into();
        let refused = settle(&mut w, &ctx, screen, 1., QUIET);
        assert!(refused.answers.central.bottom() < quiet.answers.central.bottom());
        assert!(refused.out.shapes.iter().any(|shape| matches!(&shape.shape,
            egui::Shape::Text(t) if t.galley.text() == w.sessions.status &&
            shape.clip_rect.contains_rect(egui::Rect::from_min_size(t.pos,t.galley.size())))));
        w.sessions.status.clear();
        assert_eq!(
            settle(&mut w, &ctx, screen, 1., QUIET).answers.central,
            quiet.answers.central
        );
    }
}
