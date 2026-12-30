// SPDX-License-Identifier: MIT
use super::*;
use crate::sketch_mode::tests::window::version;
use ferritecad_document::OffsetSide;
use ferritecad_ui::ModelEdit;

fn preview(w: &mut Window, p: Point2) -> Vec<G> {
    let camera = w.input.camera();
    let pixel = geometry::screen(camera, SketchPlane::world_xy(), p).expect("screen");
    let editor = &mut w.creates.sketch.viewport;
    editor.pointer(camera, pixel, false, false);
    editor.offset_tool.preview().to_vec()
}

fn saved(path: &std::path::Path, id: ObjectId) -> Sketch {
    let doc = Document::open_read_only(path).expect("cold open");
    let ObjectPayload::Sketch(s) = doc.object(id).expect("read").expect("sketch").payload else {
        panic!("sketch")
    };
    s
}

// Independent offset commands allocate new identities. Match the appended
// curves by traversal order, then compare every rule including its endpoints.
fn compare(mut peer: Sketch, actual: Sketch, original: &draft::State) {
    let n = original.curves.len();
    let k = original.constraints.len();
    let mut ids = std::collections::BTreeMap::new();
    for (a, b) in peer.curves[n..].iter_mut().zip(&actual.curves[n..]) {
        ids.insert(a.id, b.id);
        a.id = b.id;
    }
    let remap = |p: &mut P| {
        if let Some(id) = ids.get(&p.curve) {
            p.curve = *id;
        }
    };
    for (a, b) in peer.constraints[k..]
        .iter_mut()
        .zip(&actual.constraints[k..])
    {
        a.id = b.id;
        match &mut a.rule {
            R::Parallel { a, b } => {
                remap(&mut a.from);
                remap(&mut a.to);
                remap(&mut b.from);
                remap(&mut b.to);
            }
            R::Coincident { a, b } => {
                remap(a);
                remap(b);
            }
            R::PointLineDistance { point, .. } => remap(point),
            _ => panic!("unexpected rule"),
        }
    }
    assert_eq!(peer, actual);
}

#[test]
fn native_offset_preview_matches_the_click_cold_cli_and_wall_volume() {
    if !solver() {
        return;
    }
    for (side, at, expected, keep) in [
        (OffsetSide::Inward, point(0., 0.), 3000., false),
        (OffsetSide::Inward, point(0., 0.), 3000., true),
        (OffsetSide::Outward, point(0., -19.), 4000., false),
    ] {
        let root = tempfile::tempdir().expect("wall");
        let (mut w, mut ui) = new_sketch(&root);
        ui.press(&mut w, "Auto", false);
        ui.press(&mut w, "1 mm", false);
        w.input.frame(([-40.; 3], [40.; 3])).expect("frame");
        ui.press(&mut w, "Rectangle", false);
        click(&mut w, point(-20., -15.), false);
        click(&mut w, point(20., 15.), false);
        let id = draft(&w).sketch;
        let initial = finish(&mut w, &mut ui);
        parity(&mut w, initial);
        let source = w.sessions.export_path().expect("saved");
        let v = version(&w);
        enter(&mut w, id, ModelEdit::Sketch);
        let original = draft(&w).state.clone();
        let other = root.path().join("cli.fcad");
        cli::cli_edit(
            &source,
            &other,
            v,
            &[EditChange::OffsetCurves {
                sketch: id,
                curves: original.curves.iter().map(|c| c.id).collect(),
                distance: 5.,
                side,
                keep_distance: keep.then(|| "Offset1".into()),
            }],
        );
        ui.press(&mut w, "Offset", false);
        if keep {
            ui.press(&mut w, "Keep distance", false);
        }
        click(&mut w, point(0., -15.), false);
        assert_eq!(w.creates.sketch.viewport.offset_tool.selected.len(), 4);
        ui.type_value(&mut w, "1", "5");
        if keep {
            assert!(
                text(&ui.frame(&mut w, vec![]).0)
                    .iter()
                    .any(|s| s == "Creates Offset1")
            );
        }
        let inside = preview(&mut w, point(0., 0.));
        let outside = preview(&mut w, point(0., -19.));
        assert_ne!(inside, outside);
        let shown = preview(&mut w, at);
        assert_eq!(shown.len(), 4);
        assert_eq!(draft(&w).state, original);
        click(&mut w, at, false);
        let result = draft(&w).state.clone();
        assert_eq!(
            result.lengths.len(),
            usize::from(keep),
            "{}",
            draft(&w).message
        );
        assert_eq!(result.curves.len(), 8, "{}", draft(&w).message);
        assert_eq!(&original.curves, &result.curves[..4]);
        assert_eq!(
            shown,
            result.curves[4..]
                .iter()
                .map(|c| c.geometry.clone())
                .collect::<Vec<_>>()
        );
        assert!(w.creates.sketch.viewport.offset_tool.preview().is_empty());
        if keep {
            let labels = text(&ui.frame(&mut w, vec![]).0);
            assert!(labels.iter().any(|s| s == "Edit in Parameters"));
            assert!(!labels.iter().any(|s| s.contains("Offset2")));
        }
        ui.press(&mut w, "Undo", true);
        assert_eq!(draft(&w).state, original);
        ui.press(&mut w, "Redo", true);
        assert_eq!(draft(&w).state, result);
        assert_eq!(version(&w), v);
        let request = finish(&mut w, &mut ui);
        parity(&mut w, request);
        compare(
            saved(&other, id),
            saved(&w.sessions.export_path().expect("published"), id),
            &original,
        );
        extrude(&mut w, &mut ui, "5");
        volume(&w, expected);
        if keep {
            let (object, _) = result.lengths["Offset1"];
            let resize = EditRequest {
                source: w.sessions.export_path().expect("thick wall"),
                destination: root.path().join("thin.fcad"),
                expected: version(&w),
                changes: vec![EditChange::SetParameter {
                    object,
                    expression: "3 mm".into(),
                }],
            };
            parity(&mut w, resize);
            volume(&w, 1920.);
            w.step(true);
            volume(&w, 3000.);
        }
    }
}

#[test]
fn native_offset_rejects_radius_collapse_and_escape_drops_the_chain() {
    if !solver() {
        return;
    }
    let root = tempfile::tempdir().expect("circle");
    let (mut w, mut ui) = new_sketch(&root);
    ui.press(&mut w, "Auto", false);
    ui.press(&mut w, "1 mm", false);
    ui.press(&mut w, "Circle", false);
    let center = point(0., 0.);
    let rim = point(10., 0.);
    click(&mut w, center, false);
    click(&mut w, rim, false);
    let original = draft(&w).state.clone();
    ui.press(&mut w, "Offset", false);
    ui.type_value(&mut w, "1", "10");
    click(&mut w, rim, false);
    assert!(preview(&mut w, center).is_empty());
    click(&mut w, center, false);
    assert!(
        draft(&w).message.contains("collapse"),
        "{}",
        draft(&w).message
    );
    assert_eq!(draft(&w).state, original);
    ui.type_value(&mut w, "10", "4");
    ui.key(&mut w, egui::Key::Enter);
    assert_eq!(
        preview(&mut w, center),
        vec![G::Circle { center, radius: 6. }]
    );
    ui.key(&mut w, egui::Key::Escape);
    assert!(w.creates.sketch.viewport.offset_tool.preview().is_empty());
    assert_eq!(draft(&w).state, original);
    click(&mut w, rim, false);
    let out = point(13., 0.);
    assert_eq!(
        preview(&mut w, out),
        vec![G::Circle {
            center,
            radius: 14.
        }]
    );
    click(&mut w, out, false);
    assert_eq!(draft(&w).undo.len(), 2);
    assert_eq!(draft(&w).state.curves.len(), 2);
    let request = finish(&mut w, &mut ui);
    parity(&mut w, request);
}

#[test]
fn open_chain_preview_follows_the_pointer_and_matches_a_single_draft_step() {
    let mut d = existing(vec![line([0., 0.], [10., 0.]), line([10., 0.], [10., 8.])]);
    d.tool = Tool::Offset;
    let original = d.state.clone();
    let mut tool = crate::sketch_mode::offset::Tool::default();
    tool.point(&mut d, Some(original.curves[0].id), point(5., 0.), true)
        .expect("pick");
    for (at, x, y) in [(point(5., 1.), 9., 1.), (point(11., 4.), 11., -1.)] {
        tool.point(&mut d, None, at, false).expect("move");
        assert_eq!(
            tool.preview(),
            &[
                line([0., y], [x, y]).geometry,
                line([x, y], [x, 8.]).geometry
            ]
        );
    }
    assert_eq!(d.state, original);
    assert!(d.undo.is_empty());
    if ferritecad_eval::solver_available() {
        let shown = tool.preview().to_vec();
        tool.point(&mut d, None, point(11., 4.), true)
            .expect("place");
        assert_eq!(
            shown,
            d.state.curves[2..]
                .iter()
                .map(|c| c.geometry.clone())
                .collect::<Vec<_>>()
        );
        d.history(true);
        assert_eq!(d.state, original);
    }
}
