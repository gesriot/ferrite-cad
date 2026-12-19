// SPDX-License-Identifier: MIT
//! Use actual identity pixels and form submissions throughout one modelling session.
use super::*;
use crate::{
    sessions::tests::tabs::{Drawn, Window},
    sketch_mode::tests::{
        widgets::{Ui, text},
        window::{apply, click, finish, open, start_new, version},
    },
};
use ferritecad_scene::Selection;
use ferritecad_viewport::{Camera, StandardView, Visibility};
use ferritecad_viewport_gpu::Renderer;
use std::sync::Arc;

fn pick(
    w: &mut Window,
    ui: &mut Ui,
    renderer: &mut Renderer,
    top: bool,
) -> Result<ferritecad_document::ReferenceMeaning> {
    let current = w.sessions.export_source().expect("document");
    let picture = w.picture(current.path())?;
    let snapshot = Arc::new(picture.snapshot);
    let prepared = renderer.prepare(Arc::clone(&snapshot))?;
    let mut camera = Camera::new();
    camera.resize(480, 480);
    camera.look_from(if top {
        StandardView::Top
    } else {
        StandardView::Isometric
    });
    camera.frame(snapshot.bounds().expect("solid"))?;
    let frame = renderer.render_for_picking(&prepared, &camera, &Visibility::new(&snapshot))?;
    let mut pixel = None;
    'rows: for y in 0..480 {
        for x in 0..480 {
            let hit = frame.hit_at(x, y);
            let wanted = if top {
                (x, y) == (240, 240)
            } else {
                snapshot.bounds_of_edge(hit.edge()).is_some_and(|(lo, hi)| {
                    (lo[0].abs() - 20.).abs() < 0.01
                        && (lo[1].abs() - 15.).abs() < 0.01
                        && hi[2] - lo[2] > 19.99
                })
            };
            if wanted {
                let actual = frame.pointer_hit(x, y, 1.);
                if top
                    || (actual.edge() == hit.edge()
                        && actual.vertex() == ferritecad_viewport::VertexPickId::NOTHING)
                {
                    pixel = Some(actual);
                    break 'rows;
                }
            }
        }
    }
    let hit = pixel.expect("visible owner target");
    if top {
        let (lo, hi) = snapshot.bounds_of_face(hit.face()).expect("top");
        assert!((lo[2] - 20.).abs() < 0.01 && (hi[2] - 20.).abs() < 0.01);
    }
    let selection = crate::selection_at(
        hit,
        &snapshot,
        &picture.faces,
        &picture.edges,
        &picture.vertices,
    );
    let (kind, names) = match &selection {
        Selection::Face(f) if top => (crate::edge_selection::Kind::Face, f.meanings()),
        Selection::Edge(e) if !top => (crate::edge_selection::Kind::Edge, e.meanings()),
        _ => panic!("expected the top face or an outer vertical edge"),
    };
    let expected = kind
        .pick(Some(version(w)), Some(version(w)), Some(names))
        .expect("one meaning");
    let source = w.scene.edit_source.as_ref().expect("facts");
    let row = picked_row(source, &selection, &picture.catalogue, &snapshot)
        .expect("one producer")
        .expect("model row");
    let nav = w.tabs.model_navigation(w.sessions.tab());
    select_row(source, nav, row);
    nav.picture = true;
    w.scene.selection = selection;
    ui.picture = Some(snapshot);
    Ok(expected.reference.meaning)
}

fn opened(w: &mut Window, ui: &mut Ui, name: &str, entry: &str) {
    assert_eq!(ui.press(w, name, false).tool_refusal, None);
    let labels = text(&ui.settle(w));
    assert_eq!(
        labels.iter().filter(|s| s.as_str() == entry).count(),
        1,
        "{labels:?}"
    );
}

#[test]
fn native_gpu_rectangle_to_shell_and_fillet_without_a_tree_click() -> Result<()> {
    let Some(mut renderer) = super::native::renderer()? else {
        return Ok(());
    };
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("empty.fcad");
    Document::create(&path)?.close()?;
    let mut w = open(&path, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    start_new(&mut w, &mut ui);
    ui.press(&mut w, "Line", false);
    for [x, y] in [
        [-20., -15.],
        [20., -15.],
        [20., 15.],
        [-20., 15.],
        [-20., -15.],
    ] {
        click(&mut w, crate::curve_fixtures::point(x, y), false);
    }
    let drawing = finish(&mut w, &mut ui);
    assert!(apply(&mut w, drawing));
    assert_eq!(w.tabs.model_navigation(w.sessions.tab()).selected, None);
    assert_eq!(ui.press(&mut w, "Extrude…", false).tool_refusal, None);
    ui.type_value(&mut w, "10", "20");
    ui.press(&mut w, "Apply", true);
    let extrude = w.creates.sketch.sweeps.take_request().expect("Extrude 20");
    assert!(apply(&mut w, extrude));

    let top = pick(&mut w, &mut ui, &mut renderer, true)?;
    opened(&mut w, &mut ui, "Shell…", "Remove face");
    ui.type_value(&mut w, "1", "2");
    ui.press(&mut w, "Add shell", true);
    let shell = w.creates.sketch.shells.take_request().expect("Shell 2");
    assert!(apply(&mut w, shell), "{}", w.sessions.status);

    let edge = pick(&mut w, &mut ui, &mut renderer, false)?;
    let Selection::Edge(picked) = &w.scene.selection else {
        panic!("missing selection")
    };
    let name = &picked.meanings()[0];
    let producer = w
        .scene
        .edit_source
        .as_ref()
        .expect("source")
        .objects
        .iter()
        .find(|o| o.id == name.producer)
        .and_then(|o| o.name.as_deref())
        .expect("named producer");
    let label = format!("{producer} · edge {:.6}", name.digest.to_string());
    opened(&mut w, &mut ui, "Fillet…", &label);
    ui.type_beside(&mut w, "Radius (mm):", "3");
    ui.press(&mut w, "Add fillet", true);
    let fillet = w
        .creates
        .sketch
        .fillets
        .take_add_request()
        .expect("Fillet 3");
    assert!(apply(&mut w, fillet), "{}", w.sessions.status);
    let current = w.sessions.export_source().expect("published");
    let objects = Document::open_read_only(current.path())?.objects()?;
    let shell = objects
        .iter()
        .find_map(|o| match &o.payload {
            ObjectPayload::Shell(s) => Some(s),
            _ => None,
        })
        .expect("saved shell");
    let fillet = objects
        .iter()
        .find_map(|o| match &o.payload {
            ObjectPayload::Fillet(f) => Some(f),
            _ => None,
        })
        .expect("saved fillet");
    assert_eq!(shell.thickness_mm.value(), 2.);
    assert_eq!(fillet.radius_mm.value(), 3.);
    assert_eq!(
        shell.faces.iter().map(|r| r.meaning).collect::<Vec<_>>(),
        [top]
    );
    assert_eq!(
        fillet.edges.iter().map(|r| r.meaning).collect::<Vec<_>>(),
        [edge]
    );
    Ok(())
}
