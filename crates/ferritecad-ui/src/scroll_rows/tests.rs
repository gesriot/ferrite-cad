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
    (result, TRACE.take().unwrap())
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
        ctx.run_ui(input(events), |ui| {
            ui.set_max_width(230.);
            scroll(ui, ("model-rows", TAB), y);
            action = model_panel(ui, TAB, rows, nav, |_| {
                vec![ModelCommand {
                    command: (),
                    label: "Use this row",
                    shortcuts: &[],
                    available: Ok(()),
                }]
            });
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
fn virtual_tree_keeps_row_sizes_extent_identity_and_disclosure() {
    let ctx = Context::default();
    let data = Tree::new();
    let rows = data.rows();
    let mut nav = ModelNavigation::default();
    let frame = |nav: &mut ModelNavigation, y, events| tree_frame(&ctx, &rows, nav, y, events).1;
    let top = frame(&mut nav, Some(0.), vec![]);
    let gap = ctx.global_style().spacing.item_spacing.y;
    let content = top.content.unwrap();
    let heights: Vec<_> = top.widgets[..10].iter().map(|w| w.row.height()).collect();
    let mut offsets = Vec::new();
    let mut sum = 0.;
    for i in 0..1000 {
        offsets.push(sum);
        sum += heights[i % 10] + gap;
    }
    let middle = frame(&mut nav, Some(offsets[500]), vec![]);
    let (heading_y, heading_h) = middle.heading.unwrap();
    assert_eq!(heading_y - middle.content.unwrap().top(), offsets[500]);
    for offset in &mut offsets[500..] {
        *offset += heading_h + gap;
    }
    let height = sum + heading_h;
    assert_eq!(content.height(), height);
    nav.selected = Some(rows[900].key);
    let near_wide = frame(&mut nav, Some(offsets[895]), vec![]);
    let wide = near_wide.widgets.iter().find(|w| w.selected).unwrap();
    assert_eq!(content.width(), wide.row.width());
    assert!(wide.button.left() > wide.row.left());
    let bottom = frame(&mut nav, Some(height - top.visible.unwrap().span()), vec![]);
    let selected_id = wide.id;
    for trace in [&top, &middle, &near_wide, &bottom] {
        let content = trace.content.unwrap();
        let view = trace.visible.unwrap();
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
            let i = rows.iter().position(|r| tree_label(r) == w.label).unwrap();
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
        .unwrap();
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
        .unwrap();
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
    let closed_rect = closed.content.unwrap();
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
    let selected = scrolled.widgets.iter().find(|r| r.selected).unwrap();
    assert_eq!(selected.id, row.id);
    assert!(selected.row.bottom() < scrolled.visible.unwrap().min);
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
