// SPDX-License-Identifier: MIT
//! Pick, resize and pin solved geometry. Build the corresponding CLI edit from the saved sketch.
use super::constraint_widgets::click_label;
use super::curve_edits::{move_point, stored};
use super::polygon_rules::{add, ends, geometry_for_display, solve};
use super::saved_polygons::dimension_id;
use super::widgets::Ui;
use super::window::{click, enter, finish, open, version};
use super::*;
use crate::sessions::tests::tabs::{Drawn, Window};
use ferritecad_document::{Expression, ExpressionSlot, SketchConstraintRule as Rule};
use ferritecad_ui::ModelEdit;
use std::path::Path;

fn opened(path: &Path, id: ObjectId, shown: &Sketch) -> (Window, Ui) {
    let mut w = open(path, Drawn::Native);
    enter(&mut w, id, ModelEdit::Sketch);
    let draft = w.creates.sketch.viewport.draft.as_ref().expect("open");
    assert_eq!(draft.state.curves, shown.curves);
    let ui = Ui::new(&mut w);
    (w, ui)
}

fn set_dimension(
    w: &mut Window,
    ui: &mut Ui,
    id: ObjectId,
    peer: &mut Sketch,
    old: f64,
    new: f64,
) -> EditChange {
    let constraint = dimension_id(peer, old);
    click_label(w, ui, constraint);
    ui.replace_dimension_text(w, &new.to_string());
    ui.press(w, "Set", false);
    let rule = peer
        .constraints
        .iter_mut()
        .find(|c| c.id == constraint)
        .expect("dimension");
    let (expr, slot) = match &mut rule.rule {
        Rule::Distance { distance, .. } => (distance, ExpressionSlot::Distance { constraint }),
        Rule::Radius { radius, .. } => (radius, ExpressionSlot::Radius { constraint }),
        _ => panic!("expected length or radius"),
    };
    *expr = Expression::constant(new).expect("new value");
    solve(id, peer);
    EditChange::constant(id, slot, new).expect("set dimension")
}

fn drag_and_fix(
    w: &mut Window,
    ui: &mut Ui,
    id: ObjectId,
    peer: &mut Sketch,
    handle: SketchPointRef,
    from: Point2,
    target: Point2,
) {
    move_point(&mut w.creates.sketch, from, target);
    *peer = ferritecad_eval::SketchDrag::begin(peer.clone(), id, handle)
        .expect("capture peer")
        .move_to(target)
        .expect("drag peer");
    let d = w
        .creates
        .sketch
        .viewport
        .draft
        .as_ref()
        .expect("dragged draft");
    assert_eq!(d.state.curves, peer.curves);
    let curve = peer
        .curves
        .iter()
        .find(|c| c.id == handle.curve)
        .expect("handle owner");
    let at = match (&curve.geometry, handle.at) {
        (SketchGeometry::Circle { center, .. }, SketchPointSelector::Center) => *center,
        (SketchGeometry::Line { end, .. }, SketchPointSelector::End) => *end,
        _ => panic!("unexpected handle"),
    };
    assert!(
        (at.x - target.x).abs() < 1e-6 && (at.y - target.y).abs() < 1e-6,
        "{at:?}"
    );
    ui.paint(
        &mut w.creates.sketch.viewport,
        w.input.camera(),
        w.input.region(),
    );
    click(w, at, false);
    assert_eq!(
        w.creates
            .sketch
            .viewport
            .draft
            .as_ref()
            .expect("picked")
            .state
            .selected,
        [Selection::Point(handle)]
    );
    let rule = Rule::Fixed {
        point: handle,
        x: Expression::constant(at.x).expect("pin X"),
        y: Expression::constant(at.y).expect("pin Y"),
    };
    add(w, ui, id, peer, "Fix", rule);
}

/// Give an unconstrained cylinder a radius and a fixed centre using the visible handles.
pub(crate) fn constrain_circle(
    path: &Path,
    source: &crate::sketch_facts::Source,
    id: ObjectId,
) -> (crate::sketch::Editor, EditRequest, Vec<EditChange>) {
    let (sketch, mut peer) = stored(path);
    assert_eq!(id, sketch);
    assert!(peer.constraints.is_empty());
    let [curve] = peer.curves.as_slice() else {
        panic!("one circle")
    };
    let circle = curve.id;
    let SketchGeometry::Circle { center, radius } = curve.geometry else {
        panic!("circle")
    };
    let (mut w, mut ui) = opened(path, id, &peer);
    assert_eq!(version(&w), source.version);
    click(&mut w, point(center.x + radius, center.y), false);
    add(
        &mut w,
        &mut ui,
        id,
        &mut peer,
        "Radius",
        Rule::Radius {
            curve: circle,
            radius: Expression::constant(radius).expect("measured radius"),
        },
    );
    set_dimension(&mut w, &mut ui, id, &mut peer, radius, 6.75);
    drag_and_fix(
        &mut w,
        &mut ui,
        id,
        &mut peer,
        SketchPointRef::new(circle, SketchPointSelector::Center),
        center,
        point(-3.5, 4.3),
    );
    let mut prediction = stored(path).1;
    prediction.constraints.clone_from(&peer.constraints);
    assert_eq!(solve(id, &mut prediction), 0);
    assert_eq!(prediction.curves, peer.curves);
    let changes: Vec<_> = peer
        .constraints
        .into_iter()
        .map(|constraint| EditChange::AddConstraint {
            sketch: id,
            constraint,
        })
        .collect();
    let request = finish(&mut w, &mut ui);
    assert_eq!(request.changes, changes);
    (w.creates.sketch, request, changes)
}

pub(crate) fn pin_circle(
    path: &Path,
    source: &crate::sketch_facts::Source,
    id: ObjectId,
) -> (crate::sketch::Editor, EditRequest, Vec<EditChange>) {
    let (sketch, saved) = stored(path);
    assert_eq!(sketch, id);
    let mut peer = saved.clone();
    assert_eq!(solve(id, &mut peer), 0);
    assert_eq!(
        saved.curves[0].geometry,
        SketchGeometry::Circle {
            center: point(4.5, 0.),
            radius: 1.2
        }
    );
    assert_eq!(
        peer.curves[0].geometry,
        SketchGeometry::Circle {
            center: point(0., 0.),
            radius: 10.
        }
    );
    let (mut w, mut ui) = opened(path, id, &peer);
    assert_eq!(version(&w), source.version);
    for at in [point(5.7, 0.), point(4.5, 0.)] {
        click(&mut w, at, false);
        assert!(
            w.creates
                .sketch
                .viewport
                .draft
                .as_ref()
                .expect("draft")
                .state
                .selected
                .is_empty()
        );
    }
    let circle = saved.curves[0].id;
    click(&mut w, point(10., 0.), false);
    assert_eq!(
        w.creates
            .sketch
            .viewport
            .draft
            .as_ref()
            .expect("draft")
            .state
            .selected,
        [Selection::Curve(circle)]
    );
    let set = set_dimension(&mut w, &mut ui, id, &mut peer, 10., 8.5);
    let old = peer
        .constraints
        .iter()
        .find(|c| matches!(c.rule, Rule::Fixed { .. }))
        .expect("pin")
        .id;
    click_label(&mut w, &mut ui, old);
    ui.press(&mut w, "Delete", true);
    peer.constraints.retain(|c| c.id != old);
    assert_eq!(solve(id, &mut peer), 2);
    drag_and_fix(
        &mut w,
        &mut ui,
        id,
        &mut peer,
        SketchPointRef::new(circle, SketchPointSelector::Center),
        point(0., 0.),
        point(2.5, -1.3),
    );
    let pin = peer.constraints.last().expect("new pin").clone();
    let mut predicted = Sketch {
        constraints: peer.constraints.clone(),
        ..saved
    };
    assert_eq!(solve(id, &mut predicted), 0);
    assert_eq!(predicted.curves, peer.curves);
    let changes = vec![
        EditChange::RemoveConstraint {
            sketch: id,
            constraint: old,
        },
        EditChange::AddConstraint {
            sketch: id,
            constraint: pin,
        },
        set,
    ];
    let request = finish(&mut w, &mut ui);
    assert_eq!(request.changes, changes);
    (w.creates.sketch, request, changes)
}

pub(crate) fn pin_rectangle(
    path: &Path,
    source: &crate::sketch_facts::Source,
    id: ObjectId,
) -> (crate::sketch::Editor, EditRequest, Vec<EditChange>) {
    let (sketch, saved) = stored(path);
    assert_eq!(sketch, id);
    let mut peer = saved.clone();
    solve(id, &mut peer);
    let (mut w, mut ui) = opened(path, id, &peer);
    assert_eq!(version(&w), source.version);
    w.input
        .frame(([-52., -45., -5.], [95., 60., 5.]))
        .expect("show both positions");
    let apart = (0..4)
        .map(|i| {
            let (p, q) = (ends(&saved, i).1, ends(&peer, i).1);
            (p.x - q.x).hypot(p.y - q.y)
        })
        .fold(0., f64::max);
    assert!(apart > 15.);
    let (a, b) = ends(&peer, 0);
    let (c, d) = ends(&peer, 1);
    let (e, f) = ends(&peer, 2);
    assert!((a.y - b.y).abs() < 1e-6 && ((a.x - b.x).abs() - 60.).abs() < 1e-6);
    assert!((c.x - d.x).abs() < 1e-6 && ((c.y - d.y).abs() - 30.).abs() < 1e-6);
    assert!((e.y - f.y).abs() < 1e-6);
    for i in 0..4 {
        let (p, q) = ends(&saved, i);
        for at in [p, point((p.x + q.x) / 2., (p.y + q.y) / 2.)] {
            click(&mut w, at, false);
            assert!(
                w.creates
                    .sketch
                    .viewport
                    .draft
                    .as_ref()
                    .expect("draft")
                    .state
                    .selected
                    .is_empty()
            );
        }
    }
    super::polygon_plates::pair(
        &mut w,
        &mut ui,
        id,
        &mut peer,
        ([3, 0], "Perpendicular"),
        |a, b| Rule::Perpendicular { a, b },
    );
    let perpendicular = peer.constraints.last().expect("perpendicular").clone();
    let set = set_dimension(&mut w, &mut ui, id, &mut peer, 60., 70.);
    let handle = SketchPointRef::new(peer.curves[1].id, SketchPointSelector::End);
    let from = ends(&peer, 1).1;
    drag_and_fix(
        &mut w,
        &mut ui,
        id,
        &mut peer,
        handle,
        from,
        point(80., 45.),
    );
    let pin = peer.constraints.last().expect("new pin").clone();
    let mut predicted = Sketch {
        constraints: peer.constraints.clone(),
        ..saved
    };
    let mut changes = geometry_for_display(id, &mut predicted, &peer);
    for constraint in [perpendicular, pin] {
        changes.push(EditChange::AddConstraint {
            sketch: id,
            constraint,
        });
    }
    changes.push(set);
    let request = finish(&mut w, &mut ui);
    assert_eq!(request.changes, changes);
    (w.creates.sketch, request, changes)
}

/// Compare the cold rectangle, its independent STL bounds and its enclosed volume.
pub(crate) fn saved_rectangle(saved: &Path, stl: &[u8], height: f64) {
    let (_, lines, _) = super::saved_polygons::cold_polygon(saved);
    // Line 1 horizontal and 70, Line 2 vertical and 30 with its End at (80, 45), Line 3
    // horizontal, Line 4 vertical (the Perpendicular): the rectangle (10,15)..(80,45).
    assert_eq!(lines.len(), 4);
    let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6;
    let corners = [[10., 15.], [80., 15.], [80., 45.], [10., 45.]];
    for (i, line) in lines.iter().enumerate() {
        assert!(
            near(line.0, corners[i]) && near(line.1, corners[(i + 1) % 4]),
            "Line {} runs {line:?}, not {:?} to {:?}",
            i + 1,
            corners[i],
            corners[(i + 1) % 4]
        );
    }
    let (faces, volume) = crate::feature_tests::read_stl(stl);
    let expected = 70. * 30. * height;
    assert!(
        (volume - expected).abs() <= 1e-4 * expected,
        "the exported solid has volume {volume}, the saved drawing {expected}"
    );
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in faces.iter().flatten() {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    for (got, want) in lo.iter().chain(&hi).zip([10., 15., 0., 80., 45., height]) {
        assert!((got - want).abs() < 1e-3, "bounds {lo:?} {hi:?}");
    }
}

/// The fixed centre, radius and rim of the cold cylinder agree with its exported mesh.
pub(crate) fn saved_circle(saved: &Path, stl: &[u8], height: f64) {
    let (id, _) = stored(saved);
    let w = open(saved, Drawn::Native);
    let source = w.scene.edit_source.as_ref().expect("saved");
    let p = w
        .scene
        .sketches
        .presentation(source, id)
        .expect("cold cylinder");
    let [circle] = p.curves() else {
        panic!("one circle")
    };
    let SketchGeometry::Circle { center, radius } = *circle.geometry() else {
        panic!("circle")
    };
    assert!(
        (center.x - 2.5).abs() < 1e-6
            && (center.y + 1.3).abs() < 1e-6
            && (radius - 8.5).abs() < 1e-6,
        "{center:?} r {radius}"
    );
    super::saved_radius::check_rim(stl, height, center, radius);
}
