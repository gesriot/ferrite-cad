// SPDX-License-Identifier: MIT
//! The inputs to the new routes are ordinary documents and file picker replies.
use super::*;
use crate::sketch::patterns::pattern_model::{id, plate, sketch};
use ferritecad_document::{DatumReference, Document};
use ferritecad_types::{Dimension, StableEntityId};

impl Driver {
    pub(super) fn prepare(&mut self, name: &str) {
        if matches!(
            name,
            "snap" | "sizes" | "curve" | "grid" | "honeycomb" | "joint"
        ) {
            self.fixture(name);
        }
        self.settle();
    }

    fn fixture(&mut self, kind: &str) {
        let path = self.lesson.files.path().join("fixture.fcad");
        if kind == "snap" {
            let mut doc = Document::create(&path).expect("stock");
            ferritecad_fixtures::snap::stock(&mut doc, 3., 20.).expect("mating bodies");
            doc.close().expect("close");
        } else if kind == "joint" {
            use ferritecad_fixtures::joint;
            let mut doc = Document::create(&path).expect("plates");
            joint::stock(&mut doc, 3., 40.).expect("plates");
            let mut kernel = ferritecad_occt::OcctKernel::new().expect("kernel");
            let faces = joint::faces(&doc, &mut kernel).expect("plate ends");
            doc.write_changes(&joint::pair(faces, joint::dimensions()))
                .expect("joint");
            doc.close().expect("close");
        } else if matches!(kind, "grid" | "honeycomb") {
            let doc = plate(&path, 60.).expect("plate");
            doc.close().expect("close");
        } else if kind == "sizes" {
            let mut doc = Document::create(&path).expect("document");
            let part = ferritecad_fixtures::result_sets::plate(&mut doc).expect("plate");
            doc.write_changes(&[
                EditChange::AddParameter {
                    object: ObjectId::new(),
                    name: "depth".into(),
                    dimension: Dimension::Length,
                    expression: "10 mm".into(),
                },
                EditChange::SetExpressionText {
                    object: part.base,
                    slot: ExpressionSlot::ExtrudeDistance,
                    source: "depth".into(),
                },
            ])
            .expect("parameter");
            doc.close().expect("close");
        } else {
            let mut doc = plate(&path, 60.).expect("plate");
            let mut guide =
                ferritecad_fixtures::datum_planes::circle(id(1), [25., 20.], 15.).expect("guide");
            guide.curves[0].construction = true;
            doc.write_changes(&[sketch(7, guide).expect("sketch")])
                .expect("construction");
            doc.close().expect("close");
        }
        self.lesson.frame = WindowFrame::open(&path);
        self.lesson.frame.ctx.enable_accesskit();
        self.lesson.frame.ctx.set_theme(egui::Theme::Light);
        let w = &mut self.lesson.frame.window;
        w.input.resize(self.size.0, self.size.1);
        if kind == "snap" {
            sketch_mode::tests::window::enter(w, id(2), ferritecad_ui::ModelEdit::Snap);
            let picker = w.creates.sketch.shells.picker().expect("faces");
            for (index, entry) in w.scene.catalogue.iter().enumerate() {
                if let ferritecad_scene::SceneItem::Body(body) = entry.item {
                    picker.index_body_faces(
                        &self.lesson.frame.snapshot,
                        index,
                        &w.scene.faces,
                        body,
                    );
                }
            }
        } else if kind == "joint" {
            sketch_mode::tests::window::enter(
                w,
                ferritecad_fixtures::joint::id(8),
                ferritecad_ui::ModelEdit::EditFingers,
            );
        } else if matches!(kind, "grid" | "honeycomb") {
            sketch_mode::tests::window::enter(w, id(2), ferritecad_ui::ModelEdit::Grid);
            let picker = w.creates.sketch.shells.picker().expect("faces");
            for (index, entry) in w.scene.catalogue.iter().enumerate() {
                if let ferritecad_scene::SceneItem::Body(body) = entry.item {
                    picker.index_body_faces(
                        &self.lesson.frame.snapshot,
                        index,
                        &w.scene.faces,
                        body,
                    );
                }
            }
        } else if kind == "sizes" {
            assert!(
                w.creates
                    .sketch
                    .parameters
                    .begin(w.scene.edit_source.as_ref().expect("part"))
            );
        } else {
            sketch_mode::tests::window::enter(w, id(2), ferritecad_ui::ModelEdit::Pattern);
            commands::select_row(
                w.scene.edit_source.as_ref().expect("part"),
                w.tabs.model_navigation(w.sessions.tab()),
                (id(6), Some(id(2)), None),
            );
        }
    }

    fn outline(&mut self, format: &str) -> bool {
        let Some(at) = self.target("Import outline…") else {
            return false;
        };
        self.click(at);
        let editor = &mut self.lesson.frame.window.creates.sketch.viewport;
        if !editor.take_outline_picker() {
            return false;
        }
        let path = self.lesson.files.path().join(format!("part.{format}"));
        let drawing = if format == "svg" {
            r#"<svg width="60mm" height="34mm" viewBox="0 0 60 34"><path d="M0 0H60 M60 .01V34H0V.04"/></svg>"#
        } else {
            "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n90\n5\n70\n0\n10\n0\n20\n0\n10\n60\n20\n0\n10\n60\n20\n34\n10\n0\n20\n34\n10\n0\n20\n0.01\n0\nENDSEC\n0\nEOF\n"
        };
        fs::write(&path, drawing).expect("outline");
        assert!(editor.read_outline(path));
        true
    }

    pub(super) fn feature(&mut self, op: &str) -> bool {
        let w = &mut self.lesson.frame.window;
        let sketch = &mut w.creates.sketch;
        match op {
            "svg" | "dxf" => return self.outline(op),
            "guide" if sketch.patterns.sketch_input().is_some() => {
                sketch.patterns.sketch_curve(DatumReference::Curve {
                    sketch: id(7),
                    curve: StableEntityId::from_bytes(id(700).to_bytes()).expect("guide"),
                });
            }
            "skip" if sketch.patterns.sketch_input().is_some() => sketch.patterns.toggle(9),
            "top" | "paper" if sketch.sheet.active => {
                let Some(plan) = w
                    .scene
                    .edit_source
                    .as_ref()
                    .and_then(|s| s.drawing.as_ref())
                else {
                    return false;
                };
                let Some(rect) = sketch.sheet.paper else {
                    return false;
                };
                let Some(view) = plan
                    .views
                    .iter()
                    .find(|v| v.view == ferritecad_jobs::drawing::View::Top)
                else {
                    return false;
                };
                let [x, y] = if op == "top" { view.center } else { [50., 30.] };
                let at = rect.min + vec2(x as f32, y as f32) * (rect.width() / plan.size[0] as f32);
                self.click(at);
            }
            "paste" => self.frame(vec![Event::Paste("Slim\t5 mm\r\nTall\t18 mm".into())]),
            "first" | "use-first" | "use-second" => {
                let Some(table) = w.scene.edit_source.as_ref().and_then(|s| s.sizes.as_ref())
                else {
                    return false;
                };
                let row = usize::from(op == "use-second");
                let id =
                    egui::Id::new(("size cell", w.sessions.tab().key(), table.id, row, 0usize));
                let Some(field) = self.lesson.frame.ctx.read_response(id) else {
                    return false;
                };
                let at = if op == "first" {
                    field.rect.center()
                } else {
                    let Some(r) = invariants::widgets(&self.lesson, true, false)
                        .into_iter()
                        .filter(|r| {
                            r.right() < field.rect.left()
                                && r.y_range().contains(field.rect.center().y)
                        })
                        .max_by(|a, b| a.right().total_cmp(&b.right()))
                    else {
                        return false;
                    };
                    r.center()
                };
                self.click(at);
            }
            _ if op.starts_with("cell ") && sketch.pipe.active() => {
                let Some((row, axis)) = op[5..].split_once(',') else {
                    return false;
                };
                let id = egui::Id::new((
                    "pipe cell",
                    row.parse::<usize>().expect("row"),
                    axis.parse::<usize>().expect("axis"),
                ));
                let Some(at) = self.lesson.frame.ctx.data(|d| d.get_temp::<Rect>(id)) else {
                    return false;
                };
                self.click(at.center());
            }
            _ if op.starts_with("arrow ") => {
                let mm = op[6..].parse().expect("length");
                if !crate::size_handles::tests::start_drag(w, mm) {
                    return false;
                }
                self.frame(vec![]);
                crate::size_handles::tests::release_drag(&mut self.lesson.frame.window);
            }
            _ => return false,
        }
        true
    }
}

// Run the same routes without slips. Missing controls or a refused change
// must fail here, even if a later action would leave a valid document.
#[test]
fn applied_edits() {
    for &(name, init, steps) in routes::FEATURES {
        eprintln!("Route {name}");
        let Some(lesson) = Lesson::new() else { return };
        let mut d = Driver::new(lesson);
        d.prepare(name);
        d.checks.check(&mut d.lesson, d.size);
        if !init.is_empty() {
            play(&mut d, init);
        }
        let before = d.edits;
        let mut note = None;
        let capture = std::env::var_os("FCAD_HANDS_EVIDENCE").is_some();
        for op in steps.split(';') {
            if capture && matches!(op, "Apply" | "Apply text" | "Insert" | "use-second") {
                d.lesson.capture(&format!("{name}-form"));
            }
            play(&mut d, op);
            if op == "paper" {
                note = Some(leader(&d).clone());
                if capture {
                    d.lesson.capture("before-resize");
                }
            }
            if name == "sizes" {
                match op {
                    "use-second" | "undo" => check_size(&d, "Tall", 18.),
                    "use-first" | "redo" => check_size(&d, "Slim", 5.),
                    _ => {}
                }
            }
        }
        check_result(&d, name, d.edits - before);
        if let Some(original) = note {
            // The sheet may change size. Both ends of a free leader stay in paper mm.
            assert_eq!(leader(&d), &original);
        }
        if capture {
            d.lesson.capture(&format!("{name}-result"));
        }
    }
}

fn leader(d: &Driver) -> &ferritecad_document::DrawingNote {
    let source = d
        .lesson
        .frame
        .window
        .scene
        .edit_source
        .as_ref()
        .expect("part");
    let sheet = source.drawing.as_ref().expect("sheet");
    sheet.notes.first().expect("placed leader")
}

fn check_size(d: &Driver, active: &str, height: f32) {
    let frame = &d.lesson.frame;
    let source = frame.window.scene.edit_source.as_ref().expect("part");
    let table = source.sizes.as_ref().expect("sizes");
    assert_eq!(table.active, active);
    assert_eq!(table.rows.len(), 2);
    assert_eq!(table.rows[0].cells, ["5 mm"]);
    assert_eq!(table.rows[1].cells, ["18 mm"]);
    assert_eq!(frame.snapshot.bounds().expect("plate").1[2], height);
}

fn check_result(d: &Driver, name: &str, edits: usize) {
    use ferritecad_document::{
        DatumAxis, Motion, ObjectPayload as P, PatternTransform, SolidOperation, SpacePath,
    };

    let frame = &d.lesson.frame;
    let w = &frame.window;
    let source = w.scene.edit_source.as_ref().expect("part");
    let mut objects = source.objects.iter().map(|o| &o.payload);
    let height = || frame.snapshot.bounds().expect("solid").1[2];
    let expected = match name {
        "sizes" => {
            assert!(!w.sessions.dirty());
            2
        }
        "curve" => {
            let curve = objects
                .find_map(|o| {
                    if let P::Pattern(p) = o
                        && let PatternTransform::AlongCurve(c) = &p.transform
                    {
                        return Some(c);
                    }
                    None
                })
                .expect("pattern along a curve");
            assert!(curve.tangent);
            assert_eq!(curve.skipped, [9]);
            1
        }
        "svg" | "dxf" => {
            assert!(objects.any(|o| matches!(o, P::Sketch(s) if s.curves.len() == 4)));
            assert_eq!(height(), if name == "svg" { 5. } else { 8. });
            2
        }
        "pipe-points" | "pipe-edge" => {
            let path = objects
                .find_map(|o| match o {
                    P::Pipe(p) => Some(&p.path),
                    _ => None,
                })
                .expect("pipe");
            match path {
                SpacePath::Points { points, .. } => {
                    assert_eq!(name, "pipe-points");
                    assert_eq!(points.len(), 3);
                    assert_eq!(points[2].xyz.each_ref().map(|x| x.value()), [64., 50., 0.]);
                }
                SpacePath::Edges { reversed, .. } => {
                    assert_eq!(name, "pipe-edge");
                    assert!(reversed);
                }
            }
            1
        }
        "axis" => {
            assert_eq!(
                objects
                    .clone()
                    .filter(|o| matches!(o, P::DatumPoint(_)))
                    .count(),
                2
            );
            assert!(objects.any(|o| matches!(o, P::DatumAxis(DatumAxis::Points { .. }))));
            3
        }
        "scale" => {
            let factors = objects
                .find_map(|o| {
                    if let P::MoveBody(m) = o
                        && let Motion::Scale { factors, .. } = &m.motion
                    {
                        return Some(factors);
                    }
                    None
                })
                .expect("shrinkage compensation");
            for factor in factors {
                assert!((factor.value() - 1. / 0.985).abs() < 1e-12);
            }
            1
        }
        "drawing" => {
            let sheet = source.drawing.as_ref().expect("sheet");
            assert_eq!(sheet.dimensions.len(), 3);
            assert!(sheet.section.expect("section").vertical);
            assert_eq!(sheet.notes[0].text, "Deburr");
            assert_eq!(height(), 18.);
            d.lesson.rect("18");
            4
        }
        "engrave" => {
            assert!(
                objects.any(|o| matches!(o, P::Extrude(e) if e.operation == SolidOperation::Cut))
            );
            1
        }
        "thread" => {
            assert!(
                objects.any(|o| matches!(o, P::Thread(t) if t.spec.left_handed && t.spec.cosmetic))
            );
            2
        }
        "snap" => {
            assert!(objects.clone().any(
                |o| matches!(o,P::Hook(h) if h.style==ferritecad_document::SnapStyle::Window)
            ));
            assert!(objects.any(|o| matches!(o, P::Catch(_))));
            1
        }
        "honeycomb" => {
            assert!(objects.any(|o|matches!(o,P::Grid(g) if g.through && g.cell==ferritecad_document::CellShape::Hexagon)));
            1
        }
        "grid" => {
            assert!(objects.any(|o|matches!(o,P::Grid(g) if !g.through && g.cell==ferritecad_document::CellShape::Triangle)));
            1
        }
        "joint" => {
            assert!(
                objects
                    .clone()
                    .any(|o| matches!(o,P::Fingers(f) if f.dimensions.count.value()==3.))
            );
            assert!(objects.any(|o| matches!(o, P::Sockets(_))));
            1
        }
        "arrow" => {
            assert_eq!(height(), 15.);
            1
        }
        _ => unreachable!(),
    };
    assert_eq!(edits, expected, "{name}: {}", w.sessions.status);
}

#[test]
fn modeled_thread_stops_partway_along_the_shaft() {
    let Some(lesson) = Lesson::new() else { return };
    let mut d = Driver::new(lesson);
    d.settle();
    play(
        &mut d,
        "New;Create document;!Cylinder…;Enter;#6,-8,10;!Thread…;Modeled;Length;+Length (mm);=8;Apply;undo;redo",
    );
    let frame = &d.lesson.frame;
    let source = frame.window.scene.edit_source.as_ref().expect("shaft");
    let spec = source
        .objects
        .iter()
        .find_map(|o| match &o.payload {
            ferritecad_document::ObjectPayload::Thread(t) => Some(t.spec),
            _ => None,
        })
        .expect("applied thread");
    assert!(!spec.cosmetic);
    assert_eq!(spec.length_mm, Some(8.));
    assert_eq!(d.edits, 2);
    assert!(!frame.snapshot.is_empty());
    if std::env::var_os("FCAD_HANDS_EVIDENCE").is_some() {
        d.lesson.capture("partial-thread");
    }
}
