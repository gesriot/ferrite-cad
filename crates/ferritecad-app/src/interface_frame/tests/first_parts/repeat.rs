// SPDX-License-Identifier: MIT
use super::*;
use crate::sketch::patterns::pattern_model::{id, plate, sketch};
use ferritecad_document::{DatumAxis, DatumPoint, DatumReference, EditChange, Expression};
use ferritecad_types::StableEntityId;

#[test]
fn reference_geometry_and_curve_markers() {
    let Some(mut l) = Lesson::new() else { return };
    let file = l.files.path().join("stations.fcad");
    let mut doc = plate(&file, 60.).expect("plate");
    let mut circle =
        ferritecad_fixtures::datum_planes::circle(id(1), [25., 20.], 15.).expect("circle");
    circle.curves[0].construction = true;
    let point = |i, z| EditChange::AddDatumPoint {
        object: id(i),
        name: Some(format!("Point {}", i - 9)),
        point: DatumPoint::Coordinates {
            xyz: [25., 20., z].map(|v| Expression::constant(v).expect("coordinate")),
        },
    };
    doc.write_changes(&[
        sketch(7, circle).expect("guide"),
        point(10, 0.),
        point(11, 25.),
        EditChange::AddDatumAxis {
            object: id(12),
            name: Some("Pivot".into()),
            axis: DatumAxis::Points {
                first: DatumReference::DatumPoint { object: id(10) },
                second: DatumReference::DatumPoint { object: id(11) },
            },
        },
    ])
    .expect("construction");
    doc.close().expect("close");
    l.frame = WindowFrame::open(&file);
    l.frame.ctx.set_theme(egui::Theme::Light);
    let w = &mut l.frame.window;
    w.input.resize(SIZE.0, SIZE.1);
    w.tabs
        .model_navigation(w.sessions.tab())
        .shown_planes
        .extend([id(10), id(11), id(12)]);
    l.settle();
    l.capture("datum-axis");
    let w = &mut l.frame.window;
    sketch_mode::tests::window::enter(w, id(2), ferritecad_ui::ModelEdit::Pattern);
    commands::select_row(
        w.scene.edit_source.as_ref().expect("part"),
        w.tabs.model_navigation(w.sessions.tab()),
        (id(6), Some(id(2)), None),
    );
    l.settle();
    for label in [
        "Add selected feature",
        "Along curve",
        "Pitch to end",
        "Follow tangent",
    ] {
        l.click(l.rect(label));
        l.settle();
    }
    let patterns = &mut l.frame.window.creates.sketch.patterns;
    patterns.sketch_curve(DatumReference::Curve {
        sketch: id(7),
        curve: StableEntityId::from_bytes(id(700).to_bytes()).expect("path"),
    });
    // The last pitch would put this cut too close to the seed.
    patterns.toggle(9);
    let start = Instant::now();
    loop {
        l.settle();
        if l.frame.window.creates.sketch.patterns.markers().count() == 9 {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "{:?}",
            l.visible()
        );
    }
    l.send(vec![Event::PointerGone]);
    l.capture("along-curve");
    l.click(l.rect("Apply"));
    l.settle();
    assert!(!l.frame.window.creates.sketch.patterns.active());
    l.send(vec![Event::PointerGone]);
    l.capture("along-applied");
    l.settle();
    let w = &mut l.frame.window;
    assert!(w.creates.sketch.placement.scale(
        &file,
        w.scene.edit_source.as_ref().expect("part"),
        id(2),
        ferritecad_ui::Language::English
    ));
    l.settle();
    l.click(l.rect("Compensate for shrinkage"));
    l.settle();
    l.click(l.rect("0 %"));
    l.send(vec![Event::Text("1.5 %".into())]);
    l.settle();
    l.capture("scale");
    l.click(l.rect("Apply"));
    l.settle();
    assert!(!l.frame.window.creates.sketch.placement.active());
    l.send(vec![Event::PointerGone]);
    l.capture("scale-applied");
    let w = &mut l.frame.window;
    let scaled = w
        .scene
        .edit_source
        .as_ref()
        .expect("part")
        .objects
        .iter()
        .find(|o| matches!(o.payload, ferritecad_document::ObjectPayload::MoveBody(_)))
        .expect("saved scale")
        .id;
    sketch_mode::tests::window::enter(w, scaled, ferritecad_ui::ModelEdit::EditScale);
    l.settle();
    l.click(l.rect("Per axis"));
    l.settle();
    let factor = (1. / 0.985_f64).to_string();
    l.click(l.rect(&factor));
    l.send(vec![Event::Text("150 %".into())]);
    l.settle();
    assert!(l.visible().iter().any(|(t, _)| t.contains("ellipses")));
    l.send(vec![Event::PointerGone]);
    l.capture("scale-edit");
    l.click(l.rect("Apply"));
    l.settle();
    assert!(!l.frame.window.creates.sketch.placement.active());
    l.send(vec![Event::PointerGone]);
    l.capture("scale-stretched");
}
