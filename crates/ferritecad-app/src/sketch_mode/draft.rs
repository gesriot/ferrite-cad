// SPDX-License-Identifier: MIT
//! Disposable drawing steps and the single ordered transaction they describe.
use super::rules::{Button, Selection};
use ferritecad_document::{
    DatumPlane, EditChange, ObjectPayload, ObjectRecord, Point2, Sketch, SketchConstraint,
    SketchConstraintRule, SketchCurve, SketchGeometry, SketchPointRef, SketchPointSelector,
};
use ferritecad_kernel::SketchPlane;
use ferritecad_types::{ObjectId, Point3, StableEntityId, Transform, Vec3};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BasePlane {
    Xy,
    Xz,
    Yz,
}

impl BasePlane {
    pub(crate) const ALL: [Self; 3] = [Self::Xy, Self::Xz, Self::Yz];
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Xy => "XY",
            Self::Xz => "XZ",
            Self::Yz => "YZ",
        }
    }
    pub(crate) fn action(self) -> &'static str {
        self.action_in(ferritecad_ui::Language::English)
    }
    pub(crate) fn action_in(self, lang: ferritecad_ui::Language) -> &'static str {
        match self {
            Self::Xy => crate::language::tr!(lang, "Sketch on XY"),
            Self::Xz => crate::language::tr!(lang, "Sketch on XZ"),
            Self::Yz => crate::language::tr!(lang, "Sketch on YZ"),
        }
    }
    fn axes(self) -> (Vec3, Vec3) {
        match self {
            Self::Xy => (Vec3::X, Vec3::Y),
            Self::Xz => (Vec3::X, Vec3::Z),
            Self::Yz => (Vec3::Y, Vec3::Z),
        }
    }
    fn placement(self) -> Transform {
        let (x, y) = self.axes();
        let normal = x.cross(y).expect("orthogonal axes");
        Transform::from_rows([
            [x.x, y.x, normal.x, 0.],
            [x.y, y.y, normal.y, 0.],
            [x.z, y.z, normal.z, 0.],
        ])
        .expect("standard frame is rigid")
    }

    pub(super) fn find(self, objects: &[ObjectRecord], choices: &[Plane]) -> Option<ObjectId> {
        self.stored(objects).or_else(|| {
            choices
                .iter()
                .find(|p| p.addition.is_some() && p.name == self.name())
                .map(|p| p.id)
        })
    }

    fn stored(self, objects: &[ObjectRecord]) -> Option<ObjectId> {
        let placement = self.placement();
        objects
            .iter()
            .find(|o| {
                matches!(&o.payload, ObjectPayload::DatumPlane(DatumPlane::Fixed { placement: saved }) if *saved == placement)
            })
            .map(|o| o.id)
    }
}

#[derive(Debug, Clone)]
pub(super) struct Plane {
    pub id: ObjectId,
    pub name: String,
    pub frame: Option<SketchPlane>,
    pub addition: Option<DatumPlane>,
}

pub(super) fn planes(objects: &[ObjectRecord], built: &[(ObjectId, SketchPlane)]) -> Vec<Plane> {
    let labels = ferritecad_document::ObjectLabels::new(objects);
    let mut choices: Vec<_> = objects
        .iter()
        .filter(|o| matches!(o.payload, ObjectPayload::DatumPlane(_)))
        .map(|o| Plane {
            id: o.id,
            name: labels.get(o.id).to_owned(),
            frame: built.iter().find(|(id, _)| *id == o.id).map(|(_, p)| *p),
            addition: None,
        })
        .collect();
    for base in BasePlane::ALL {
        let name = base.name();
        let (x, y) = base.axes();
        let normal = x.cross(y).expect("standard axes are finite");
        let placement = base.placement();
        if base.stored(objects).is_some() {
            continue;
        }
        choices.push(Plane {
            id: ObjectId::new(),
            name: name.into(),
            addition: Some(DatumPlane::Fixed { placement }),
            frame: Some(
                SketchPlane::new(Point3::ORIGIN, x, normal)
                    .expect("standard plane axes are orthogonal"),
            ),
        });
    }
    choices
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Tool {
    #[default]
    Select,
    Project,
    Line,
    MidLine,
    Axis,
    TangentArc,
    Ellipse,
    Diameter,
    ThreeCircle,
    TwoTangents,
    ThreeTangents,
    Circle,
    Point,
    Text,
    Rectangle,
    CenterRectangle,
    ThreePointRectangle,
    Slot,
    Polygon,
    ThreePointArc,
    CenterArc,
    Spline,
    Trim,
    Extend,
    Offset,
    Fillet,
    Chamfer,
    Mirror,
}

impl Tool {
    pub fn tangent_circle(self) -> bool {
        matches!(self, Self::TwoTangents | Self::ThreeTangents)
    }
    pub fn is_rectangle(self) -> bool {
        matches!(
            self,
            Self::Rectangle | Self::CenterRectangle | Self::ThreePointRectangle
        )
    }

    pub fn corner(self) -> bool {
        matches!(self, Self::Fillet | Self::Chamfer)
    }
    pub fn curve_tool(self) -> bool {
        self.corner()
            || matches!(
                self,
                Self::Trim | Self::Extend | Self::Offset | Self::Mirror
            )
    }

    pub fn text(self) -> ferritecad_ui::Text {
        use crate::language::text;
        match self {
            Self::Select => text!("Select"),
            Self::Project => text!("Project"),
            Self::Line => text!("Line"),
            Self::MidLine => text!("Midpoint line"),
            Self::Axis => text!("Centerline"),
            Self::TangentArc => text!("Tangent arc"),
            Self::Ellipse => text!("Ellipse"),
            Self::Diameter => text!("2-point circle"),
            Self::ThreeCircle => text!("3-point circle"),
            Self::TwoTangents => text!("2 tangents"),
            Self::ThreeTangents => text!("3 tangents"),
            Self::Circle => text!("Circle"),
            Self::Point => text!("Point"),
            Self::Text => text!("Text"),
            Self::Rectangle => text!("Rectangle"),
            Self::CenterRectangle => text!("Center rectangle"),
            Self::ThreePointRectangle => text!("3-point rectangle"),
            Self::Slot => text!("Slot"),
            Self::Polygon => text!("Polygon"),
            Self::ThreePointArc => text!("3-point arc"),
            Self::CenterArc => text!("Center arc"),
            Self::Spline => text!("Spline"),
            Self::Trim => text!("Trim"),
            Self::Extend => text!("Extend"),
            Self::Offset => text!("Offset"),
            Self::Fillet => text!("Fillet"),
            Self::Chamfer => text!("Chamfer"),
            Self::Mirror => text!("Mirror"),
        }
    }

    pub fn label(self) -> &'static str {
        self.text().en
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct PolylineSides {
    pub(super) first: StableEntityId,
    pub(super) last: StableEntityId,
}

fn polyline_joints(
    sides: Option<PolylineSides>,
    new_side: StableEntityId,
    closing: bool,
) -> Vec<SketchConstraint> {
    let Some(sides) = sides.filter(|_| ferritecad_eval::solver_available()) else {
        return Vec::new();
    };
    let joint = |from, to| SketchConstraint {
        id: StableEntityId::new(),
        rule: SketchConstraintRule::Coincident {
            a: SketchPointRef::new(from, SketchPointSelector::End),
            b: SketchPointRef::new(to, SketchPointSelector::Start),
        },
    };
    let mut joints = vec![joint(sides.last, new_side)];
    if closing {
        joints.push(joint(new_side, sides.first));
    }
    joints
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Pending {
    Picks(Vec<Point2>),
    Contacts(Vec<(StableEntityId, Point2)>),
    Spline(Vec<Point2>),
    Line {
        first: Point2,
        last: Point2,
        sides: Option<PolylineSides>,
    },
    Circle(Point2),
    Rectangle(Point2),
    RectangleEdge {
        first: Point2,
        end: Point2,
    },
    Profile(Point2),
    Arc {
        first: Point2,
        second: Option<Point2>,
    },
}

#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct State {
    pub lengths: BTreeMap<String, (ObjectId, ferritecad_document::Expression)>,
    pub curves: Vec<SketchCurve>,
    pub constraints: Vec<SketchConstraint>,
    pub selected: Vec<Selection>,
    // Coordinates to seed the next solve, including points released by a cut.
    pub cut: Option<std::sync::Arc<Sketch>>,
    pub diameters: BTreeSet<StableEntityId>,
    pub report: Option<ferritecad_eval::SketchSolveReport>,
    // A conflict present on opening belongs to the undoable drawing.
    pub conflict: Option<super::issues::Diagnosis>,
}

#[derive(Debug)]
pub(super) struct Draft {
    pub(super) background: super::background::Background,
    pub(super) exact_drag: bool,
    pub(super) worker_cancel: Option<ferritecad_kernel::CancelToken>,
    pub units: ferritecad_document::SketchUnits,
    pub inputs: crate::quantity::Inputs,
    pub sketch: ObjectId,
    pub name: String,
    pub(super) initial_name: String,
    pub message: String,
    pub parameter_names: BTreeSet<String>,
    pub rejected: Option<super::issues::Diagnosis>,
    pub proposals: Vec<SketchConstraint>,
    pub preview_selected: Option<StableEntityId>,
    pub original: Option<Sketch>,
    /// Construction flags and geometry shown when this draft opened.
    pub(super) opened_curves: BTreeMap<StableEntityId, (bool, SketchGeometry)>,
    pub planes: Vec<Plane>,
    pub plane: usize,
    pub(super) initial_plane: usize,
    pub offset: super::support::Offset,
    pub(super) initial_offset_text: String,
    pub state: State,
    pub undo: Vec<State>,
    pub redo: Vec<State>,
    pub tool: Tool,
    pub construction: bool,
    pub pending: Option<Pending>,
    pub pin_first: bool,
}

impl Draft {
    pub fn labels(&self) -> ferritecad_document::SketchLabels {
        ferritecad_document::SketchLabels::from_parts(
            &self.state.curves,
            &self.state.constraints,
            self.units,
        )
    }

    pub fn new(name: String, planes: Vec<Plane>, chosen: Option<ObjectId>) -> Self {
        let plane = chosen
            .and_then(|id| planes.iter().position(|p| p.id == id))
            .unwrap_or(0);
        Self {
            background: Default::default(),
            exact_drag: false,
            worker_cancel: None,
            units: Default::default(),
            inputs: Default::default(),
            sketch: ObjectId::new(),
            initial_name: name.clone(),
            name,
            message: String::new(),
            parameter_names: BTreeSet::new(),
            rejected: None,
            proposals: Vec::new(),
            preview_selected: None,
            original: None,
            opened_curves: BTreeMap::new(),
            planes,
            initial_plane: plane,
            plane,
            offset: Default::default(),
            initial_offset_text: "0".into(),
            state: State::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            tool: Tool::Select,
            construction: false,
            pending: None,
            pin_first: false,
        }
    }

    pub fn begin_step(&mut self) {
        self.clear_message();
        self.undo.push(self.state.clone());
        self.redo.clear();
    }

    pub fn history(&mut self, undo: bool) {
        if self.interrupt() {
            return;
        }
        if matches!(self.pending, Some(Pending::Spline(_))) {
            if undo {
                self.back_point();
            }
            return;
        }
        let (from, to) = if undo {
            (&mut self.undo, &mut self.redo)
        } else {
            (&mut self.redo, &mut self.undo)
        };
        if let Some(state) = from.pop() {
            to.push(std::mem::replace(&mut self.state, state));
            self.pending = None;
            self.clear_message();
        }
    }

    pub fn escape(&mut self) {
        if self.interrupt() {
            return;
        }
        if self.pending.take().is_none() {
            self.tool = Tool::Select;
        }
    }

    pub(super) fn add(&mut self, geometry: SketchGeometry) {
        self.add_sized(geometry, None);
    }

    pub(super) fn add_sized(
        &mut self,
        geometry: SketchGeometry,
        radius: Option<ferritecad_document::Expression>,
    ) {
        let mut next = self.state.clone();
        let id = StableEntityId::new();
        next.curves.push(SketchCurve {
            projection: None,
            id,
            construction: self.construction,
            geometry,
        });
        let solve = radius.is_some() && ferritecad_eval::solver_available();
        if let Some(radius) = radius.filter(|_| solve) {
            next.constraints
                .push(super::shapes::constraint(SketchConstraintRule::Radius {
                    curve: id,
                    radius,
                }));
        }
        self.placed(next, solve);
    }

    pub fn click(&mut self, point: Point2) {
        if self.defer(
            self.state.curves.len() + 1,
            self.state.constraints.len() + 2,
        ) && matches!(self.tool, Tool::Line | Tool::TangentArc)
            && matches!(self.pending, Some(Pending::Line { .. }))
        {
            self.edit_later(move |draft| draft.click(point));
            return;
        }
        match self.tool {
            Tool::Select
            | Tool::Text
            | Tool::Project
            | Tool::Trim
            | Tool::Extend
            | Tool::Offset
            | Tool::Mirror
            | Tool::Fillet
            | Tool::Slot
            | Tool::Polygon
            | Tool::Chamfer => {}
            Tool::TwoTangents | Tool::ThreeTangents => self.contact(None, point),
            Tool::TangentArc => self.tangent_click(point),
            Tool::MidLine | Tool::Axis | Tool::Ellipse | Tool::Diameter | Tool::ThreeCircle => {
                self.method_click(point)
            }
            Tool::Spline => self.spline_click(point),
            Tool::Point => self.add(SketchGeometry::Point { at: point }),
            Tool::Line => self.line(point, None),
            Tool::Circle => match self.pending.take() {
                Some(Pending::Circle(center)) => {
                    let radius = (point.x - center.x).hypot(point.y - center.y);
                    if radius > 0.0 {
                        self.add(SketchGeometry::Circle { center, radius });
                    }
                }
                _ => self.pending = Some(Pending::Circle(point)),
            },
            Tool::Rectangle | Tool::CenterRectangle | Tool::ThreePointRectangle => {
                self.rectangle_click(point);
            }
            Tool::ThreePointArc | Tool::CenterArc => self.arc_click(point),
        }
    }

    pub(super) fn line(&mut self, point: Point2, length: Option<ferritecad_document::Expression>) {
        match self.pending {
            Some(Pending::Line { first, last, sides }) => {
                if point == last {
                    self.pending = None;
                    return;
                }
                let id = StableEntityId::new();
                let closing = point == first;
                let mut next = self.state.clone();
                next.curves.push(SketchCurve {
                    projection: None,
                    id,
                    construction: self.construction,
                    geometry: SketchGeometry::Line {
                        start: last,
                        end: point,
                    },
                });
                next.constraints.extend(polyline_joints(sides, id, closing));
                let solve = ferritecad_eval::solver_available();
                if let Some(distance) = length.filter(|_| solve) {
                    next.constraints.push(super::shapes::constraint(
                        SketchConstraintRule::Distance {
                            a: SketchPointRef::new(id, SketchPointSelector::Start),
                            b: SketchPointRef::new(id, SketchPointSelector::End),
                            distance,
                        },
                    ));
                }
                if self.placed(next, solve) && !closing {
                    self.pending = Some(Pending::Line {
                        first,
                        last: point,
                        sides: Some(PolylineSides {
                            first: sides.map_or(id, |s| s.first),
                            last: id,
                        }),
                    });
                }
            }
            _ => {
                self.pending = Some(Pending::Line {
                    first: point,
                    last: point,
                    sides: None,
                });
            }
        }
    }

    pub fn select(&mut self, item: Option<Selection>, shift: bool) {
        self.preview_selected = match item {
            Some(Selection::Constraint(id)) if self.is_proposal(id) => Some(id),
            _ => None,
        };
        if self.preview_selected.is_some() {
            self.state.selected.clear();
            return;
        }
        if !shift || item.is_none() {
            self.state.selected.clear();
        }
        if let Some(item) = item {
            if let Some(index) = self.state.selected.iter().position(|s| *s == item) {
                self.state.selected.remove(index);
            } else {
                self.state.selected.push(item);
            }
        }
    }

    pub fn delete(&mut self) {
        if self.selected_spline_point().is_some() {
            self.edit_spline_point(false);
            return;
        }
        let selected = &self.state.selected;
        let mut next = self.state.clone();
        next.curves
            .retain(|c| !selected.iter().any(|s| s.whole() == Some(c.id)));
        next.constraints.retain(|c| {
            !selected.contains(&Selection::Constraint(c.id))
                && c.rule
                    .curves()
                    .into_iter()
                    .chain(c.rule.points().into_iter().map(|p| p.curve))
                    .all(|id| next.curves.iter().any(|c| c.id == id))
        });
        if next.curves.len() == self.state.curves.len()
            && next.constraints.len() == self.state.constraints.len()
        {
            return;
        }
        next.diameters
            .retain(|id| next.constraints.iter().any(|c| c.id == *id));
        let solve = next.constraints.len() != self.state.constraints.len()
            && ferritecad_eval::solver_available();
        next.selected.clear();
        self.accept(next, solve);
    }

    pub fn toggle(&mut self) {
        let selected: Vec<_> = self
            .state
            .selected
            .iter()
            .filter_map(|s| s.whole())
            .collect();
        if selected.is_empty() {
            return;
        }
        let flag = !self
            .state
            .curves
            .iter()
            .filter(|c| selected.contains(&c.id))
            .all(|c| c.construction);
        self.begin_step();
        for c in &mut self.state.curves {
            if selected.contains(&c.id) {
                c.construction = flag;
            }
        }
    }

    pub fn add_rule(&mut self, rule: ferritecad_document::SketchConstraintRule, button: Button) {
        if self.defer(self.state.curves.len(), self.state.constraints.len() + 1) {
            self.edit_later(move |draft| draft.add_rule(rule, button));
            return;
        }
        let mut next = self.state.clone();
        let id = StableEntityId::new();
        // A tangent joint already enforces coincidence. Replace the snap in the
        // same undo step, including when it was saved before this edit.
        if let SketchConstraintRule::Tangent(
            ferritecad_document::SketchTangency::Ends { a, b }
            | ferritecad_document::SketchTangency::SplineEnd {
                spline: a,
                neighbour: b,
            },
        ) = rule
        {
            next.constraints.retain(|c| {
                !matches!(c.rule,
                SketchConstraintRule::Coincident { a: p, b: q }
                    if (p == a && q == b) || (p == b && q == a))
            });
        }
        // Two segments can already be parallel through other rules (e.g.
        // two horizontals). Only add Parallel if it removes a freedom.
        if matches!(rule, SketchConstraintRule::PointLineDistance { .. })
            && matches!(
                next.selected.as_slice(),
                [Selection::Curve(_), Selection::Curve(_)]
            )
            && let Ok(parallel) = Button::Parallel.rule(&next.curves, &next.selected, true)
        {
            let pair = SketchConstraint {
                id: StableEntityId::new(),
                rule: parallel,
            };
            if let Some(before) = &next.report {
                let mut probe = Sketch {
                    plane: self.planes[self.plane].id,
                    curves: next.curves.clone(),
                    constraints: next.constraints.clone(),
                };
                probe.constraints.push(pair.clone());
                match self.solve(&probe) {
                    Ok(Some((_, after)))
                        if after.degrees_of_freedom() < before.degrees_of_freedom() =>
                    {
                        next.constraints.push(pair)
                    }
                    Err(error) => {
                        self.refused(error);
                        return;
                    }
                    _ => {}
                }
            } else {
                next.constraints.push(pair);
            }
        }
        let driving = !rule.is_reference();
        next.constraints.push(SketchConstraint { id, rule });
        if button == Button::Diameter {
            next.diameters.insert(id);
        }
        next.selected = vec![Selection::Constraint(id)];
        self.accept(next, driving);
    }

    pub(super) fn set_reference(&mut self, id: StableEntityId, reference: bool) {
        if self.defer(self.state.curves.len(), self.state.constraints.len()) {
            self.edit_later(move |draft| draft.set_reference(id, reference));
            return;
        }
        let mut next = self.state.clone();
        let Some(c) = next.constraints.iter_mut().find(|c| c.id == id) else {
            return;
        };
        match c.rule.convert(reference, &next.curves) {
            Ok(rule) => c.rule = rule,
            Err(e) => {
                self.refused(e);
                return;
            }
        }
        next.selected = vec![Selection::Constraint(id)];
        self.accept(next, true);
    }

    pub fn set_value(&mut self, id: StableEntityId, value: &str) {
        self.interrupt();
        self.clear_message();
        let mut next = self.state.clone();
        let Some(c) = next.constraints.iter_mut().find(|c| c.id == id) else {
            return;
        };
        let Some((_, expr)) = dimension(c) else {
            return;
        };
        let diameter = next.diameters.contains(&id);
        if super::rules::text(expr, self.units, diameter, &c.rule) == value.trim() {
            self.clear_message();
            return;
        }
        if let Err(e) = super::rules::set_in(&mut c.rule, value, diameter, &self.inputs) {
            self.message = e.to_string();
            return;
        }
        // Restore the exact saved spelling when the value is returned to its starting value.
        if let Some(old) = self
            .original
            .iter()
            .flat_map(|s| &s.constraints)
            .find(|k| k.id == id)
            && dimension(old).is_some_and(|(_, v)| v.numeric_form_refusal().is_none())
            && dimension(c).is_some_and(|(_, v)| v.numeric_form_refusal().is_none())
            && dimension(old).map(|(_, v)| v.value()) == dimension(c).map(|(_, v)| v.value())
        {
            c.rule = old.rule.clone();
        }
        if next.constraints != self.state.constraints {
            self.accept(next, true);
        } else {
            self.clear_message();
        }
    }

    pub(super) fn solve(
        &self,
        sketch: &Sketch,
    ) -> Result<Option<(Sketch, ferritecad_eval::SketchSolveReport)>, ferritecad_types::CadError>
    {
        if let Some(token) = &self.worker_cancel {
            ferritecad_eval::solve_sketch_cancellable(
                sketch,
                self.sketch,
                Default::default(),
                self.units,
                token,
            )
            .map_err(|e| ferritecad_eval::SketchConflict::in_sketch(e, &self.name))
        } else {
            solve_drawing(sketch, self.sketch, &self.name, self.units)
        }
    }

    pub(super) fn accept(&mut self, mut next: State, solve: bool) -> bool {
        if solve && self.defer(next.curves.len(), next.constraints.len()) {
            self.edit_later(move |draft| {
                draft.accept(next, true);
            });
            return true;
        }
        if solve {
            let sketch = Sketch {
                plane: self.planes[self.plane].id,
                curves: std::mem::take(&mut next.curves),
                constraints: std::mem::take(&mut next.constraints),
            };
            match self.solve(&sketch) {
                Ok(answer) => {
                    let (drawing, report) = match answer {
                        Some((solved, report)) => (solved, Some(report)),
                        None => (sketch, None),
                    };
                    next.curves = drawing.curves;
                    next.constraints = drawing.constraints;
                    next.report = report;
                    next.conflict = None;
                }
                Err(msg) => {
                    self.refused(msg);
                    return false;
                }
            }
        }
        if let Err(error) = super::spline::check(&next.curves, &next.constraints) {
            self.refused(error);
            return false;
        }
        self.undo.push(std::mem::replace(&mut self.state, next));
        self.redo.clear();
        self.clear_message();
        self.pending = None;
        true
    }

    pub fn constraint_counts(&self) -> (usize, usize, usize) {
        let original = self
            .original
            .as_ref()
            .map_or(&[][..], |s| s.constraints.as_slice());
        let current = &self.state.constraints;
        let added = current
            .iter()
            .filter(|c| !original.iter().any(|s| s.id == c.id))
            .count();
        let removed = original
            .iter()
            .filter(|c| !current.iter().any(|s| s.id == c.id))
            .count();
        let changed = current
            .iter()
            .filter(|c| original.iter().any(|s| s.id == c.id && *s != **c))
            .count();
        (added, removed, changed)
    }

    pub fn removed_constraints(&self) -> Vec<StableEntityId> {
        self.original
            .iter()
            .flat_map(|s| &s.constraints)
            .filter(|c| {
                c.rule
                    .curves()
                    .into_iter()
                    .chain(c.rule.points().into_iter().map(|p| p.curve))
                    .any(|id| !self.state.curves.iter().any(|curve| curve.id == id))
            })
            .map(|c| c.id)
            .collect()
    }

    /// Assemble the request only after verifying its rebuilt geometry.
    pub fn changes(&self) -> Result<Vec<EditChange>, String> {
        self.changes_with(|s| {
            self.solve(s)
                .map(|r| r.map(|(solved, _)| solved))
                .map_err(|e| e.to_string())
        })
    }

    pub fn changes_with(
        &self,
        solve: impl FnMut(&Sketch) -> Result<Option<Sketch>, String>,
    ) -> Result<Vec<EditChange>, String> {
        let sketch = self.sketch;
        let mut changes = Vec::new();
        for (name, (object, distance)) in &self.state.lengths {
            if self
                .state
                .constraints
                .iter()
                .filter_map(dimension)
                .any(|(_, e)| e.references_parameter(name))
            {
                changes.push(EditChange::AddParameter {
                    object: *object,
                    name: name.clone(),
                    dimension: ferritecad_types::Dimension::Length,
                    expression: distance.source.clone(),
                });
            }
        }
        let drawing = Sketch {
            plane: match &self.original {
                Some(stored) => stored.plane,
                None => self.add_plane(&mut changes)?,
            },
            curves: self.state.curves.clone(),
            constraints: self.state.constraints.clone(),
        };
        // Only a cut can change curve kinds or transfer surviving constraints.
        // Resolve its stored coordinates before assembling the usual request.
        let (drawing, geometry) = if self.state.cut.is_some() {
            let saved = self.stored_drawing(&drawing, solve)?;
            if let Some(original) = &self.original {
                changes.extend(super::curve_tools::changes(sketch, original, &saved));
                return Ok(changes);
            }
            (saved, Vec::new())
        } else {
            let geometry = super::prediction::geometry_changes(
                sketch,
                self.original.as_ref(),
                &drawing,
                solve,
            )?;
            (drawing, geometry)
        };
        let Some(original) = &self.original else {
            // A projection is a separate named pick in an edit request.
            // Keep drawing order, then install rules once every ID exists.
            if drawing.has_projections() {
                changes.push(EditChange::AddSketch {
                    object: sketch,
                    name: Some(self.name.clone()),
                    sketch: Sketch {
                        plane: drawing.plane,
                        curves: Vec::new(),
                        constraints: Vec::new(),
                    },
                });
                changes.extend(
                    drawing
                        .curves
                        .into_iter()
                        .map(|curve| EditChange::AddCurve { sketch, curve }),
                );
                changes.extend(
                    drawing
                        .constraints
                        .into_iter()
                        .map(|constraint| EditChange::AddConstraint { sketch, constraint }),
                );
                return Ok(changes);
            }
            changes.push(EditChange::AddSketch {
                object: sketch,
                name: Some(self.name.clone()),
                sketch: drawing,
            });
            return Ok(changes);
        };
        changes.extend(
            original
                .constraints
                .iter()
                .filter(|c| {
                    !drawing
                        .constraints
                        .iter()
                        .any(|k| k.id == c.id && k.rule.is_reference() == c.rule.is_reference())
                })
                .map(|c| EditChange::RemoveConstraint {
                    sketch,
                    constraint: c.id,
                }),
        );
        for curve in &original.curves {
            if !self.state.curves.iter().any(|c| c.id == curve.id) {
                changes.push(EditChange::RemoveCurve {
                    sketch,
                    curve: curve.id,
                });
            }
        }
        for curve in &self.state.curves {
            if !original.curves.iter().any(|c| c.id == curve.id) {
                changes.push(EditChange::AddCurve {
                    sketch,
                    curve: curve.clone(),
                });
            }
        }
        for curve in &self.state.curves {
            if let Some(prior) = original.curves.iter().find(|c| c.id == curve.id) {
                changes.extend(super::projections::change(sketch, prior, curve));
            }
        }
        changes.extend(geometry);
        for curve in &self.state.curves {
            if original
                .curves
                .iter()
                .any(|c| c.id == curve.id && c.construction != curve.construction)
            {
                changes.push(EditChange::SetConstruction {
                    sketch,
                    curve: curve.id,
                    construction: curve.construction,
                });
            }
        }
        for c in &drawing.constraints {
            if !original
                .constraints
                .iter()
                .any(|old| old.id == c.id && old.rule.is_reference() == c.rule.is_reference())
            {
                changes.push(EditChange::AddConstraint {
                    sketch,
                    constraint: c.clone(),
                });
            }
        }
        for c in &drawing.constraints {
            if let Some(old) = original.constraints.iter().find(|old| old.id == c.id)
                && let Some((slot, expr)) = dimension(c)
                && let Some((_, prior)) = dimension(old)
                && prior != expr
            {
                changes.push(crate::quantity::change(sketch, slot, prior, expr.clone()));
            }
        }
        Ok(changes)
    }

    pub(super) fn open_curves(&mut self, curves: Vec<SketchCurve>) {
        self.opened_curves = curves
            .iter()
            .map(|c| (c.id, (c.construction, c.geometry.clone())))
            .collect();
        self.state.curves = curves;
    }

    pub fn counts(&self) -> (usize, usize, usize) {
        let mut added = 0;
        let mut changed = 0;
        for curve in &self.state.curves {
            if let Some((construction, geometry)) = self.opened_curves.get(&curve.id) {
                if curve.construction != *construction
                    || self
                        .original
                        .as_ref()
                        .and_then(|o| o.curves.iter().find(|c| c.id == curve.id))
                        .is_some_and(|c| c.projection != curve.projection)
                    || !super::prediction::agrees(geometry, &curve.geometry)
                {
                    changed += 1;
                }
            } else {
                added += 1;
            }
        }
        let retained = self.state.curves.len() - added;
        (added, self.opened_curves.len() - retained, changed)
    }
}

pub(super) fn dimension(
    c: &SketchConstraint,
) -> Option<(
    ferritecad_document::ExpressionSlot,
    &ferritecad_document::Expression,
)> {
    use ferritecad_document::{ExpressionSlot as S, SketchConstraintRule as R};
    let constraint = c.id;
    match &c.rule {
        R::RadiusDifference { distance, .. }
        | R::Distance { distance, .. }
        | R::PointLineDistance { distance, .. } => Some((S::Distance { constraint }, distance)),
        R::Radius { radius, .. } => Some((S::Radius { constraint }, radius)),
        R::DirectedAngle { angle, .. } => Some((S::DirectedAngle { constraint }, angle)),
        _ => None,
    }
}

pub(super) fn solve_drawing(
    sketch: &Sketch,
    id: ObjectId,
    name: &str,
    units: ferritecad_document::SketchUnits,
) -> Result<Option<(Sketch, ferritecad_eval::SketchSolveReport)>, ferritecad_types::CadError> {
    #[cfg(test)]
    if sketch.has_driving_constraints() {
        SOLVES.with(|n| n.set(n.get() + 1));
    }
    ferritecad_eval::solve_sketch_with_units(sketch, id, units)
        .map_err(|e| ferritecad_eval::SketchConflict::in_sketch(e, name))
}

#[cfg(test)]
thread_local! {
    pub(super) static SOLVES: std::cell::Cell<usize> = const {std::cell::Cell::new(0)};
}
