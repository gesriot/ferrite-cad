// SPDX-License-Identifier: MIT

use super::*;
use crate::{ModelAction, ModelCommand, ModelNavigation, ModelRow, model_panel};
use egui::{Context, Event, Id, Pos2, Rangef, Response, pos2, vec2};
use ferritecad_types::ObjectId;
use std::cell::RefCell;

#[derive(Clone, Debug)]
struct Widget {
    label: String,
    row: Rect,
    button: Rect,
    id: Id,
    selected: bool,
}

#[derive(Default)]
struct Trace {
    widgets: Vec<Widget>,
    group_widgets: usize,
    measured_rows: usize,
    blocks: Vec<Rect>,
    sizes: Vec<Vec2>,
    cells: Vec<(usize, Rect)>,
    scroll_x: f32,
    content: Option<Rect>,
    visible: Option<Rangef>,
    heading: Option<(f32, f32)>,
}

thread_local! {
    static TRACE: RefCell<Option<Trace>> = const { RefCell::new(None) };
}

pub(crate) fn widget(ui: &Ui, size: Vec2, r: &Response, label: String, selected: bool) {
    TRACE.with_borrow_mut(|trace| {
        if let Some(trace) = trace {
            let row = ui.min_rect();
            assert_eq!(row.size(), size, "row metrics for {label}");
            trace.widgets.push(Widget {
                label,
                row,
                button: r.rect,
                id: r.id,
                selected,
            });
        }
    });
}

pub(crate) fn heading(ui: &Ui, height: f32) {
    TRACE.with_borrow_mut(|trace| {
        if let Some(trace) = trace {
            trace.heading = Some((ui.cursor().top(), height));
        }
    });
}

pub(crate) fn measured_tree(rows: usize) {
    TRACE.with_borrow_mut(|trace| {
        if let Some(trace) = trace {
            trace.measured_rows += rows;
        }
    });
}

pub(crate) fn report_block(rect: Rect) {
    TRACE.with_borrow_mut(|t| {
        if let Some(t) = t {
            t.blocks.push(rect);
        }
    });
}

pub(crate) fn report_size(size: Vec2) {
    TRACE.with_borrow_mut(|t| {
        if let Some(t) = t {
            t.sizes.push(size);
        }
    });
}

pub(crate) fn report_cell(rect: Rect) {
    TRACE.with_borrow_mut(|t| {
        if let Some(t) = t {
            t.cells.push((t.sizes.len(), rect));
        }
    });
}

pub(crate) fn group_widget() {
    TRACE.with_borrow_mut(|trace| {
        if let Some(trace) = trace {
            trace.group_widgets += 1;
        }
    });
}

pub(crate) fn extent(content: Rect, viewport: Rangef) {
    TRACE.with_borrow_mut(|trace| {
        if let Some(trace) = trace {
            trace.content = Some(content);
            trace.visible = Some(viewport);
        }
    });
}

fn traced<T>(frame: impl FnOnce() -> T) -> (T, Trace) {
    TRACE.replace(Some(Trace::default()));
    let result = frame();
    (result, TRACE.take().expect("started panel trace"))
}

fn scroll(ui: &Ui, salt: impl egui::AsIdSalt, y: Option<f32>) {
    if let Some(y) = y {
        let id = ui.make_persistent_id(egui::IdSalt::new(salt));
        let mut state = egui::scroll_area::State::load(ui.ctx(), id).unwrap_or_default();
        state.offset.y = y;
        state.store(ui.ctx(), id);
    }
}

fn input(events: Vec<Event>) -> egui::RawInput {
    egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(600., 800.))),
        events,
        ..Default::default()
    }
}

fn headless_frame(
    ctx: &Context,
    input: egui::RawInput,
    draw: impl FnMut(&mut Ui),
) -> egui::FullOutput {
    let mut output = ctx.run_ui(input, draw);
    // These CPU-only tests consume the layout without a renderer to upload its font atlas.
    output.textures_delta.clear();
    output
}

const TAB: u64 = 7;

fn tree_frame(
    ctx: &Context,
    rows: &[ModelRow<'_>],
    nav: &mut ModelNavigation,
    y: Option<f32>,
    events: Vec<Event>,
) -> (Option<ModelAction<()>>, Trace, egui::FullOutput) {
    let mut action = None;
    let (out, trace) = traced(|| {
        headless_frame(ctx, input(events), |ui| {
            ui.set_max_width(230.);
            scroll(ui, ("model-rows", TAB), y);
            action = model_panel(
                ui,
                TAB,
                rows,
                nav,
                |_| {},
                |_| {
                    vec![ModelCommand {
                        command: (),
                        label: "Use this row",
                        shortcuts: &[],
                        available: Ok(()),
                    }]
                },
            );
        })
    });
    (action, trace, out)
}

struct Tree {
    keys: Vec<ObjectId>,
    names: Vec<String>,
}

impl Tree {
    fn new() -> Self {
        Self {
            keys: (0..1000).map(|_| ObjectId::new()).collect(),
            names: (0..1000)
                .map(|i| match i {
                    9 => "Second widest datum plane in the assembly".into(),
                    900 => "Pump assembly mounting bracket left hand reference plane".repeat(2),
                    _ => match i % 10 {
                        1 => format!("one\n{i}"),
                        2 => format!("two\nlines\n{i}"),
                        3 => format!("{i}\n"),
                        4 => format!("a{i}\n\nb"),
                        _ => format!("Row {i}"),
                    },
                })
                .collect(),
        }
    }

    fn rows(&self) -> Vec<ModelRow<'_>> {
        let key = |i: usize| (self.keys[i], (i % 10 == 4).then_some(self.keys[0]), None);
        (0..1000)
            .map(|i| {
                let parent = (i > 880 && i <= 900).then(|| key(880));
                ModelRow {
                    key: key(i),
                    parent,
                    depth: usize::from(parent.is_some()),
                    name: &self.names[i],
                    kind: if i < 500 { "body" } else { "plane" },
                    note: "Built",
                    solid_count: match i % 10 {
                        0 => Some(1),
                        4 => Some(2),
                        _ => None,
                    },
                }
            })
            .collect()
    }
}

fn tree_label(row: &ModelRow<'_>) -> String {
    let prefix = if row.key.1.is_some() { "Ref: " } else { "" };
    format!("{prefix}{} · {}", row.name, row.kind)
}

fn mouse(pos: Pos2, button: egui::PointerButton, pressed: bool) -> Vec<Event> {
    vec![
        Event::PointerMoved(pos),
        Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Default::default(),
        },
    ]
}

#[test]
fn tree_row_sizes_follow_content_and_scale_while_collapse_reuses_them() {
    let ctx = Context::default();
    let mut tree = Tree::new();
    let mut nav = ModelNavigation::default();
    let frame = |tree: &Tree, nav: &mut ModelNavigation| {
        tree_frame(&ctx, &tree.rows(), nav, Some(0.), vec![]).1
    };
    frame(&tree, &mut nav);
    let old = frame(&tree, &mut nav);
    assert_eq!(old.measured_rows, 0);
    tree.names[900].push_str(" plus a longer assembly reference on the same row");
    let renamed = frame(&tree, &mut nav);
    assert_eq!(renamed.measured_rows, tree.names.len());
    let width = |trace: &Trace| trace.content.expect("tree extent").width();
    assert!(width(&renamed) > width(&old));

    nav.collapsed.insert(tree.rows()[880].key);
    let collapsed = frame(&tree, &mut nav);
    assert_eq!(collapsed.measured_rows, 0);
    assert!(width(&collapsed) < width(&old));
    nav.collapsed.clear();
    let reopened = frame(&tree, &mut nav);
    assert_eq!(reopened.measured_rows, 0);
    assert_eq!(width(&reopened), width(&renamed));

    ctx.set_pixels_per_point(2.);
    let scaled = frame(&tree, &mut nav);
    assert_eq!(scaled.measured_rows, tree.names.len());
    assert_eq!(frame(&tree, &mut nav).measured_rows, 0);

    ctx.global_style_mut(|style| style.override_font_id = Some(egui::FontId::proportional(24.)));
    let changed_font = frame(&tree, &mut nav);
    assert_eq!(changed_font.measured_rows, tree.names.len());
    assert!(width(&changed_font) > width(&scaled));
    assert_eq!(frame(&tree, &mut nav).measured_rows, 0);

    // Same font id and family list, different font data behind the first name.
    let mut fonts = egui::FontDefinitions::default();
    let first = fonts.families[&egui::FontFamily::Proportional][0].clone();
    let hack = std::sync::Arc::clone(&fonts.font_data["Hack"]);
    fonts.font_data.insert(first, hack);
    ctx.set_fonts(fonts);
    let monospace = frame(&tree, &mut nav);
    assert_eq!(monospace.measured_rows, tree.names.len());
    assert_ne!(width(&monospace), width(&changed_font));
    assert_eq!(frame(&tree, &mut nav).measured_rows, 0);
}

#[test]
fn virtual_tree_keeps_row_sizes_extent_identity_and_disclosure() {
    let ctx = Context::default();
    let data = Tree::new();
    let rows = data.rows();
    let mut nav = ModelNavigation::default();
    let frame = |nav: &mut ModelNavigation, y, events| tree_frame(&ctx, &rows, nav, y, events).1;
    let top = frame(&mut nav, Some(0.), vec![]);
    let gap = ctx.global_style().spacing.item_spacing.y;
    let content = top.content.expect("measured list content");
    let heights: Vec<_> = top.widgets[..10].iter().map(|w| w.row.height()).collect();
    let mut offsets = Vec::new();
    let mut sum = 0.;
    for i in 0..1000 {
        offsets.push(sum);
        sum += heights[i % 10] + gap;
    }
    let middle = frame(&mut nav, Some(offsets[500]), vec![]);
    let (heading_y, heading_h) = middle.heading.expect("visible section heading");
    assert_eq!(
        heading_y - middle.content.expect("measured list content").top(),
        offsets[500]
    );
    for offset in &mut offsets[500..] {
        *offset += heading_h + gap;
    }
    let height = sum + heading_h;
    assert_eq!(content.height(), height);
    nav.selected = Some(rows[900].key);
    let near_wide = frame(&mut nav, Some(offsets[895]), vec![]);
    let wide = near_wide
        .widgets
        .iter()
        .find(|w| w.selected)
        .expect("selected widget");
    assert_eq!(content.width(), wide.row.width());
    assert!(wide.button.left() > wide.row.left());
    let bottom = frame(
        &mut nav,
        Some(height - top.visible.expect("list viewport").span()),
        vec![],
    );
    let selected_id = wide.id;
    for trace in [&top, &middle, &near_wide, &bottom] {
        let content = trace.content.expect("measured list content");
        let view = trace.visible.expect("list viewport");
        let actually_visible = offsets
            .iter()
            .enumerate()
            .filter(|(i, top)| {
                let top = content.top() + **top;
                view.intersects(Rangef::new(top, top + heights[*i % 10]))
            })
            .count();
        // At most one extra widget: the selected row may be clipped.
        assert!((actually_visible..=actually_visible + 1).contains(&trace.widgets.len()));
        for w in &trace.widgets {
            let i = rows
                .iter()
                .position(|r| tree_label(r) == w.label)
                .expect("known tree row");
            assert_eq!(w.row.top() - content.top(), offsets[i]);
            if w.selected {
                assert_eq!(w.id, selected_id);
            }
        }
    }
    let middle = frame(&mut nav, Some(offsets[500]), vec![]);
    let target = &middle.widgets[3];
    let index = rows
        .iter()
        .position(|r| tree_label(r) == target.label)
        .expect("fixture row in the measured list");
    frame(
        &mut nav,
        Some(offsets[500]),
        mouse(target.button.center(), egui::PointerButton::Primary, true),
    );
    frame(
        &mut nav,
        None,
        mouse(target.button.center(), egui::PointerButton::Primary, false),
    );
    assert_eq!(nav.selected, Some(rows[index].key));

    let at_parent = frame(&mut nav, Some(offsets[880]), vec![]);
    let parent = at_parent
        .widgets
        .iter()
        .find(|w| w.label == tree_label(&rows[880]))
        .expect("fixture row in the measured list");
    let toggle = pos2(parent.row.left() + 2., parent.row.center().y);
    frame(
        &mut nav,
        None,
        mouse(toggle, egui::PointerButton::Primary, true),
    );
    let closed = frame(
        &mut nav,
        None,
        mouse(toggle, egui::PointerButton::Primary, false),
    );
    assert!(nav.collapsed.contains(&rows[880].key));
    let closed_rect = closed.content.expect("measured list content");
    assert_eq!(closed_rect.width(), top.widgets[9].row.width());
    assert!(closed_rect.width() < content.width());
    assert_eq!(height - closed_rect.height(), offsets[901] - offsets[881]);
}

#[test]
fn scrolling_the_context_row_offscreen_keeps_its_command_address() {
    let ctx = Context::default();
    let data = Tree::new();
    let rows = data.rows();
    let mut nav = ModelNavigation {
        epoch: 31,
        ..Default::default()
    };
    let (_, top, _) = tree_frame(&ctx, &rows, &mut nav, None, vec![]);
    let row = &top.widgets[5];
    let pos = row.button.center();
    for down in [true, false] {
        tree_frame(
            &ctx,
            &rows,
            &mut nav,
            None,
            mouse(pos, egui::PointerButton::Secondary, down),
        );
    }
    assert_eq!(nav.selected, Some(rows[5].key));
    let (_, scrolled, out) = tree_frame(&ctx, &rows, &mut nav, Some(8000.), vec![]);
    let selected = scrolled
        .widgets
        .iter()
        .find(|r| r.selected)
        .expect("selected widget");
    assert_eq!(selected.id, row.id);
    assert!(selected.row.bottom() < scrolled.visible.expect("list viewport").min);
    assert!(egui::Popup::is_any_open(&ctx));
    // The context menu paints above the panel's action button with the same label.
    let command = out
        .shapes
        .iter()
        .rev()
        .find_map(|clipped| match &clipped.shape {
            egui::Shape::Text(t) if t.galley.text() == "Use this row" => {
                Some(t.visual_bounding_rect().center())
            }
            _ => None,
        })
        .expect("open menu command");
    tree_frame(
        &ctx,
        &rows,
        &mut nav,
        None,
        mouse(command, egui::PointerButton::Primary, true),
    );
    let (asked, _, _) = tree_frame(
        &ctx,
        &rows,
        &mut nav,
        None,
        mouse(command, egui::PointerButton::Primary, false),
    );
    assert_eq!(
        asked,
        Some(ModelAction {
            tab: TAB,
            epoch: 31,
            row: rows[5].key,
            edit: ()
        })
    );
    assert!(!egui::Popup::is_any_open(&ctx));
}

#[test]
fn virtual_definitions_keep_offscreen_width_height_and_pointer_responses() {
    use crate::{RowVisibility, Selected, definitions_panel};
    use ferritecad_viewport::PickId;

    let ctx = Context::default();
    let data = Tree::new();
    let definitions: Vec<_> = data
        .names
        .iter()
        .map(|name| Selected::Body {
            name: Some(name),
            object: "body-id",
        })
        .collect();
    let offers: Vec<_> = (0..1000)
        .map(|i| match i % 3 {
            0 => RowVisibility::Neither,
            1 => RowVisibility::Hide(PickId::NOTHING),
            _ => RowVisibility::Show(PickId::NOTHING),
        })
        .collect();
    let frame = |chosen, y, events| {
        let mut reply = Default::default();
        let (_, trace) = traced(|| {
            headless_frame(&ctx, input(events), |ui| {
                ui.set_max_width(230.);
                scroll(ui, "scroll_area", y);
                reply = definitions_panel(ui, &definitions, chosen, &offers);
            })
        });
        (reply, trace)
    };
    // Measure one natural widget of each height, including trailing and adjacent newlines.
    let (_, top) = frame(Some(4), Some(0.), vec![]);
    let gap = ctx.global_style().spacing.item_spacing.y;
    let ordinary = top.widgets[0].row.height();
    let height_of = |i: usize| match i % 10 {
        1..=4 => top.widgets[i % 10].row.height(),
        _ => ordinary,
    };
    let mut offsets = Vec::new();
    let mut sum = 0.;
    for i in 0..1000 {
        offsets.push(sum);
        sum += height_of(i) + gap;
    }
    assert_eq!(
        top.content.expect("measured list content").height(),
        sum - gap
    );
    let (_, wide) = frame(Some(900), Some(offsets[900]), vec![]);
    let wide = wide
        .widgets
        .iter()
        .find(|w| w.selected)
        .expect("selected widget");
    assert_eq!(
        top.content.expect("measured list content").width(),
        wide.row.width()
    );

    for at in [0, 507, 995] {
        let y = offsets[at].min(sum - gap - top.visible.expect("list viewport").span());
        let (_, trace) = frame(Some(900), Some(y), vec![]);
        let content = trace.content.expect("measured list content");
        let view = trace.visible.expect("list viewport");
        assert_eq!(
            content.size(),
            top.content.expect("measured list content").size()
        );
        let visible = offsets
            .iter()
            .enumerate()
            .filter(|(i, top)| {
                let top = content.top() + **top;
                view.intersects(Rangef::new(top, top + height_of(*i)))
            })
            .count();
        // The selected definition is the only permitted extra row.
        assert!((visible..=visible + 1).contains(&trace.widgets.len()));
        for w in &trace.widgets {
            let i = definitions
                .iter()
                .position(|d| d.summary() == w.label)
                .expect("fixture row in the measured list");
            assert_eq!(w.row.top() - content.top(), offsets[i]);
            assert_eq!(w.selected, i == 900);
            assert_eq!(w.button.left() == w.row.left(), i % 3 == 0);
            if w.selected {
                assert_eq!(w.id, wide.id);
            }
        }
        let target = trace
            .widgets
            .iter()
            .find(|w| {
                w.row.top() >= view.min
                    && w.row.bottom() <= view.max
                    && !w.selected
                    && definitions
                        .iter()
                        .position(|d| d.summary() == w.label)
                        .expect("known definition")
                        % 3
                        == 1
            })
            .expect("fixture row in the measured list");
        let index = definitions
            .iter()
            .position(|d| d.summary() == target.label)
            .expect("fixture row in the measured list");
        let pos = target.button.center();
        assert_eq!(
            frame(None, None, vec![Event::PointerMoved(pos)]).0.hovered,
            Some(index)
        );
        frame(None, None, mouse(pos, egui::PointerButton::Primary, true));
        assert_eq!(
            frame(None, None, mouse(pos, egui::PointerButton::Primary, false))
                .0
                .pressed,
            Some(index)
        );
    }
}

#[test]
fn horizontal_wheel_reaches_the_same_offset_for_a_visible_or_offscreen_selection() {
    use crate::{Selected, definitions_panel};
    let data = Tree::new();
    let rows = data.rows();
    let definitions: Vec<_> = data
        .names
        .iter()
        .map(|name| Selected::Body {
            name: Some(name),
            object: "body-id",
        })
        .collect();
    for tree in [true, false] {
        let mut widths = Vec::new();
        for selected in [0, 900] {
            let ctx = Context::default();
            let mut nav = ModelNavigation {
                selected: Some(rows[selected].key),
                ..Default::default()
            };
            let mut width = 0.;
            let mut offset = 0.;
            for i in 0..55 {
                let pos = pos2(100., 120.);
                let mut events = vec![Event::PointerMoved(pos)];
                if i == 10 {
                    events.push(Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        phase: egui::TouchPhase::Move,
                        delta: vec2(-100., 0.),
                        modifiers: Default::default(),
                    });
                }
                let mut raw = input(events);
                raw.time = Some(i as f64 / 60.);
                let _ = headless_frame(&ctx, raw, |ui| {
                    egui::Panel::left("list").exact_size(230.).show(ui, |ui| {
                        let available = ui.available_width();
                        let area =
                            egui::ScrollArea::both()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.set_max_width(available);
                                    if tree {
                                        model_panel::<()>(
                                            ui,
                                            TAB,
                                            &rows,
                                            &mut nav,
                                            |_| {},
                                            |_| vec![],
                                        );
                                    } else {
                                        definitions_panel(ui, &definitions, Some(selected), &[]);
                                    }
                                });
                        width = area.content_size.x;
                        offset = area.state.offset.x;
                    });
                });
            }
            widths.push(width);
            assert!((offset - 100.).abs() < 0.01, "offset was {offset}");
        }
        assert_eq!(widths[0], widths[1]);
    }
}

#[test]
fn clipping_the_section_header_keeps_the_width_of_its_separator() {
    let data = Tree::new();
    let mut rows = data.rows();
    for row in &mut rows {
        row.kind = "plane";
        row.name = "XY";
        row.parent = None;
        row.depth = 0;
        row.solid_count = None;
    }
    let ctx = Context::default();
    let mut nav = ModelNavigation::default();
    let (_, top, _) = tree_frame(&ctx, &rows, &mut nav, Some(0.), vec![]);
    let (_, middle, _) = tree_frame(&ctx, &rows, &mut nav, Some(8000.), vec![]);
    assert!(top.heading.is_some());
    assert!(middle.heading.is_none());
    assert_eq!(
        middle.content.expect("scrolled list").size(),
        top.content.expect("full separator").size()
    );
}

struct ChoicePage {
    ids: Vec<Id>,
    content: Vec2,
    clip: Rect,
    after: Option<Response>,
    clicked: Option<usize>,
}

fn choice_page(ctx: &Context, virtualized: bool, y: f32, events: Vec<Event>) -> ChoicePage {
    choice_page_width(ctx, virtualized, y, events, 147.)
}

fn choice_page_width(
    ctx: &Context,
    virtualized: bool,
    y: f32,
    events: Vec<Event>,
    width: f32,
) -> ChoicePage {
    let mut page = ChoicePage {
        ids: vec![],
        content: Vec2::ZERO,
        clip: Rect::NOTHING,
        after: None,
        clicked: None,
    };
    headless_frame(ctx, input(events), |ui| {
        page.ids.clear();
        ui.set_max_width(width);
        let area = egui::ScrollArea::vertical()
            .max_height(180.)
            .vertical_scroll_offset(y)
            .show(ui, |ui| {
                page.clip = ui.clip_rect();
                let rows = ScrollRows::clipped(ui);
                for index in 0_usize..80 {
                    page.ids.push(ui.next_auto_id());
                    let label = format!("Cut circle into body number {index}…");
                    let enabled = !index.is_multiple_of(5);
                    let refused = index.is_multiple_of(3);
                    let reason = "The same explanation wraps below its button in a narrow panel.";
                    let clicked = if virtualized {
                        rows.choice(ui, label, enabled, refused.then_some(reason))
                    } else {
                        let response =
                            ui.add_enabled(enabled && !refused, egui::Button::new(label));
                        response.clicked()
                    };
                    if clicked {
                        page.clicked = Some(index);
                    }
                    if refused {
                        if virtualized {
                            rows.label(ui, reason);
                        } else {
                            ui.label(reason);
                        }
                    }
                }
                page.after = Some(ui.button("Next group"));
            });
        page.content = area.content_size;
    });
    page
}

#[test]
fn a_narrower_choice_list_rewraps_its_buttons_and_refusals_immediately() {
    let ctx = Context::default();
    let original = Context::default();
    for _ in 0..2 {
        choice_page_width(&ctx, true, 0., vec![], 350.);
        choice_page_width(&original, false, 0., vec![], 147.);
    }
    let wide = choice_page_width(&ctx, true, 0., vec![], 350.);
    let narrow = choice_page_width(&ctx, true, 0., vec![], 147.);
    let expected = choice_page_width(&original, false, 0., vec![], 147.);
    assert!(narrow.content.y > wide.content.y);
    assert_eq!(narrow.content, expected.content);
    assert_eq!(
        narrow.after.expect("following group").rect,
        expected.after.expect("original group").rect
    );
}

#[test]
fn choice_pages_preserve_button_identity_refusal_wrapping_and_the_following_group() {
    let height = choice_page(&Context::default(), false, 0., vec![])
        .content
        .y;
    for y in [0., height * 0.5, height - 180.] {
        let original = Context::default();
        let clipped = Context::default();
        for _ in 0..2 {
            choice_page(&original, false, y, vec![]);
            choice_page(&clipped, true, y, vec![]);
        }
        let expected = choice_page(&original, false, y, vec![]);
        let (actual, trace) = traced(|| choice_page(&clipped, true, y, vec![]));
        assert!((1..=12).contains(&trace.group_widgets));
        assert_eq!(expected.ids, actual.ids);
        assert_eq!(expected.content, actual.content);
        let next = expected.after.expect("button following the list");
        let after = actual.after.expect("button following the clipped list");
        assert_eq!((next.id, next.rect), (after.id, after.rect));
        let mut visible = Vec::new();
        for (index, id) in actual.ids.iter().enumerate() {
            let reference = original.read_response(*id).expect("original choice");
            if let Some(row) = clipped.read_response(*id) {
                assert_eq!(row.rect, reference.rect);
                assert_eq!(row.enabled(), reference.enabled());
                if row.enabled() && actual.clip.contains(row.rect.center()) {
                    visible.push((index, row.rect.center()));
                }
            } else {
                assert!(!actual.clip.intersects(reference.rect));
            }
        }
        assert!((1..=12).contains(&visible.len()), "{y} {visible:?}");
        let (index, center) = visible[0];
        for (ctx, virtualized) in [(&original, false), (&clipped, true)] {
            choice_page(
                ctx,
                virtualized,
                y,
                mouse(center, egui::PointerButton::Primary, true),
            );
            let action = choice_page(
                ctx,
                virtualized,
                y,
                mouse(center, egui::PointerButton::Primary, false),
            );
            assert_eq!(action.clicked, Some(index));
        }
    }
}

#[derive(Debug, PartialEq)]
struct PaintedLabel {
    text: String,
    rect: Rect,
    glyphs: Vec<(char, Pos2)>,
}

fn solve_page(
    ctx: &Context,
    sketches: &[crate::SolvedSketch<'_>],
    width: f32,
    y: f32,
    virtualized: bool,
) -> (Vec<PaintedLabel>, Trace) {
    solve_page_input(ctx, sketches, width, y, virtualized, vec![])
}

fn solve_page_input(
    ctx: &Context,
    sketches: &[crate::SolvedSketch<'_>],
    width: f32,
    y: f32,
    virtualized: bool,
    events: Vec<Event>,
) -> (Vec<PaintedLabel>, Trace) {
    let (out, trace) = traced(|| {
        let mut raw = input(events);
        raw.screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 220.)));
        headless_frame(ctx, raw, |ui| {
            let panel_width = ui.available_width();
            let area = egui::ScrollArea::both()
                .id_salt("ferritecad actions scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.set_max_width(panel_width);
                    let salt = "ferritecad sketch solves";
                    scroll(ui, salt, Some(y));
                    if virtualized {
                        crate::sketch_solves_panel(ui, sketches, &[]);
                    } else {
                        ui.label("Sketch solves");
                        egui::ScrollArea::vertical().id_salt(salt).show_viewport(
                            ui,
                            |ui, viewport| {
                                for (index, sketch) in sketches.iter().enumerate() {
                                    let response =
                                        egui::Grid::new(("ferritecad sketch solve", index))
                                            .num_columns(2)
                                            .show(ui, |ui| {
                                                report_size(Vec2::ZERO);
                                                for (label, value) in sketch.rows() {
                                                    report_cell(ui.label(label).rect);
                                                    report_cell(
                                                        ui.add(egui::Label::new(value).truncate())
                                                            .rect,
                                                    );
                                                    ui.end_row();
                                                }
                                            });
                                    let rect = response.response.rect;
                                    report_block(rect);
                                }
                                extent(ui.min_rect(), viewport.y_range());
                            },
                        );
                    }
                });
            TRACE.with_borrow_mut(|t| t.as_mut().expect("trace").scroll_x = area.state.offset.x);
        })
    });
    let text = out
        .shapes
        .iter()
        .filter_map(|shape| {
            let egui::Shape::Text(text) = &shape.shape else {
                return None;
            };
            let rect = Rect::from_min_size(text.pos, text.galley.size());
            shape.clip_rect.intersects(rect).then(|| PaintedLabel {
                text: text.galley.text().to_owned(),
                rect,
                glyphs: text
                    .galley
                    .rows
                    .iter()
                    .flat_map(|row| {
                        let origin = text.pos + row.pos.to_vec2();
                        row.glyphs
                            .iter()
                            .map(move |glyph| (glyph.chr, origin + glyph.pos.to_vec2()))
                    })
                    .collect(),
            })
        })
        .collect();
    (text, trace)
}

#[test]
fn sketch_report_pages_keep_the_original_columns_rows_and_glyph_positions() {
    let reasons = [
        "First repetition".to_owned(),
        "Second repetition".to_owned(),
    ];
    let names: Vec<_> = (0..18)
        .map(|n| format!("Sketch {n} on a separate work plane\nwith a second line"))
        .collect();
    let sketches: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(i, name)| crate::SolvedSketch {
            name: Some(name),
            object: "0195d292-2e10-72db-b286-cd1e197a929a",
            degrees_of_freedom: i,
            redundant: &reasons[..i % 3],
        })
        .collect();
    for (width, scale) in [(230., 1.), (450., 1.), (230., 2.), (450., 2.)] {
        let original = Context::default();
        let clipped = Context::default();
        for context in [&original, &clipped] {
            context.set_pixels_per_point(scale);
            headless_frame(context, input(vec![]), |_| {});
            if scale == 2. {
                context.global_style_mut(|style| {
                    style.spacing.item_spacing = vec2(7.5, 4.25);
                    style.spacing.interact_size.y = 14.;
                    style.override_font_id = Some(egui::FontId::proportional(17.));
                });
            }
        }
        for _ in 0..3 {
            solve_page(&original, &sketches, width, 0., false);
        }
        let (_, base) = solve_page(&original, &sketches, width, 0., false);
        let bottom = base.content.expect("original report extent").height() - 180.;
        for y in [0., bottom * 0.5, bottom] {
            for _ in 0..2 {
                solve_page(&original, &sketches, width, y, false);
                solve_page(&clipped, &sketches, width, y, true);
            }
            let (expected, all) = solve_page(&original, &sketches, width, y, false);
            let (actual, visible) = solve_page(&clipped, &sketches, width, y, true);
            let extent = visible.content.expect("clipped report extent");
            assert_eq!(
                extent,
                all.content.expect("original report extent"),
                "at {width}, {y}"
            );
            assert!((1..=4).contains(&visible.blocks.len()));
            assert_eq!(
                visible.sizes,
                all.blocks.iter().map(Rect::size).collect::<Vec<_>>()
            );
            for &(block, _) in &visible.cells {
                assert!(visible.blocks.contains(&all.blocks[block - 1]));
            }
            let expected_cells = all
                .cells
                .iter()
                .copied()
                .filter(|(block, _)| visible.blocks.contains(&all.blocks[block - 1]))
                .collect::<Vec<_>>();
            assert_eq!(
                visible.cells, expected_cells,
                "cell rectangles at {width}, {y}"
            );
            assert_eq!(actual, expected, "visible grid cells at {width}, {y}");
        }
    }
}

#[test]
fn shrinking_sketch_reports_uses_the_cold_narrow_layout_for_every_block() {
    let names: Vec<_> = (0..18)
        .map(|i| format!("Long sketch report name {i} on a distant work plane"))
        .collect();
    let sketches: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(i, name)| crate::SolvedSketch {
            name: Some(name),
            object: "0195d292-2e10-72db-b286-cd1e197a929a",
            degrees_of_freedom: i,
            redundant: &[],
        })
        .collect();
    let narrow = Context::default();
    let resized = Context::default();
    for _ in 0..3 {
        solve_page(&narrow, &sketches, 230., 0., true);
        solve_page(&resized, &sketches, 450., 0., true);
    }
    let (_, wide) = solve_page(&resized, &sketches, 450., 0., true);
    let (_, fresh) = solve_page(&narrow, &sketches, 230., 0., true);
    assert!(
        wide.content.expect("wide extent").width() > fresh.content.expect("narrow extent").width()
    );
    assert!(
        wide.sizes
            .iter()
            .zip(&fresh.sizes)
            .all(|(before, after)| before.x > after.x)
    );
    for y in [0., 800., 1650.] {
        for frame in 0..4 {
            let mut events = vec![Event::PointerMoved(pos2(100., 120.))];
            if frame == 2 {
                events.push(Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    phase: egui::TouchPhase::Move,
                    delta: vec2(-100., 0.),
                    modifiers: Default::default(),
                });
            }
            let (a, cold) = solve_page_input(&narrow, &sketches, 230., y, true, events.clone());
            let (b, shrunk) = solve_page_input(&resized, &sketches, 230., y, true, events);
            assert_eq!(shrunk.sizes.len(), sketches.len());
            assert_eq!(shrunk.sizes, cold.sizes);
            assert_eq!(shrunk.content, cold.content);
            assert_eq!(shrunk.scroll_x, cold.scroll_x);
            assert_eq!(shrunk.cells, cold.cells);
            assert_eq!(a, b);
        }
    }
}
