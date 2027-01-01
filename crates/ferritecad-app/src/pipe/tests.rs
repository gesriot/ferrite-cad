// SPDX-License-Identifier: MIT
use super::*;
use crate::{
    Hovered,
    projection_model::{base, body, id},
    sessions::tests::tabs::{Drawn, Window},
    sketch_mode::tests::{tools::parity, widgets::Ui, window::open},
};
use ferritecad_fixtures::result_sets::{extrusion, rectangle};

fn axis(w: &mut Window, ui: &Ui) -> Vec<PathRun> {
    let editor = &mut w.creates.sketch.pipe;
    editor.inspect(&w.sessions, &ui.ctx);
    let f = editor.form.as_ref().expect("pipe");
    let slot = &f.read.as_ref().expect("input geometry").value;
    let start = std::time::Instant::now();
    while slot.get().is_none() {
        assert!(start.elapsed().as_secs() < 10);
        std::thread::yield_now();
    }
    slot.get()
        .expect("reply")
        .as_ref()
        .expect("resolved references");
    f.runs().expect("rounded axis")
}

#[test]
fn pipe_from_picked_vertices_then_an_edge_matches_the_command_line() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("plate.fcad");
    let mut doc = base(&file)?;
    doc.write_changes(&body(
        10,
        rectangle(id(1), [0., 0.], [60., 40.])?,
        extrusion(id(11), Op::NewBody, 10.)?,
    ))?;
    doc.close()?;
    let mut w = open(&file, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    let s = w.picture(&file)?.snapshot;
    ui.press(&mut w, "Pipe…", false);
    let pick = |w: &mut Window, hit| {
        w.creates.sketch.pipe.click(
            &w.scene,
            &s,
            hit,
            None,
            false,
            egui::pos2(-40., -40.),
            w.input.camera(),
            1.,
        );
    };
    for at in [[0., 0., 10.], [60., 0., 10.], [60., 40., 10.]] {
        let v = (0..s.vertex_count())
            .filter_map(|i| s.vertex_of(0, i))
            .find(|&v| s.bounds_of_vertex(v).expect("vertex").0 == at)
            .expect("corner");
        pick(&mut w, Hovered::Vertex(v));
    }
    let runs = axis(&mut w, &ui);
    assert_eq!(runs.len(), 3);
    assert_eq!(runs[0].start.z, 10.);
    let edit = w.creates.sketch.pipe.form.as_mut().expect("form");
    edit.rows[1].radius = "9".into();
    assert_eq!(edit.runs().expect("local bend")[0].end.x, 51.);
    edit.selected = 1;
    let local = w.creates.sketch.pipe.size(4).expect("local radius");
    assert_eq!(local.text, "9");
    ui.press(&mut w, "Edge chain", true);
    let edge = (0..s.edge_count())
        .filter_map(|i| s.edge_of(0, i))
        .find(|&e| s.bounds_of_edge(e) == Some(([0., 0., 10.], [60., 0., 10.])))
        .expect("edge");
    pick(&mut w, Hovered::Edge(edge));
    let runs = axis(&mut w, &ui);
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].length(), 60.);
    ui.press(&mut w, "Reverse", true);
    assert_eq!(axis(&mut w, &ui)[0].end, runs[0].start);
    ui.press(&mut w, "Add", true);
    ui.press(&mut w, "New body", true);
    let object = w.creates.sketch.pipe.form.as_ref().expect("form").object;
    ui.press(&mut w, "Apply", true);
    let request = w.creates.sketch.pipe.pending.take().expect("apply");
    parity(&mut w, request);
    let now = w.sessions.export_path().expect("published");
    assert!(w.creates.sketch.pipe.begin(
        &now,
        w.scene.edit_source.as_ref().expect("source"),
        Some(object),
        ferritecad_ui::Language::English
    ));
    let f = w.creates.sketch.pipe.form.as_ref().expect("edit");
    assert!(f.edges && f.reversed && f.changes()?.is_empty());
    Ok(())
}
