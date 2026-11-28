// SPDX-License-Identifier: MIT
//! §31K: the canvas of the accepted solved drawing in the constraints form, through the
//! form's real widgets and real egui events.
//!
//! The drawings here are built from the app's own `Curve` type over the stored curves'
//! identities, deliberately moved and enlarged so that stored and solved differ: they are
//! **synthetic**, they test what the form does with a drawing, not what a rebuild draws.
//! The real presentations are read by the scene gates (`main.rs`) and the native gates
//! below, which need the kernel and the solver.
#![allow(clippy::panic)]
use super::*;
use crate::sketch::accepted::{
    Curve, Drawing, Part, SELECTED_COLOUR, SIDE_A_COLOUR, SIDE_B_COLOUR, Shape, Target, Unavailable,
};

/// The form on a four-Line plate with a synthetic solved drawing, in one egui context.
pub(super) struct Rig {
    pub(super) _root: Option<tempfile::TempDir>,
    pub(super) stored: Sketch,
    pub(super) ids: Vec<StableEntityId>,
    pub(super) e: Editor,
    pub(super) ctx: egui::Context,
}

/// The stored Sketch drawn twice as large about its centre, one curve for one curve.
pub(crate) fn enlarged(stored: &Sketch) -> Drawing {
    let points: Vec<_> = stored
        .curves
        .iter()
        .flat_map(|c| match c.geometry {
            SketchGeometry::Line { start, end } => vec![start, end],
            _ => Vec::new(),
        })
        .collect();
    let n = points.len() as f64;
    let (cx, cy) = (
        points.iter().map(|p| p.x).sum::<f64>() / n,
        points.iter().map(|p| p.y).sum::<f64>() / n,
    );
    let grow = |p: ferritecad_document::Point2| ferritecad_document::Point2 {
        x: cx + 2.0 * (p.x - cx),
        y: cy + 2.0 * (p.y - cy),
    };
    Drawing::of(
        stored,
        stored.curves.iter().map(|c| {
            let SketchGeometry::Line { start, end } = c.geometry else {
                panic!("a Line polygon")
            };
            (
                c.id,
                SketchGeometry::Line {
                    start: grow(start),
                    end: grow(end),
                },
            )
        }),
    )
}

impl Rig {
    pub(super) fn new(pixels_per_point: f32) -> Self {
        let (root, path, source) = fixture();
        let choice = &source.constraint_sketches[0];
        let stored = choice.stored.clone().expect("stored");
        let ids: Vec<_> = stored.curves.iter().map(|c| c.id).collect();
        let mut e = Editor::default();
        assert!(e.begin(&path, &source, choice.sketch));
        e.show_drawing(enlarged(&stored));
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(pixels_per_point);
        let mut rig = Self {
            _root: Some(root),
            stored,
            ids,
            e,
            ctx,
        };
        for _ in 0..3 {
            rig.frame(vec![]);
        }
        rig
    }

    pub(super) fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        frame_running(&self.ctx, &mut self.e, events, false)
    }

    /// A frame as the window runs it, with a job's state, the focus and a cover given.
    pub(super) fn frame_as(
        &mut self,
        events: Vec<egui::Event>,
        running: bool,
        focused: bool,
        cover: Option<egui::Rect>,
    ) -> egui::FullOutput {
        let e = &mut self.e;
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(988., 768.),
                )),
                events,
                focused,
                ..Default::default()
            },
            |ui| {
                e.draw(ui, running);
                if let Some(cover) = cover {
                    egui::Area::new(egui::Id::new("over the constraints canvas"))
                        .order(egui::Order::Foreground)
                        .fixed_pos(cover.min)
                        .show(ui.ctx(), |ui| {
                            ui.allocate_exact_size(cover.size(), egui::Sense::click_and_drag())
                        });
                }
            },
        );
        output.textures_delta.clear();
        output
    }

    pub(super) fn solved(&self) -> Vec<Curve> {
        match self.e.draft_canvas().expect("a draft").0 {
            Drawing::Solved(curves) => curves.clone(),
            other => panic!("no solved drawing: {other:?}"),
        }
    }

    pub(super) fn canvas(&self) -> &crate::sketch::accepted::Canvas {
        self.e.draft_canvas().expect("a draft").1
    }

    pub(super) fn rect(&self) -> egui::Rect {
        self.canvas().rect().expect("the canvas was drawn")
    }

    /// The screen point of a document point in the view now.
    pub(super) fn screen(&self, p: [f64; 2]) -> egui::Pos2 {
        self.canvas().screen(p).expect("a view")
    }

    /// Where the solved Line `i` starts, ends, and its middle.
    pub(super) fn ends(&self, i: usize) -> [egui::Pos2; 2] {
        match self.solved()[i].shape {
            Shape::Line { start, end } => [self.screen(start), self.screen(end)],
            _ => panic!("a Line"),
        }
    }
    pub(super) fn mid(&self, i: usize) -> egui::Pos2 {
        let [a, b] = self.ends(i);
        a + (b - a) * 0.5
    }

    /// The same Line's middle where the Sketch STORES it, in the view now.
    pub(super) fn stored_mid(&self, i: usize) -> egui::Pos2 {
        let SketchGeometry::Line { start, end } = self.stored.curves[i].geometry else {
            panic!("a Line")
        };
        self.screen([(start.x + end.x) / 2., (start.y + end.y) / 2.])
    }

    pub(super) fn click(&mut self, at: egui::Pos2) {
        click_at(&self.ctx, &mut self.e, at, false);
    }
    pub(super) fn press(&mut self, label: &str) {
        click(&self.ctx, &mut self.e, label);
    }
    pub(super) fn target(&mut self, target: Target) {
        self.press(match target {
            Target::Object => "Object",
            Target::Endpoint => "Endpoint",
            Target::PairA => "Pair A",
            Target::PairB => "Pair B",
            Target::Dimension => "Dimension",
            Target::Rule => "Rule",
        });
        assert_eq!(self.canvas().target(), target);
    }

    pub(super) fn picks(
        &self,
    ) -> (
        Option<StableEntityId>,
        [Option<StableEntityId>; 2],
        LineEndpoint,
    ) {
        let (selected, a, b, _, _) = self.e.draft_state().expect("a draft");
        (selected, [a, b], self.e.draft_pin().expect("a draft"))
    }

    /// Everything a click on the canvas must leave alone.
    pub(super) fn kept(&self) -> (Vec<String>, (usize, usize), bool) {
        let (_, _, _, undo, redo) = self.e.draft_state().expect("a draft");
        (
            self.e.draft_inputs().expect("a draft"),
            (undo, redo),
            self.e.pending.is_some(),
        )
    }

    /// Stroke segments of one colour in a frame, as the screen ends they join. A window
    /// that is still fading in paints every colour at a fraction of its strength, so the
    /// colour is compared at the strength the stroke has.
    pub(super) fn strokes(out: &egui::FullOutput, colour: egui::Color32) -> Vec<[egui::Pos2; 2]> {
        let is = |shown: egui::Color32| {
            let want = colour.gamma_multiply(f32::from(shown.a()) / 255.);
            [
                (shown.r(), want.r()),
                (shown.g(), want.g()),
                (shown.b(), want.b()),
            ]
            .iter()
            .all(|(x, y)| x.abs_diff(*y) <= 1)
        };
        out.shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::LineSegment { points, stroke } if is(stroke.color) => Some(*points),
                _ => None,
            })
            .collect()
    }
}

pub(super) fn near(a: egui::Pos2, b: egui::Pos2) -> bool {
    a.distance(b) < 0.01
}

/// The moved-and-enlarged drawing really differs from the stored one where it is clicked:
/// the middle of a stored Line is far from every solved Line, so a click there is a click
/// on the stored approximation.
fn stored_is_far_from_solved(rig: &Rig) {
    for i in 0..4 {
        let at = rig.stored_mid(i);
        assert!(
            rig.rect().contains(at),
            "stored Line {i} must be on the canvas to be clicked: {at:?}"
        );
        for target in [Target::Object, Target::Endpoint] {
            assert_eq!(
                rig.canvas().would_pick(&rig.solved(), target, at),
                None,
                "Line {i} stored middle {at:?} is near a solved part"
            );
        }
    }
}

#[test]
fn a_click_fills_the_fields_the_lists_fill_for_each_explicit_target_and_only_them() {
    let mut rig = Rig::new(1.);
    stored_is_far_from_solved(&rig);
    let before = rig.kept();
    assert_eq!(rig.picks(), (None, [None, None], LineEndpoint::Start));
    let ids = rig.ids.clone();

    // Object: a Line anywhere along it.
    rig.click(rig.mid(1));
    assert_eq!(rig.picks().0, Some(ids[1]));
    rig.click(rig.mid(2) + egui::vec2(4., 0.));
    assert_eq!(rig.picks().0, Some(ids[2]));
    assert_eq!(
        rig.kept(),
        before,
        "a selection is no input, no step, no request"
    );

    // The click on the stored approximation takes nothing.
    rig.click(rig.stored_mid(0));
    assert_eq!(
        rig.picks().0,
        Some(ids[2]),
        "stored geometry is not the drawing"
    );

    // Endpoint: the stored Line's named end; the pin buttons' own field follows. At a joint
    // where Lines meet the first Line stored takes the click, so the contour 0 → 1 → 2 → 3
    // gives Line 0's Start, and each later joint the End of the Line that comes first.
    rig.target(Target::Endpoint);
    rig.click(rig.ends(0)[0]);
    assert_eq!(
        (rig.picks().0, rig.picks().2),
        (Some(ids[0]), LineEndpoint::Start)
    );
    rig.click(rig.ends(2)[1]);
    assert_eq!(
        (rig.picks().0, rig.picks().2),
        (Some(ids[2]), LineEndpoint::End)
    );
    rig.click(rig.ends(1)[0]);
    assert_eq!(
        (rig.picks().0, rig.picks().2),
        (Some(ids[0]), LineEndpoint::End),
        "the joint of Lines 0 and 1 is Line 0's End, the earlier stored"
    );
    // Along the Line, away from both ends, an Endpoint click takes nothing.
    rig.click(rig.mid(3));
    assert_eq!(rig.picks().0, Some(ids[0]));
    rig.press("Segment 4");
    assert_eq!(rig.picks().0, Some(ids[3]));

    // Pair A and Pair B: the slots, not the selection.
    rig.target(Target::PairA);
    rig.click(rig.mid(0));
    rig.target(Target::PairB);
    rig.click(rig.mid(2));
    assert_eq!(rig.picks().1, [Some(ids[0]), Some(ids[2])]);
    assert_eq!(
        rig.picks().0,
        Some(ids[3]),
        "a pair click leaves the selection"
    );
    assert_eq!(rig.kept(), before);

    // The same four fields by the lists and buttons give the same state.
    let mut lists = Rig::new(1.);
    lists.press("Segment 4");
    lists.press("Segment 1");
    lists.press("Pair Line A");
    lists.press("Segment 3");
    lists.press("Pair Line B");
    lists.press("Segment 4");
    lists.press("Pin End");
    let index =
        |r: &Rig, id: Option<StableEntityId>| id.and_then(|id| r.ids.iter().position(|x| *x == id));
    let by_index = |r: &Rig| {
        let (selected, pair, pin) = r.picks();
        (
            index(r, selected),
            [index(r, pair[0]), index(r, pair[1])],
            pin,
        )
    };
    assert_eq!(by_index(&lists), by_index(&rig));
    assert_eq!(
        by_index(&rig),
        (Some(3), [Some(0), Some(2)], LineEndpoint::End)
    );
}

#[test]
fn the_lists_and_the_canvas_show_one_selection() {
    let mut rig = Rig::new(1.);
    let ids = rig.ids.clone();
    // List to canvas: the picked Line is drawn in the selection colour, and named.
    rig.press("Segment 3");
    let out = rig.frame(vec![]);
    let selected = Rig::strokes(&out, SELECTED_COLOUR);
    let ends = rig.ends(2);
    assert!(
        selected
            .iter()
            .any(|s| near(s[0], ends[0]) && near(s[1], ends[1])),
        "{selected:?} vs {ends:?}"
    );
    assert_eq!(selected.len(), 1);
    assert!(painted(&out, &format!("Selected: Line {}", short(ids[2]))));
    // Canvas to list: the clicked Line is the one the form acts on.
    rig.click(rig.mid(0));
    let out = rig.frame(vec![]);
    assert_eq!(rig.picks().0, Some(ids[0]));
    let selected = Rig::strokes(&out, SELECTED_COLOUR);
    let ends = rig.ends(0);
    assert!(
        selected
            .iter()
            .any(|s| near(s[0], ends[0]) && near(s[1], ends[1]))
    );
    assert_eq!(selected.len(), 1, "only the selection is drawn as selected");
    // Pair slots: A and B in their own colours on their own Lines, named on the top edge
    // while a slot is the target, with the direction each vector runs.
    rig.target(Target::PairA);
    rig.click(rig.mid(1));
    rig.target(Target::PairB);
    rig.click(rig.mid(3));
    let out = rig.frame(vec![]);
    for (colour, line) in [(SIDE_A_COLOUR, 1), (SIDE_B_COLOUR, 3)] {
        let ends = rig.ends(line);
        let drawn = Rig::strokes(&out, colour);
        assert!(
            drawn
                .iter()
                .any(|s| near(s[0], ends[0]) && near(s[1], ends[1])),
            "{line}: {drawn:?}"
        );
    }
    assert!(painted(
        &out,
        &format!(
            "A: Line {} start>end · B: Line {} start>end",
            short(ids[1]),
            short(ids[3])
        )
    ));
    // Turning a vector round with the form's own button changes the words, not the pick.
    rig.press("A: start>end");
    let out = rig.frame(vec![]);
    assert!(painted(
        &out,
        &format!(
            "A: Line {} end>start · B: Line {} start>end",
            short(ids[1]),
            short(ids[3])
        )
    ));
    let (undo, redo) = (rig.kept().1.0, rig.kept().1.1);
    assert_eq!((undo, redo), (0, 0));
    rig.target(Target::PairB);
    rig.click(rig.mid(2));
    assert_eq!(
        rig.e.draft_angle().expect("a draft").1,
        (LineEndpoint::End, LineEndpoint::Start),
        "picking again does not turn a vector round"
    );
}

#[test]
fn a_reversed_line_is_picked_by_its_start_and_end_not_by_the_screen_side() {
    let mut rig = Rig::new(1.);
    rig.target(Target::Endpoint);
    // The contour runs 0 → 1 → 2 → 3, so Line 3 (index 2) runs along the top from right to
    // left: its Start is on the right of the screen, its End on the left. At the left corner,
    // shared with Line 4's Start, the earlier Line wins the tie, and it is Line 3's End.
    let corner = rig.ends(2)[1];
    assert!(rig.ends(2)[0].x > corner.x, "Line 3 runs right to left");
    rig.click(corner);
    assert_eq!(
        (rig.picks().0, rig.picks().2),
        (Some(rig.ids[2]), LineEndpoint::End)
    );
    // The same point of the drawing, with Line 3 stored the other way round: it is now that
    // Line's Start, although it is still the left end on the screen.
    let reversed = Drawing::of(
        &rig.stored,
        rig.solved().iter().enumerate().map(|(i, c)| {
            let Shape::Line { start, end } = c.shape else {
                panic!("a Line")
            };
            let (start, end) = if i == 2 { (end, start) } else { (start, end) };
            (
                c.id,
                SketchGeometry::Line {
                    start: ferritecad_document::Point2 {
                        x: start[0],
                        y: start[1],
                    },
                    end: ferritecad_document::Point2 {
                        x: end[0],
                        y: end[1],
                    },
                },
            )
        }),
    );
    assert!(matches!(reversed, Drawing::Solved(_)));
    rig.e.show_drawing(reversed);
    for _ in 0..3 {
        rig.frame(vec![]);
    }
    rig.target(Target::Endpoint);
    assert!(
        near(rig.ends(2)[0], corner) && rig.ends(2)[0].x < rig.ends(2)[1].x,
        "Line 3 now starts at that corner, on the left"
    );
    rig.click(corner);
    assert_eq!(
        (rig.picks().0, rig.picks().2),
        (Some(rig.ids[2]), LineEndpoint::Start)
    );
    // The Line's other end is shared with Line 2, which is stored earlier and takes the click
    // there: the End of Line 3 is chosen from the list, with its Pin button.
    rig.press("Segment 3");
    rig.press("Pin End");
    assert_eq!(rig.picks().2, LineEndpoint::End);
}

pub(super) fn moved(to: egui::Pos2) -> egui::Event {
    egui::Event::PointerMoved(to)
}

pub(super) fn button(
    pos: egui::Pos2,
    button: egui::PointerButton,
    pressed: bool,
    shift: bool,
) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button,
        pressed,
        modifiers: if shift {
            egui::Modifiers::SHIFT
        } else {
            Default::default()
        },
    }
}

pub(super) fn primary(pos: egui::Pos2, pressed: bool) -> egui::Event {
    button(pos, egui::PointerButton::Primary, pressed, false)
}

pub(super) fn shift_primary(pos: egui::Pos2, pressed: bool) -> egui::Event {
    button(pos, egui::PointerButton::Primary, pressed, true)
}

pub(super) fn middle(pos: egui::Pos2, pressed: bool) -> egui::Event {
    button(pos, egui::PointerButton::Middle, pressed, false)
}

pub(super) fn wheel(points: f32) -> egui::Event {
    egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0., points),
        phase: egui::TouchPhase::Move,
        modifiers: Default::default(),
    }
}

/// Everything the view and the form could change under a gesture that must change nothing.
pub(super) type Facts = (
    Option<(egui::Vec2, f32)>,
    (
        Option<StableEntityId>,
        [Option<StableEntityId>; 2],
        LineEndpoint,
    ),
    (Vec<String>, (usize, usize), bool),
    Target,
);

impl Rig {
    pub(super) fn facts(&self) -> Facts {
        (
            self.canvas().view(),
            self.picks(),
            self.kept(),
            self.canvas().target(),
        )
    }
    /// The middle of Line `i` as a document point (mm), from the drawing.
    pub(super) fn mid_mm(&self, i: usize) -> [f64; 2] {
        match self.solved()[i].shape {
            Shape::Line { start, end } => [(start[0] + end[0]) / 2., (start[1] + end[1]) / 2.],
            _ => panic!("a Line"),
        }
    }
}

#[test]
fn zoom_pan_and_fit_move_only_the_view_and_a_pick_follows_the_view_at_one_and_two_pixels_per_point()
{
    let mut at_both = Vec::new();
    for pixels_per_point in [1., 2.] {
        let mut rig = Rig::new(pixels_per_point);
        let ids = rig.ids.clone();
        let opening = rig.canvas().view().expect("a fitted view");
        let kept = rig.kept();

        // Zoom about the middle of Line 1: that point of the document stays under the
        // pointer, the scale grows, and nothing but the view changed.
        let (anchor, doc) = (rig.mid(1), rig.mid_mm(1));
        let old_mid_2 = rig.mid(2);
        rig.frame(vec![moved(anchor), wheel(80.)]);
        let zoomed = rig.canvas().view().expect("a view");
        assert!(zoomed.1 > opening.1, "the wheel zooms in");
        assert!(
            near(rig.screen(doc), anchor),
            "the point under the cursor moved"
        );
        assert_eq!(rig.kept(), kept);
        // A pick follows the view: Line 2 is where it is drawn now and not where it was.
        rig.click(rig.mid(2));
        assert_eq!(rig.picks().0, Some(ids[2]));
        assert_ne!(rig.mid(2), old_mid_2);
        let spare = rig
            .canvas()
            .would_pick(&rig.solved(), Target::Object, old_mid_2);
        assert_ne!(
            spare.map(|h| h.curve),
            Some(ids[2]),
            "the old place still picks"
        );
        // The pick radius is nine logical points whatever the zoom: exactly nine away from
        // Line 1's middle takes it, a hair more does not.
        let mid = rig.mid(1);
        let [a, b] = rig.ends(1);
        let across = (b - a).normalized().rot90() * 9.;
        let across = egui::vec2(across.x, across.y);
        rig.click(mid + across);
        assert_eq!(
            rig.picks().0,
            Some(ids[1]),
            "{pixels_per_point}x: nine points"
        );
        let on = rig.picks().0;
        rig.click(mid + across * (9.01 / 9.));
        assert_eq!(
            rig.picks().0,
            on,
            "{pixels_per_point}x: more than nine points"
        );

        // A pan with Shift and the primary button: the grabbed point stays under the
        // pointer, the press on a Line does not select it and the release is no click.
        let selection = rig.picks();
        let (grab, drag) = (rig.mid(2), egui::vec2(-17., 9.));
        let before = rig.mid(1);
        rig.frame(vec![moved(grab)]);
        rig.frame(vec![shift_primary(grab, true)]);
        rig.frame(vec![moved(grab + drag)]);
        let held = rig.canvas().panning();
        rig.frame(vec![shift_primary(grab + drag, false)]);
        assert!(held && !rig.canvas().panning());
        assert!(
            near(rig.mid(1), before + drag),
            "the pan moved the drawing by the drag"
        );
        assert_eq!(
            rig.canvas().view().expect("a view").1,
            zoomed.1,
            "a pan keeps the scale"
        );
        assert_eq!(rig.picks(), selection, "a pan selected something");
        // A held middle button pans the same way.
        let (start, end) = (
            rig.canvas().rect().expect("canvas").center(),
            egui::vec2(6., -4.),
        );
        rig.frame(vec![moved(start)]);
        rig.frame(vec![middle(start, true)]);
        rig.frame(vec![moved(start + end)]);
        rig.frame(vec![middle(start + end, false)]);
        assert!(near(rig.mid(1), before + drag + end));

        // Fit is the explicit way back, to the opening view bit for bit.
        rig.press("Fit");
        assert_eq!(
            rig.canvas().view().expect("a view"),
            opening,
            "Fit is not the opening view"
        );
        assert_eq!(rig.picks(), selection);
        at_both.push((
            zoomed,
            rig.picks().0.and_then(|i| ids.iter().position(|x| *x == i)),
        ));
    }
    assert_eq!(
        at_both[0], at_both[1],
        "1x and 2x differ in a view or a pick"
    );
}

#[test]
fn busy_queued_covered_outside_and_unfocused_canvases_change_nothing() {
    // A press begun on an available drawing is not permission for a later release
    // after focus or ownership changed. The refused release also consumes that press.
    for pixels_per_point in [1., 2.] {
        for interruption in ["focus", "covered", "uncovered"] {
            let mut held = Rig::new(pixels_per_point);
            let before = held.facts();
            let at = held.mid(1);
            let cover = (interruption != "focus").then_some(held.rect());
            held.frame(vec![moved(at), primary(at, true)]);
            assert!(held.canvas().pressed());
            for _ in 0..3 {
                held.frame_as(vec![], false, true, cover);
            }
            if interruption == "uncovered" {
                for _ in 0..3 {
                    held.frame(vec![]);
                }
            }
            held.frame_as(
                vec![primary(at, false)],
                false,
                interruption != "focus",
                (interruption == "covered").then_some(held.rect()),
            );
            assert_eq!(
                held.facts(),
                before,
                "{pixels_per_point}x: a release after {interruption} selected"
            );
            assert!(!held.canvas().pressed());
        }

        let mut edge = Rig::new(pixels_per_point);
        // Bring a visible Line just inside the canvas; a three-point motion ends
        // outside while staying within click slop, so this is not the long-drag case.
        let grab = edge.rect().center();
        let delta = egui::vec2(edge.rect().left() + 2. - edge.mid(3).x, 0.);
        edge.frame(vec![moved(grab), middle(grab, true)]);
        edge.frame(vec![moved(grab + delta)]);
        edge.frame(vec![middle(grab + delta, false)]);
        let before = edge.facts();
        let at = edge.mid(3);
        assert!(edge.rect().contains(at));
        let outside = at - egui::vec2(3., 0.);
        assert!(!edge.rect().contains(outside));
        edge.frame(vec![moved(at), primary(at, true)]);
        edge.frame(vec![moved(outside), primary(outside, false)]);
        assert_eq!(
            edge.facts(),
            before,
            "{pixels_per_point}x: release outside selected"
        );
        assert!(!edge.canvas().pressed());
    }
    let mut rig = Rig::new(1.);
    let ids = rig.ids.clone();
    let base = rig.facts();
    let (aim, grab) = (rig.mid(1), rig.mid(2));
    let rect = rig.rect();
    // Every gesture the canvas takes, in one list: a click, a wheel, a Shift pan and a
    // middle pan, then the target buttons and Fit.
    let attempt = |rig: &mut Rig, running: bool, focused: bool, cover: Option<egui::Rect>| {
        for events in [
            vec![moved(aim)],
            vec![primary(aim, true)],
            vec![primary(aim, false)],
            vec![wheel(120.)],
            vec![moved(grab)],
            vec![shift_primary(grab, true)],
            vec![moved(grab + egui::vec2(30., 10.))],
            vec![shift_primary(grab + egui::vec2(30., 10.), false)],
            vec![middle(grab, true)],
            vec![moved(grab + egui::vec2(-20., 5.))],
            vec![middle(grab + egui::vec2(-20., 5.), false)],
        ] {
            rig.frame_as(events, running, focused, cover);
            assert!(!rig.canvas().panning(), "a pan began");
        }
    };
    // A job runs: the form is disabled and says its view is locked.
    attempt(&mut rig, true, true, None);
    assert_eq!(rig.facts(), base, "busy");
    assert!(painted(
        &rig.frame_as(vec![], true, true, None),
        "View locked while the form is busy"
    ));
    // The window is not focused.
    attempt(&mut rig, false, false, None);
    assert_eq!(rig.facts(), base, "unfocused");
    // Another window lies over the canvas (it needs two frames to be there).
    for _ in 0..3 {
        rig.frame_as(vec![], false, true, Some(rect));
    }
    attempt(&mut rig, false, true, Some(rect));
    assert_eq!(rig.facts(), base, "covered");
    for _ in 0..3 {
        rig.frame(vec![]);
    }
    // Outside: a hair beyond each edge of the canvas.
    for outside in [
        rect.left_top() - egui::vec2(1., 1.),
        egui::pos2(rect.right() + 1., rect.center().y),
        egui::pos2(rect.center().x, rect.bottom() + 1.),
    ] {
        rig.frame(vec![moved(outside)]);
        rig.frame(vec![primary(outside, true)]);
        rig.frame(vec![primary(outside, false)]);
        rig.frame(vec![wheel(120.)]);
        assert_eq!(rig.facts(), base, "outside at {outside:?}");
    }
    // A request of the form waits to be taken: nothing on the canvas begins.
    rig.press("Segment 1");
    rig.press("Add Horizontal");
    rig.press("Save constraints copy…");
    assert!(rig.e.pending.is_some());
    let queued = rig.facts();
    attempt(&mut rig, false, true, None);
    rig.press("Pair B");
    rig.press("Fit");
    assert_eq!(rig.facts(), queued, "queued");
    assert!(rig.e.take_request().is_some());
    // The same gestures work as soon as nothing blocks them.
    rig.click(aim);
    assert_eq!(
        rig.picks().0,
        Some(ids[1]),
        "the canvas works when nothing blocks it"
    );
}

#[test]
fn each_missing_drawing_is_stated_in_the_form_and_the_lists_still_pick() {
    let mut rig = Rig::new(1.);
    let ids = rig.ids.clone();
    let out = rig.frame(vec![]);
    assert!(painted(
        &out,
        "Canvas: solved drawing; pending rules not drawn."
    ));
    assert!(painted(&out, "Accepted · solved"));
    assert!(painted(&out, "Object") && painted(&out, "Fit"));
    for why in [
        Unavailable::NotHanded,
        Unavailable::OtherVersion,
        Unavailable::NoDrawing,
        Unavailable::Differs,
        Unavailable::Profile,
        Unavailable::NotDrawable,
    ] {
        rig.e.show_drawing(Drawing::Unavailable(why));
        rig.frame(vec![]);
        let out = rig.frame(vec![]);
        assert!(
            painted(
                &out,
                &format!("Accepted drawing unavailable: {}.", why.short())
            ),
            "{why:?}"
        );
        assert!(painted(
            &out,
            "Coordinates below are stored inputs, not the solved drawing."
        ));
        assert!(
            !painted(&out, "Object") && !painted(&out, "Fit"),
            "no canvas without a drawing"
        );
        assert!(!painted(&out, "Accepted · solved"));
        // The selectors work as they always did.
        rig.press("Segment 2");
        assert_eq!(rig.picks().0, Some(ids[1]));
        rig.press("Segment 3");
        rig.press("Pair Line A");
        assert_eq!(rig.picks().1[0], Some(ids[2]));
        rig.press("Segment 1");
        assert_eq!(rig.picks().0, Some(ids[0]));
    }
    // A form opened with no scene's drawing says so; a draft held on a version that is no
    // longer the accepted one loses its drawing.
    let (_root, path, source) = fixture();
    let mut e = Editor::default();
    assert!(e.begin(&path, &source, source.constraint_sketches[0].sketch));
    assert_eq!(
        e.draft_canvas().expect("a draft").0,
        &Drawing::Unavailable(Unavailable::NotHanded)
    );
}

#[test]
fn rules_still_pending_are_not_in_the_drawing_until_they_are_applied() {
    let mut rig = Rig::new(1.);
    let drawn = rig.solved();
    let before = Rig::strokes(&rig.frame(vec![]), crate::sketch::accepted::DRAWING_COLOUR);
    rig.press("Segment 1");
    rig.press("Add Horizontal");
    rig.press("Segment 2");
    rig.press("Add Vertical");
    enter_field(&rig.ctx, &mut rig.e, "Line length (mm):", "33", false);
    rig.press("Add length");
    let out = rig.frame(vec![]);
    assert_eq!(
        rig.e.draft_edits().expect("edits").add.len(),
        3,
        "three pending rules"
    );
    assert_eq!(
        rig.solved(),
        drawn,
        "a pending rule changed the accepted drawing"
    );
    assert_eq!(
        Rig::strokes(&out, crate::sketch::accepted::DRAWING_COLOUR),
        before,
        "a pending rule moved a drawn curve"
    );
    assert!(painted(&out, "Pending additions:"));
    assert!(rig.e.take_apply_request().is_none() && rig.e.take_request().is_none());
}

/// A single stored Circle drawn at another place and size: the synthetic solved drawing.
pub(super) fn moved_circle(stored: &Sketch) -> Drawing {
    let c = &stored.curves[0];
    let SketchGeometry::Circle { center, radius } = c.geometry else {
        panic!("a Circle")
    };
    Drawing::of(
        stored,
        [(
            c.id,
            SketchGeometry::Circle {
                center: ferritecad_document::Point2 {
                    x: center.x + 8.,
                    y: center.y + 10.,
                },
                radius: radius * 1.5,
            },
        )],
    )
}

/// A closed polygon of `n` Lines on a circle of 40 mm, written with a Sketch and an
/// Extrude by the document's own sample, so the form is the production one.
pub(super) fn polygon_fixture(
    n: usize,
    constrained: bool,
) -> (tempfile::TempDir, PathBuf, ExtrudeEditSource) {
    let (root, path, _) = fixture();
    let mut document = Document::open(&path).expect("source");
    let mut object = document
        .objects()
        .expect("objects")
        .into_iter()
        .find(|o| matches!(o.payload, ferritecad_document::ObjectPayload::Sketch(_)))
        .expect("Sketch");
    let ferritecad_document::ObjectPayload::Sketch(sketch) = &mut object.payload else {
        unreachable!()
    };
    let old_ids: Vec<_> = sketch.curves.iter().map(|c| c.id).collect();
    let points: Vec<_> = (0..n)
        .map(|i| {
            let angle = i as f64 * std::f64::consts::TAU / n as f64;
            ferritecad_document::Point2::new(40. * angle.cos(), 40. * angle.sin()).expect("point")
        })
        .collect();
    sketch.curves = (0..n)
        .map(|i| ferritecad_document::SketchCurve {
            id: old_ids.get(i).copied().unwrap_or_else(StableEntityId::new),
            construction: false,
            geometry: SketchGeometry::Line {
                start: points[i],
                end: points[(i + 1) % n],
            },
        })
        .collect();
    document
        .write(|w| {
            w.put_object(
                object.id,
                object.parent,
                object.ordinal,
                object.name.as_deref(),
                &object.payload,
            )
        })
        .expect("polygon");
    if constrained {
        // As the old 768-point gate does: a horizontal and a length on the last Line, and
        // with them every closure link, so the list of persisted constraints is full.
        let ferritecad_document::ObjectPayload::Sketch(sketch) = &object.payload else {
            unreachable!()
        };
        let last = sketch.curves.last().expect("curve").id;
        let prepared = ferritecad_fixtures::constraint_changes(
            &document,
            object.id,
            &SketchConstraintEdits {
                remove: vec![],
                add: vec![
                    AddSketchConstraint::Line(AddLineConstraint::Line {
                        curve: last,
                        kind: LineConstraintKind::Horizontal,
                    }),
                    AddSketchConstraint::Line(AddLineConstraint::Line {
                        curve: last,
                        kind: LineConstraintKind::Distance(LineLengthMm::new(42.).expect("42")),
                    }),
                ],
            },
        )
        .expect("persisted H and all closure links");
        document.write_changes(&prepared).expect("constraints");
    }
    let source = crate::sketch_facts::Source::read(&document).expect("discovery");
    document.close().expect("close");
    (root, path, source)
}

/// Whether the painted text `label` is whole inside the screen and its clip.
pub(super) fn whole(out: &egui::FullOutput, label: &str, screen: egui::Rect) -> bool {
    out.shapes.iter().any(|s| {
        matches!(&s.shape, egui::Shape::Text(t)
            if t.galley.text() == label
                && s.clip_rect.contains_rect(t.visual_bounding_rect())
                && screen.contains_rect(t.visual_bounding_rect()))
    })
}

#[test]
fn the_form_keeps_its_canvas_its_modes_and_its_actions_reachable_at_768_points() {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(988., 768.));
    let lines = [
        "Cancel constraints draft",
        "Undo",
        "Redo",
        "Clear pending changes",
        "Add length",
        "Replace length",
        "Pin Start",
        "Pin End",
        "Add Fixed point",
        "Pair Line A",
        "Pair Line B",
        "Add Equal length",
        "Add Parallel",
        "Add Perpendicular",
        "Add Collinear",
        "Apply constraints",
        "Save constraints copy…",
        "Object",
        "Endpoint",
        "Pair A",
        "Pair B",
        "Fit",
    ];
    let circle = [
        "Cancel constraints draft",
        "Undo",
        "Redo",
        "Clear pending changes",
        "Add radius",
        "Add diameter",
        "Add Fixed centre",
        "Apply constraints",
        "Save constraints copy…",
        "Object",
        "Endpoint",
        "Pair A",
        "Pair B",
        "Fit",
    ];
    let dir = tempfile::tempdir().expect("dir");
    let shaft = dir.path().join("shaft.fcad");
    crate::feature_tests::write_sector(&shaft, &revolve::SHAFT_T, 137.5);
    let sector = dir.path().join("sector.fcad");
    crate::feature_tests::write_sector(&sector, &revolve::SECTOR_P, 137.5);
    let (_a, _b, plate) = fixture();
    let (_c, polygon_path, polygon) = polygon_fixture(64, false);
    let (_f, held_path, held) = polygon_fixture(64, true);
    let (_d, round_path, round, _) = diameter::round_fixture(&[10.]);
    let (_e, plate_path, _) = fixture();
    // A plate that already holds its lengths: the lists of persisted and pending rules, the
    // stored length of the picked Line and, below, a refusal.
    let (_g, loaded_path, _) = fixture();
    let loaded = persist_rectangle_lengths(&loaded_path);
    let cases: Vec<(&str, PathBuf, ExtrudeEditSource, &[&str])> = vec![
        ("plate", plate_path, plate, &lines),
        (
            "plate with H, V and both lengths persisted",
            loaded_path,
            loaded,
            &lines,
        ),
        ("64-gon", polygon_path, polygon, &lines),
        (
            "64-gon with every closure link and a stored length",
            held_path,
            held,
            &lines,
        ),
        (
            "six-segment shaft closed on the axis",
            shaft.clone(),
            revolve::reading(&shaft),
            &lines,
        ),
        (
            "five-segment sector",
            sector.clone(),
            revolve::reading(&sector),
            &lines,
        ),
        ("circle", round_path, round, &circle),
    ];
    let mut report = Vec::new();
    for (name, path, source, labels) in cases {
        let choice = &source.constraint_sketches[0];
        assert!(choice.refusal.is_none(), "{name}");
        let stored = choice.stored.clone().expect("stored");
        let is_circle = matches!(stored.curves[0].geometry, SketchGeometry::Circle { .. });
        let solved = if is_circle {
            moved_circle(&stored)
        } else {
            enlarged(&stored)
        };
        assert!(matches!(solved, Drawing::Solved(_)), "{name}");
        let mut bottoms = Vec::new();
        for (with_canvas, unsaved) in [(false, false), (true, false), (true, true)] {
            let mut e = Editor::default();
            assert!(e.begin(&path, &source, choice.sketch), "{name}");
            if with_canvas {
                e.show_drawing(solved.clone());
            }
            e.set_session(true, true, unsaved);
            let draft = e.draft.as_mut().expect("draft");
            if !stored.constraints.is_empty() {
                let pick = if stored.curves.len() >= 32 {
                    stored.curves.last()
                } else {
                    stored.curves.first()
                };
                draft.selected = pick.map(|c| c.id);
            }
            // The fully loaded polygon is as the old gate left it, which has no room for a
            // refusal line even without the canvas; every other form carries one.
            if stored.curves.len() < 32 {
                draft.refusal = Some("Enter a positive radius in mm.".to_owned());
            }
            let line = |i: usize, kind| {
                AddSketchConstraint::Line(AddLineConstraint::Line {
                    curve: stored.curves[i].id,
                    kind,
                })
            };
            draft.edits.add = if is_circle {
                Vec::new()
            } else if stored.curves.len() == 4 && !stored.constraints.is_empty() {
                vec![
                    line(2, LineConstraintKind::Horizontal),
                    line(3, LineConstraintKind::Vertical),
                ]
            } else {
                stored
                    .curves
                    .iter()
                    .step_by(2)
                    .map(|c| {
                        AddSketchConstraint::Line(AddLineConstraint::Line {
                            curve: c.id,
                            kind: LineConstraintKind::Horizontal,
                        })
                    })
                    .collect()
            };
            if is_circle {
                draft.edits.add.push(AddSketchConstraint::Circle {
                    curve: stored.curves[0].id,
                    kind: CircleConstraintKind::Radius(CircleRadiusMm::new(7.5).expect("radius")),
                });
            }
            draft
                .choice
                .validate_edits(&draft.edits)
                .unwrap_or_else(|why| panic!("{name}: {why}"));
            let ctx = egui::Context::default();
            for _ in 0..4 {
                frame(&ctx, &mut e, vec![]);
            }
            let out = frame(&ctx, &mut e, vec![]);
            for label in labels.iter().filter(|l| {
                with_canvas || !matches!(**l, "Object" | "Endpoint" | "Pair A" | "Pair B" | "Fit")
            }) {
                assert!(
                    whole(&out, label, screen),
                    "{name} (canvas {with_canvas}, unsaved {unsaved}): {label} is not reachable"
                );
            }
            if with_canvas {
                let rect = e
                    .draft_canvas()
                    .and_then(|(_, c)| c.rect())
                    .expect("canvas");
                assert!(
                    screen.contains_rect(rect),
                    "{name}: the canvas is off the screen {rect:?}"
                );
            }
            let bottom = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == "Save constraints copy…" => {
                        Some(t.visual_bounding_rect().bottom())
                    }
                    _ => None,
                })
                .fold(f32::MIN, f32::max);
            bottoms.push(bottom);
        }
        report.push(format!(
            "{name}: Save bottom {:.1} without the canvas, {:.1} with it, {:.1} with it and the unsaved note",
            bottoms[0], bottoms[1], bottoms[2]
        ));
    }
    for line in &report {
        eprintln!("FORM_BUDGET {line}");
    }
}

// ---- native: the real scene of a real rebuild and solve ------------------------------

pub(super) fn escape() -> egui::Event {
    egui::Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Default::default(),
    }
}

#[test]
fn a_press_is_a_click_only_while_it_stays_put_and_nothing_takes_it_away() {
    let mut rig = Rig::new(1.);
    let ids = rig.ids.clone();
    let base = rig.facts();
    let aim = rig.mid(1);
    let far = aim + egui::vec2(20., 0.);
    // A press that moves further than a click does (even if it comes back), and a release
    // away from where the press was, pick nothing.
    rig.frame(vec![moved(aim)]);
    rig.frame(vec![primary(aim, true)]);
    assert!(rig.canvas().pressed());
    rig.frame(vec![moved(far)]);
    rig.frame(vec![moved(aim)]);
    rig.frame(vec![primary(aim, false)]);
    assert_eq!(rig.facts(), base, "a drag that came back");
    rig.frame(vec![primary(aim, true)]);
    rig.frame(vec![moved(far), primary(far, false)]);
    assert_eq!(rig.facts(), base, "a release elsewhere");
    // Escape, a lost focus and a vanished pointer take the press away; the release then
    // finds nothing to finish.
    for event in [
        escape(),
        egui::Event::WindowFocused(false),
        egui::Event::PointerGone,
    ] {
        rig.frame(vec![moved(aim)]);
        rig.frame(vec![primary(aim, true)]);
        assert!(rig.canvas().pressed());
        rig.frame(vec![event.clone()]);
        assert!(!rig.canvas().pressed(), "{event:?}");
        rig.frame(vec![moved(aim), primary(aim, false)]);
        assert_eq!(rig.facts(), base, "{event:?}");
    }
    // A press with Shift or the middle button is a pan's, not a click's, even when it does
    // not move: it selects nothing, on a Line or off it.
    for (press, release) in [
        (shift_primary(aim, true), shift_primary(aim, false)),
        (middle(aim, true), middle(aim, false)),
        (
            shift_primary(rig.rect().center(), true),
            shift_primary(rig.rect().center(), false),
        ),
    ] {
        rig.frame(vec![moved(aim)]);
        rig.frame(vec![press]);
        rig.frame(vec![release]);
        assert_eq!(rig.facts(), base, "a press that is a pan's");
    }
    // The events of one frame keep their order: a wheel before a press that is still held at
    // the end of the frame is dropped, and the press is read against the view the person
    // saw, so the release picks the Line that was under the pointer.
    let view = rig.canvas().view();
    rig.frame(vec![moved(aim), wheel(120.), primary(aim, true)]);
    assert_eq!(rig.canvas().view(), view, "a held press holds the view");
    rig.frame(vec![primary(aim, false)]);
    assert_eq!(rig.picks().0, Some(ids[1]));
    // The control: the same press and release without any of that is a click.
    rig.click(rig.mid(0));
    assert_eq!(rig.picks().0, Some(ids[0]));
}

impl Rig {
    /// The form on a single stored Circle with a synthetic solved drawing: the same circle
    /// moved by (8, 10) mm and grown by half.
    fn circle() -> Self {
        let (root, path, source, ids) = diameter::round_fixture(&[10.]);
        let choice = &source.constraint_sketches[0];
        let stored = choice.stored.clone().expect("stored");
        let mut e = Editor::default();
        assert!(e.begin(&path, &source, choice.sketch));
        e.show_drawing(moved_circle(&stored));
        let mut rig = Self {
            _root: Some(root),
            stored,
            ids,
            e,
            ctx: egui::Context::default(),
        };
        for _ in 0..3 {
            rig.frame(vec![]);
        }
        rig
    }
}

#[test]
fn a_circle_is_one_curve_picked_by_its_ring_or_its_centre_and_a_single_circle_has_no_pair() {
    let mut rig = Rig::circle();
    let circle = rig.ids[0];
    let Shape::Circle { center, radius } = rig.solved()[0].shape else {
        panic!("a Circle")
    };
    let (middle, on_ring) = (
        rig.screen(center),
        rig.screen([center[0] + radius, center[1]]),
    );
    let before = rig.kept();
    // Object: the ring takes the circle and says so; the centre takes the same circle and
    // says that.
    rig.click(on_ring);
    assert_eq!(rig.picks().0, Some(circle));
    assert_eq!(rig.canvas().circle_part(circle), Some(Part::Ring));
    let out = rig.frame(vec![]);
    assert!(painted(
        &out,
        &format!("Selected: Circle {} · circle", short(circle))
    ));
    rig.click(middle);
    assert_eq!(rig.picks().0, Some(circle), "the centre is the same curve");
    assert_eq!(rig.canvas().circle_part(circle), Some(Part::Centre));
    let out = rig.frame(vec![]);
    assert!(painted(
        &out,
        &format!("Selected: Circle {} · centre", short(circle))
    ));
    // The centre is marked apart: a ring around it in the selection colour.
    let marked = out.shapes.iter().any(|s| match &s.shape {
        egui::Shape::Circle(c) => {
            near(c.center, middle) && c.radius == 9.0 && c.stroke.width == 2.0
        }
        _ => false,
    });
    assert!(marked, "the picked centre is not marked");
    // Choosing the circle in the list says nothing of a part: the circle, not its centre.
    rig.press(&format!("Circle · {}", short(circle)));
    rig.frame(vec![]);
    assert_eq!(rig.picks().0, Some(circle));
    // Endpoint takes the centre only, never the ring.
    rig.target(Target::Endpoint);
    rig.click(on_ring);
    assert_eq!(
        rig.canvas().circle_part(circle),
        Some(Part::Centre),
        "the ring is no end"
    );
    rig.click(middle);
    assert_eq!(rig.canvas().circle_part(circle), Some(Part::Centre));
    // A single circle has nothing to pair: the two slots are not offered.
    let out = rig.frame(vec![]);
    assert!(painted(&out, "Object") && painted(&out, "Endpoint"));
    // A disabled button is painted in the weak text colour, an enabled one in its own.
    let ink = |label: &str| {
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text() == label => Some(t.fallback_color),
            _ => None,
        })
    };
    assert_ne!(
        ink("Pair A").expect("painted"),
        ink("Endpoint").expect("painted"),
        "Pair A is not shown as unavailable"
    );
    rig.press("Pair A");
    assert_ne!(rig.canvas().target(), Target::PairA);
    assert_eq!(rig.picks().1, [None, None]);
    // The numbers of the form are the stored ones' and nothing was added.
    assert_eq!(rig.kept().1, before.1);
    assert_eq!(rig.kept().2, before.2);
    // The stored circle is not the drawing: its centre is not the solved centre.
    let SketchGeometry::Circle { center: stored, .. } = rig.stored.curves[0].geometry else {
        panic!("a Circle")
    };
    assert_ne!([stored.x, stored.y], center);
}

#[test]
fn a_pick_on_the_canvas_brings_its_row_of_a_long_list_into_view() {
    let (_root, path, source) = polygon_fixture(64, false);
    let choice = &source.constraint_sketches[0];
    let stored = choice.stored.clone().expect("stored");
    let ids: Vec<_> = stored.curves.iter().map(|c| c.id).collect();
    let mut e = Editor::default();
    assert!(e.begin(&path, &source, choice.sketch));
    e.show_drawing(enlarged(&stored));
    let ctx = egui::Context::default();
    for _ in 0..4 {
        frame(&ctx, &mut e, vec![]);
    }
    let shown = |out: &egui::FullOutput, prefix: &str| {
        out.shapes.iter().any(|s| {
            matches!(&s.shape, egui::Shape::Text(t)
                if t.galley.text().starts_with(prefix)
                    && s.clip_rect.contains_rect(t.visual_bounding_rect()))
        })
    };
    let out = frame(&ctx, &mut e, vec![]);
    assert!(
        shown(&out, "Segment 1 ·") && !shown(&out, "Segment 41 ·"),
        "the list opens at its top"
    );
    // Segment 41's middle, from the drawing the canvas holds.
    let (view, rect) = {
        let (_, canvas) = e.draft_canvas().expect("canvas");
        (canvas, canvas.rect().expect("drawn"))
    };
    let Drawing::Solved(curves) = e.draft_canvas().expect("draft").0 else {
        panic!("a drawing")
    };
    let Shape::Line { start, end } = curves[40].shape else {
        panic!("a Line")
    };
    let at = view
        .screen([(start[0] + end[0]) / 2., (start[1] + end[1]) / 2.])
        .expect("a view");
    assert!(rect.contains(at));
    click_at(&ctx, &mut e, at, false);
    assert_eq!(e.draft_state().expect("draft").0, Some(ids[40]));
    for _ in 0..3 {
        frame(&ctx, &mut e, vec![]);
    }
    let out = frame(&ctx, &mut e, vec![]);
    assert!(
        shown(&out, "Segment 41 ·"),
        "the picked Line's row was left out of sight"
    );
    // A pick that does not move the selection leaves the list where it is.
    e.draft_canvas_mut()
        .expect("canvas")
        .set_target(Target::PairA);
    click_at(&ctx, &mut e, at, false);
    for _ in 0..3 {
        frame(&ctx, &mut e, vec![]);
    }
    let again = frame(&ctx, &mut e, vec![]);
    assert!(shown(&again, "Segment 41 ·"));
}
