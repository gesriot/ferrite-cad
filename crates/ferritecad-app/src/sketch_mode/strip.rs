// SPDX-License-Identifier: MIT
//! The draft owns rule checks, history and completion in the same frame as the fields.
use super::{Draft, Pending, Tool, rules::Button};
use crate::ribbon::{Command, Group, Icon, Tile, strip};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    Pick(Tool),
    Rule(Button),
    Reference,
    Delete,
    Convert,
    Undo,
    Redo,
    Icons,
    Patterns,
    Look,
}
use Action::*;

const GROUPS: &[Group<Action>] = &[
    Group(
        "Draw",
        &[
            Pick(Tool::Select),
            Pick(Tool::Project),
            Pick(Tool::Point),
            Pick(Tool::Line),
            Pick(Tool::Rectangle),
            Pick(Tool::Circle),
            Pick(Tool::ThreePointArc),
            Pick(Tool::Spline),
            Pick(Tool::Text),
            Pick(Tool::Slot),
            Pick(Tool::Polygon),
        ],
    ),
    Group(
        "Edit",
        &[
            Pick(Tool::Trim),
            Pick(Tool::Extend),
            Pick(Tool::Offset),
            Pick(Tool::Fillet),
            Pick(Tool::Chamfer),
            Pick(Tool::Mirror),
            Patterns,
            Delete,
            Convert,
            Undo,
            Redo,
            Icons,
            Look,
        ],
    ),
    Group(
        "Rules",
        &[
            Rule(Button::Coincident),
            Rule(Button::Horizontal),
            Rule(Button::Vertical),
            Rule(Button::Parallel),
            Rule(Button::Perpendicular),
            Rule(Button::Equal),
            Rule(Button::Collinear),
            Rule(Button::Fix),
            Rule(Button::Tangent),
            Rule(Button::Symmetric),
            Rule(Button::Midpoint),
            Rule(Button::PointOnCurve),
        ],
    ),
    Group(
        "Dimensions",
        &[
            Rule(Button::Distance),
            Rule(Button::Radius),
            Rule(Button::Diameter),
            Rule(Button::Angle),
            Reference,
        ],
    ),
];

pub(crate) fn shortcuts() -> impl Iterator<Item = (&'static str, &'static str)> {
    GROUPS
        .iter()
        .flat_map(|g| g.1)
        .filter_map(|&action| {
            let name = match action {
                Pick(tool) => tool.label(),
                Rule(button) => button.label(),
                Convert => "Construction",
                _ => return None,
            };
            (!action.key().is_empty()).then_some((action.key(), name))
        })
        .chain([
            ("G", Tool::CenterRectangle.label()),
            ("E", "Finish and open Extrude"),
            ("H", "Finish and open Hole"),
        ])
}

pub(crate) fn has_key(c: char) -> bool {
    shortcuts().any(|(key, _)| key.starts_with(c.to_ascii_uppercase()))
}

impl Action {
    fn key(self) -> &'static str {
        match self {
            Pick(Tool::Point) => "P",
            Pick(Tool::CenterRectangle) => "G",
            Pick(Tool::Line) => "L",
            Pick(Tool::Rectangle) => "R",
            Pick(Tool::Circle) => "C",
            Pick(Tool::ThreePointArc) => "A",
            Rule(Button::Distance) => "D",
            Pick(Tool::Trim) => "T",
            Pick(Tool::Offset) => "O",
            Convert => "X",
            _ => "",
        }
    }

    fn command(self, draft: &Draft) -> Command {
        match self {
            Pick(tool) => {
                let (icon, help) = match tool {
                    Tool::Select => (Icon::Select, "Pick points, curves or constraints to edit."),
                    Tool::Project => (
                        Icon::Project,
                        "Use an edge or vertex of the model in this sketch.",
                    ),
                    Tool::Line => (Icon::Line, "Draw connected straight segments."),
                    Tool::Ellipse => (
                        Icon::Circle,
                        "Set the center, first axis and perpendicular radius.",
                    ),
                    Tool::Diameter => (Icon::Circle, "Pick opposite ends of a diameter."),
                    Tool::ThreeCircle => (Icon::Circle, "Draw a circle through three points."),
                    Tool::TwoTangents => (
                        Icon::Circle,
                        "Pick two supports and a point on the new circle.",
                    ),
                    Tool::ThreeTangents => (
                        Icon::Circle,
                        "Pick three lines or circles near the contacts.",
                    ),
                    Tool::MidLine => (Icon::Line, "Pick the midpoint and an end."),
                    Tool::Axis => (
                        Icon::Line,
                        "Draw the construction axis for Revolve and Mirror.",
                    ),
                    Tool::TangentArc => (
                        Icon::Arc,
                        "Continue the last line smoothly. Space toggles line and arc.",
                    ),
                    Tool::Circle => (Icon::Circle, "Set a centre and a point on the circle."),
                    Tool::Text => (
                        Icon::Text,
                        "Click the baseline anchor and type on the sketch.",
                    ),
                    Tool::Point => (Icon::Point, "Place a sketch point."),
                    Tool::Rectangle => (
                        Icon::Rectangle,
                        "Draw from opposite corners. Press G for a center rectangle or use the arrow for more methods.",
                    ),
                    Tool::CenterRectangle => (Icon::Rectangle, "Pick the center, then a corner."),
                    Tool::ThreePointRectangle => {
                        (Icon::Rectangle, "Pick a side and the perpendicular height.")
                    }
                    Tool::Slot => (Icon::Slot, "Draw a slot with round ends."),
                    Tool::Polygon => (Icon::Polygon, "Draw a regular polygon."),
                    Tool::ThreePointArc => (Icon::Arc, "Draw an arc through three points."),
                    Tool::CenterArc => (Icon::CenterArc, "Set the centre and ends of an arc."),
                    Tool::Spline => (Icon::Spline, "Draw a smooth curve through points."),
                    Tool::Trim => (
                        Icon::Trim,
                        "Remove part of a curve up to its intersections.",
                    ),
                    Tool::Extend => (Icon::Extend, "Lengthen a curve to an intersection."),
                    Tool::Offset => (Icon::Offset, "Copy a chain at a given distance."),
                    Tool::Fillet => (Icon::Fillet, "Round a corner between two lines."),
                    Tool::Chamfer => (Icon::Chamfer, "Bevel a corner between two lines."),
                    Tool::Mirror => (Icon::Mirror, "Reflect selected curves across a line."),
                };
                Command::new(tool.label(), icon, help, self.key())
            }
            Reference => match selected_measurement(draft) {
                Some((_, true)) => Command::new(
                    "Make driving",
                    Icon::Driving,
                    "Use this value to constrain the sketch.",
                    "",
                ),
                Some((_, false)) => Command::new(
                    "Make reference",
                    Icon::Reference,
                    "Measure without constraining the sketch.",
                    "",
                ),
                None => Command::new(
                    "Reference",
                    Icon::Reference,
                    "Show a measurement without constraining the sketch.",
                    "",
                ),
            },
            Rule(button) => {
                let (icon, help) = match button {
                    Button::Coincident => (Icon::Coincident, "Join two points."),
                    Button::Horizontal => (Icon::Horizontal, "Keep a line horizontal."),
                    Button::Vertical => (Icon::Vertical, "Keep a line vertical."),
                    Button::Parallel => (Icon::Parallel, "Keep two lines parallel."),
                    Button::Perpendicular => {
                        (Icon::Perpendicular, "Hold two lines at a right angle.")
                    }
                    Button::Equal => (Icon::Equal, "Give two segments equal lengths."),
                    Button::Collinear => (Icon::Collinear, "Align two segments on one line."),
                    Button::Fix => (Icon::Fix, "Lock a point at its current position."),
                    Button::Distance => (Icon::Distance, "Set a length or distance."),
                    Button::Radius => (Icon::Radius, "Set the radius of a circle or arc."),
                    Button::Diameter => (Icon::Diameter, "Set the diameter of a circle or arc."),
                    Button::Angle => (Icon::Angle, "Set the angle between two lines."),
                    Button::Tangent => (Icon::Tangent, "Make two curves meet tangentially."),
                    Button::Symmetric => {
                        (Icon::Symmetric, "Keep two points symmetric about a line.")
                    }
                    Button::Midpoint => (Icon::Midpoint, "Place a point halfway along a line."),
                    Button::PointOnCurve => (Icon::PointOnCurve, "Keep a point on a curve."),
                };
                Command::new(button.label(), icon, help, self.key())
            }
            Delete => Command::new(
                if draft.selected_spline_point().is_some() {
                    "Delete point"
                } else {
                    "Delete"
                },
                Icon::Delete,
                "Remove the selected sketch elements.",
                "Delete",
            ),
            Convert => {
                if let Some(label) = draft.spline_insert_label() {
                    Command::new(
                        label,
                        Icon::Insert,
                        "Insert a point halfway through the span.",
                        "",
                    )
                } else {
                    Command::new(
                        "Construction",
                        Icon::Construction,
                        "Switch selected curves between regular and construction geometry.",
                        self.key(),
                    )
                }
            }
            Undo => Command::new(
                "Undo",
                Icon::Undo,
                "Take back the last sketch edit.",
                "Primary+Z",
            ),
            Redo => Command::new(
                "Redo",
                Icon::Redo,
                "Restore the last sketch edit you undid.",
                "Primary+Shift+Z",
            ),
            Patterns => Command::new(
                "Patterns",
                Icon::Pattern,
                "Repeat points and curves or create a bolt circle.",
                "",
            ),
            Icons => Command::new(
                "Icons",
                Icon::Icons,
                "Show rule icons. Conflicts and redundant rules stay visible.",
                "",
            ),
            Look => Command::new("Look at sketch", Icon::Look, "Face the sketch plane.", ""),
        }
    }

    fn reason(self, draft: &Draft, solver: bool) -> Option<String> {
        match self {
            Pick(t) if t != Tool::Mirror && t.curve_tool() && draft.selected_spline() => {
                Some(format!(
                    "{} cannot use a spline. Clear the selection to edit other curves.",
                    t.label()
                ))
            }
            Pick(Tool::MidLine | Tool::TwoTangents | Tool::ThreeTangents | Tool::TangentArc)
                if !solver =>
            {
                Some("This method needs a sketch solver to keep the rule.".into())
            }
            Pick(Tool::TangentArc)
                if !draft.state.curves.iter().any(|c| {
                    !c.construction
                        && matches!(c.geometry, ferritecad_document::SketchGeometry::Line { .. })
                }) =>
            {
                Some("Draw a line first.".into())
            }
            Pick(Tool::Offset) if !solver => Some("Offset needs a sketch solver.".into()),
            Rule(_) | Reference
                if draft.tool.corner()
                    || matches!(
                        draft.tool,
                        Tool::Project
                            | Tool::Slot
                            | Tool::Polygon
                            | Tool::Text
                            | Tool::Spline
                            | Tool::Mirror
                            | Tool::Offset
                    )
                    || matches!(
                        draft.pending,
                        Some(Pending::Rectangle(_) | Pending::RectangleEdge { .. })
                    ) =>
            {
                Some("Finish placing geometry and choose Select first.".into())
            }
            Reference if !solver && matches!(selected_measurement(draft), Some((_, true))) => {
                Some("Driving dimensions need a sketch solver.".into())
            }
            Rule(button) => button
                .rule(&draft.state.curves, &draft.state.selected, solver)
                .err(),
            Delete if draft.state.selected.is_empty() => {
                Some("Select a curve, point or rule.".into())
            }
            Convert
                if draft.spline_insert_label().is_none()
                    && (draft.tool == Tool::Project
                        || !draft.state.selected.iter().any(|s| s.whole().is_some())) =>
            {
                Some("Choose Select and pick a curve.".into())
            }
            Undo if draft.undo.is_empty() && !matches!(draft.pending, Some(Pending::Spline(_))) => {
                Some("Make a sketch edit first.".into())
            }
            Redo if draft.redo.is_empty() || matches!(draft.pending, Some(Pending::Spline(_))) => {
                Some("Finish the spline and undo a sketch edit first.".into())
            }
            _ => None,
        }
    }
}

fn selected_measurement(draft: &Draft) -> Option<(ferritecad_types::StableEntityId, bool)> {
    let [super::rules::Selection::Constraint(id)] = *draft.state.selected.as_slice() else {
        return None;
    };
    let c = draft.state.constraints.iter().find(|c| c.id == id)?;
    c.rule.measurement()?;
    Some((id, c.rule.is_reference()))
}

pub(super) fn reference(ui: &egui::Ui, draft: &mut Draft, pressed: bool) -> bool {
    use crate::ribbon::keys;
    let key = egui::Id::new(("reference dimension", draft.sketch));
    if pressed {
        if let Some((id, reference)) = selected_measurement(draft) {
            draft.set_reference(id, !reference);
            return true;
        }
        keys::choose(ui.ctx(), key);
        return false;
    }
    let choice = keys::choices(
        ui.ctx(),
        key,
        "Reference dimension",
        ui.is_enabled(),
        |ui| {
            let mut selected = None;
            for button in [
                Button::Distance,
                Button::Radius,
                Button::Diameter,
                Button::Angle,
            ] {
                let answer = button
                    .rule(&draft.state.curves, &draft.state.selected, true)
                    .and_then(|r| r.as_reference().map_err(|e| e.to_string()));
                let response = ui.add_enabled(answer.is_ok(), egui::Button::new(button.label()));
                match answer {
                    Ok(rule) if response.clicked() => selected = Some((rule, button)),
                    Err(why) => {
                        response.on_disabled_hover_text(why);
                    }
                    _ => {}
                }
            }
            selected
        },
    );
    if let Some((rule, button)) = choice {
        draft.add_rule(rule, button);
        return true;
    }
    false
}

/// Leave space for Finish and Cancel. Their eligibility depends on the fields
/// and projection links which are processed later in this same pass.
pub(super) fn commands(
    ui: &mut egui::Ui,
    draft: &Draft,
    icons: bool,
    patterns: bool,
    blocked: Option<&str>,
) -> Option<Action> {
    let solver = ferritecad_eval::solver_available();
    let reason = |a: Action| {
        if let Some(why) = blocked {
            Some(why.to_owned())
        } else if patterns && matches!(a, Rule(_) | Reference) {
            Some("Close Patterns before adding a constraint.".to_owned())
        } else {
            a.reason(draft, solver)
        }
    };
    let actions = || {
        GROUPS.iter().flat_map(|g| g.1).copied().chain([
            Pick(Tool::CenterRectangle),
            Pick(Tool::ThreePointRectangle),
            Pick(Tool::CenterArc),
            Pick(Tool::Ellipse),
            Pick(Tool::Diameter),
            Pick(Tool::ThreeCircle),
            Pick(Tool::TwoTangents),
            Pick(Tool::ThreeTangents),
            Pick(Tool::MidLine),
            Pick(Tool::Axis),
            Pick(Tool::TangentArc),
        ])
    };
    let mut pressed = if let Some(c) = crate::ribbon::keys::take(ui.ctx()) {
        actions().find(|&a| a.command(draft).matches_key(c) && reason(a).is_none())
    } else {
        crate::ribbon::keys::search(ui, actions().map(|a| (a, a.command(draft), reason(a))))
    };
    let saved = |ctx: &egui::Context, a: Action| {
        let key = egui::Id::new(("last sketch method", a.key()));
        ctx.data(|d| d.get_temp::<Tool>(key))
            .filter(|t| variants(a).contains(t))
            .map(Pick)
            .filter(|&item| reason(item).is_none())
            .unwrap_or(a)
    };
    let mut rect = ui.available_rect_before_wrap();
    rect.max.x -= 88.;
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    strip(
        &mut row,
        0,
        GROUPS,
        |a| a.command(draft),
        |ui, a, tile| {
            let reason = reason(a);
            let modes = variants(a);
            let selected = a == Pick(draft.tool)
                || modes.contains(&draft.tool)
                || (a == Icons && icons)
                || (a == Patterns && patterns);
            let method = saved(ui.ctx(), a);
            let r = method.command(draft).button(
                ui,
                tile,
                reason.as_deref(),
                selected,
                (!modes.is_empty()).then_some("Click the arrow or right-click to choose a method."),
            );
            let mut choose = false;
            if !modes.is_empty() {
                // Keep the command's original hit area and shortcut. The
                // arrow also works in a collapsed Draw menu.
                let at = r.rect.right_top() + egui::vec2(-5., 6.);
                let fg = ui.style().interact(&r).fg_stroke.color;
                ui.painter().add(egui::Shape::convex_polygon(
                    vec![
                        at + egui::vec2(-3.5, -2.),
                        at + egui::vec2(3.5, -2.),
                        at + egui::vec2(0., 2.),
                    ],
                    fg,
                    egui::Stroke::NONE,
                ));
                choose = r.secondary_clicked()
                    || (r.clicked()
                        && r.interact_pointer_pos().is_some_and(|p| {
                            p.x >= r.rect.right() - 10. && p.y <= r.rect.top() + 13.
                        }));
            }
            if choose || r.clicked() {
                if choose {
                    crate::ribbon::keys::choose(ui.ctx(), variant_id(draft, a));
                } else {
                    pressed = Some(method);
                }
                if matches!(tile, Tile::Menu) {
                    ui.close();
                }
            }
        },
    );
    for (a, title) in [
        (Pick(Tool::Line), "Line method"),
        (Pick(Tool::Circle), "Circle method"),
        (Pick(Tool::Rectangle), "Rectangle method"),
        (Pick(Tool::ThreePointArc), "Arc method"),
    ] {
        if let Some(selected) = crate::ribbon::keys::choices(
            ui.ctx(),
            variant_id(draft, a),
            title,
            blocked.is_none(),
            |ui| {
                let mut choice = None;
                for &tool in variants(a) {
                    let item = Pick(tool);
                    if item
                        .command(draft)
                        .button(
                            ui,
                            Tile::Menu,
                            reason(item).as_deref(),
                            draft.tool == tool,
                            None,
                        )
                        .clicked()
                    {
                        choice = Some(item);
                    }
                }
                choice
            },
        ) {
            if let Pick(tool) = selected {
                ui.ctx().data_mut(|d| {
                    d.insert_temp(egui::Id::new(("last sketch method", a.key())), tool)
                });
            }
            pressed = Some(selected);
        }
    }
    pressed
}

fn variants(action: Action) -> &'static [Tool] {
    match action {
        Pick(Tool::Line) => &[Tool::Line, Tool::MidLine, Tool::Axis],
        Pick(Tool::Circle) => &[
            Tool::Circle,
            Tool::Diameter,
            Tool::ThreeCircle,
            Tool::TwoTangents,
            Tool::ThreeTangents,
            Tool::Ellipse,
        ],
        Pick(Tool::Rectangle) => &[
            Tool::Rectangle,
            Tool::CenterRectangle,
            Tool::ThreePointRectangle,
        ],
        Pick(Tool::ThreePointArc) => &[Tool::ThreePointArc, Tool::CenterArc, Tool::TangentArc],
        _ => &[],
    }
}

fn variant_id(draft: &Draft, a: Action) -> egui::Id {
    egui::Id::new(("drawing methods", draft.sketch, a.command(draft).name))
}

pub(super) fn completion(
    ui: &mut egui::Ui,
    busy: bool,
    blocked: Option<&str>,
    incomplete: Option<&str>,
) -> (bool, bool) {
    let mut rect = ui.available_rect_before_wrap();
    rect.min.x = rect.max.x - 86.;
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Min)),
    );
    row.spacing_mut().item_spacing.x = 0.;
    let tile = Tile::Strip(43., true);
    let primary = if busy {
        Command::new("Stop", Icon::Stop, "Interrupt the current solve.", "Esc")
    } else {
        Command::new(
            "Finish",
            Icon::Finish,
            "Accept this sketch. For a new sketch, E finishes and opens Extrude, H finishes and opens Hole.",
            "",
        )
    };
    let submit = primary
        .button(
            &mut row,
            tile,
            blocked.or(if busy { None } else { incomplete }),
            false,
            None,
        )
        .clicked();
    let cancel = Command::new(
        "Cancel",
        Icon::Cancel,
        "Discard this sketch draft and return to the previous tab.",
        "",
    )
    .button(&mut row, tile, blocked, false, None)
    .clicked();
    (submit, cancel)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_drawing_tools_and_rules_are_present_once() {
        let actions = GROUPS.iter().flat_map(|g| g.1).copied().collect::<Vec<_>>();
        assert_eq!(actions.iter().filter(|a| matches!(a, Pick(_))).count(), 17);
        assert_eq!(
            variants(Pick(Tool::Rectangle)),
            [
                Tool::Rectangle,
                Tool::CenterRectangle,
                Tool::ThreePointRectangle
            ]
        );
        assert_eq!(
            variants(Pick(Tool::ThreePointArc)),
            [Tool::ThreePointArc, Tool::CenterArc, Tool::TangentArc]
        );
        assert!(actions.contains(&Patterns));
        for button in Button::ALL {
            assert!(actions.contains(&Rule(button)));
        }
        for (i, a) in actions.iter().enumerate() {
            assert!(!actions[..i].contains(a));
        }
    }
}
