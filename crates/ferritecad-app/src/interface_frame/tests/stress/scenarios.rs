// SPDX-License-Identifier: MIT
use super::*;
use crate::sketch_mode::tests::{dragging, window};
use ferritecad_document::{Document, EndCondition, Expression};
use ferritecad_fixtures::feature_changes::{body, circular_tool, edge_addition};
use ferritecad_occt::OcctKernel;
use ferritecad_ui::{ModelEdit, PointerButton, ViewportEvent as E};

fn plate_with_features(path: &Path) -> Result<()> {
    ferritecad_fixtures::write_plate(path)?;
    let mut document = Document::open(path)?;
    let body = body(&document)?;
    let cut = circular_tool(
        &document,
        body,
        [20., 20.],
        2.,
        EndCondition::Blind {
            distance: Expression::constant(3.)?,
        },
    )?;
    document.write_changes(&cut.changes)?;
    let fillet = edge_addition(&document, body, 2, 1., false)?;
    document.write_changes(&[fillet])?;
    document.close()
}

impl WindowFrame {
    fn click(&mut self, at: egui::Pos2) {
        self.frame(vec![egui::Event::PointerMoved(at), button(at, true)], None);
        self.frame(vec![button(at, false)], None);
    }

    fn widget(&mut self, section: &'static str, label: &str) -> egui::Pos2 {
        REVEAL.set(Some(section));
        self.frame(vec![], None);
        REVEAL.set(None);
        for _ in 0..5 {
            let sample = self.frame(vec![], Some(label));
            if let Some(&at) = sample.targets.first() {
                return at;
            }
        }
        panic!("expected {label} in {section}")
    }

    fn sweep(&mut self, id: ObjectId) {
        window::enter(&mut self.window, id, ModelEdit::EditExtrude);
        assert!(self.window.creates.sketch.sweeps.active());
    }

    fn distance(&mut self, feature: ObjectId, height: usize) {
        self.sweep(feature);
        self.widget("sweep distance", "Distance (mm)");
        let at = (0..24)
            .find_map(|_| {
                DISTANCE.set(None);
                self.frame(vec![], None);
                DISTANCE.get()
            })
            .expect("visible distance field");
        self.click(at);
        self.frame(
            vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                },
                egui::Event::Text(height.to_string()),
            ],
            None,
        );
        let apply = self.widget("sweep actions", "Apply");
        self.click(apply);
        let request = self
            .window
            .creates
            .sketch
            .sweeps
            .take_request()
            .expect("Apply requests edit");
        self.publish(request.expected, request.changes);
        assert_eq!(
            self.window
                .scene
                .edit_source
                .as_ref()
                .expect("published facts")
                .expression_slot(feature, ExpressionSlot::ExtrudeDistance)
                .expect("accepted distance")
                .expression
                .value(),
            height as f64
        );
    }

    fn extrusions(&self) -> Vec<ObjectId> {
        self.window
            .scene
            .edit_source
            .as_ref()
            .expect("shown source")
            .expression_slots
            .iter()
            .filter(|s| s.slot == ExpressionSlot::ExtrudeDistance && s.refusal.is_none())
            .map(|s| s.object)
            .collect()
    }

    fn point_at_centre(&mut self) {
        let w = &mut self.window;
        let gpu = w.gpu.as_mut().expect("device");
        let camera = w.input.camera();
        assert!(camera.is_drawable());
        gpu.renderer
            .pointer_hit(
                &gpu.picture,
                camera,
                &w.scene.visibility,
                camera.width() / 2,
                camera.height() / 2,
                2.,
            )
            .expect("pointer readback");
    }

    fn camera_cycle(&mut self, i: usize) {
        let sign = if i.is_multiple_of(2) { 1. } else { -1. };
        let size = if sign > 0. {
            (1920, 1280)
        } else {
            (1840, 1200)
        };
        self.window.gpu.as_mut().expect("device").resize(size);
        self.window.input.resize(size.0, size.1);
        self.frame(vec![], None);
        let w = &mut self.window;
        if i % 10 == 1 {
            w.input
                .frame(self.snapshot.bounds().expect("plate bounds"))
                .expect("fit the plate before the next group of gestures");
        }
        let region = w.input.region();
        let (cx, cy) = (region.width() / 2, region.height() / 2);
        let (x, y) = region.window((cx as f32, cy as f32));
        for button in [PointerButton::Middle, PointerButton::Primary] {
            for event in [
                E::PointerMoved { x, y },
                E::PointerPressed(button),
                E::PointerMoved {
                    x: x + sign * 12.,
                    y: y + sign * 5.,
                },
                E::PointerReleased(button),
            ] {
                w.input.handle(event, false);
            }
        }
        w.input.handle(E::Wheel { delta: sign }, false);
        let gpu = w.gpu.as_mut().expect("device");
        let camera = w.input.camera();
        let pixels = (0..camera.height())
            .step_by(32)
            .flat_map(|y| (0..camera.width()).step_by(32).map(move |x| (x, y)));
        let (x, y, answer) = std::iter::once((cx, cy))
            .chain(pixels)
            .find_map(|(x, y)| {
                let answer = hovered_at(
                    gpu.renderer
                        .pointer_hit(&gpu.picture, camera, &w.scene.visibility, x, y, 2.)
                        .expect("entity readback"),
                );
                matches!(answer, Hovered::Face(_)).then_some((x, y, answer))
            })
            .expect("the rendered plate has a visible face");
        let (wx, wy) = region.window((x as f32, y as f32));
        w.input.handle(E::PointerMoved { x: wx, y: wy }, false);
        assert_eq!(
            hover_request(None, false, w.input.take_hover()),
            HoverRequest::Pixel(x as f32, y as f32)
        );
        hover(&mut w.scene.hovered, gpu.picture.snapshot(), answer);
        self.frame(vec![], None);
        std::thread::sleep(Duration::from_millis(600));
    }
}

fn step_file(destination: &Path) {
    use ferritecad_jobs::{Existing, ImportStepRequest, StepImportOutcome, import_step_document};
    let step = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/step/interoperability/c3d-ap203-complex-assembly.stp");
    let imported = import_step_document(
        &ImportStepRequest {
            source: &step,
            destination,
            name: None,
            existing: Existing::Keep {
                advice: "choose a new file",
            },
        },
        OcctKernel::new,
        OcctKernel::import_step,
        &OperationContext::default(),
    )
    .expect("STEP import");
    assert!(matches!(imported, StepImportOutcome::Published(_)));
}

pub(super) fn run(case: &str, dir: &Path, f: &mut WindowFrame, log: &mut Measurements) {
    let file = dir.join("plate.fcad");
    match case {
        "open-close" => {
            plate_with_features(&file).expect("plate with Cut and Fillet");
            log.cycles(f, 2000, |f, _| {
                f.open_native(&file);
                f.frame(vec![], None);
                f.point_at_centre();
                assert!(!f.window.scene.catalogue.is_empty());
                f.close_active();
            });
        }
        "tabs" => {
            for i in 0..8 {
                let path = dir.join(format!("plate-{i}.fcad"));
                crate::sessions::tests::tabs::plate(&path, 5. + f64::from(i));
                f.open_native(&path);
                f.frame(vec![], None);
            }
            let tabs = f.window.tabs.order().to_vec();
            assert_eq!(tabs.len(), 8);
            log.cycles(f, 2000, |f, i| {
                f.window.switch(tabs[(i - 1) % tabs.len()]);
                f.frame(vec![], None);
                f.point_at_centre();
            });
        }
        "step" => log.cycles(f, 200, |f, _| {
            step_file(&file);
            f.open_native(&file);
            f.frame(vec![], None);
            f.close_active();
            std::fs::remove_file(&file).expect("remove external import after closing it");
        }),
        "history" => {
            ferritecad_fixtures::write_plate(&file).expect("plate");
            f.open_native(&file);
            let feature = f.extrusions()[0];
            log.cycles(f, 2000, |f, i| {
                f.distance(feature, 11 + i % 2);
                f.frame(vec![], None);
            });
            let mut counts = [0; 2];
            for (n, undo) in [true, false].into_iter().enumerate() {
                while if undo {
                    f.window.sessions.can_undo()
                } else {
                    f.window.sessions.can_redo()
                } {
                    platform::pooled(|| {
                        f.window.step(undo);
                        f.frame(vec![], None);
                        f.settle();
                    });
                    counts[n] += 1;
                    log.sample(f, if undo { "undo" } else { "redo" }, counts[n]);
                }
            }
            assert!(counts[0] > 0);
            assert_eq!(counts[0], counts[1]);
        }
        "preview" => {
            ferritecad_fixtures::write_plate(&file).expect("plate");
            f.open_native(&file);
            log.cycles(f, 200, |f, i| {
                let w = &mut f.window;
                let (id, step) =
                    crate::sessions::preview::tests::prepared(w, 11. + (i % 10) as f64);
                let gpu = w.gpu.as_mut().expect("device");
                let picture = w
                    .sessions
                    .finish_preview(id, step, |scene| {
                        gpu.renderer
                            .prepare_keyed(Arc::new(scene.snapshot.clone()), &scene.mesh_keys)
                    })
                    .expect("candidate");
                assert_ne!(picture.snapshot(), gpu.picture.snapshot());
                drop(picture);
                w.sessions.cancel_preview();
                assert!(!w.sessions.dirty());
                f.frame(vec![], None);
            });
        }
        "viewport" => {
            ferritecad_fixtures::write_plate(&file).expect("plate");
            f.open_native(&file);
            log.cycles(f, 200, WindowFrame::camera_cycle);
            let (buffers, textures) = memory::live_resources();
            f.window
                .gpu
                .as_mut()
                .expect("device")
                .renderer
                .release_targets();
            f.settle();
            // The plain target releases multisample colour, resolved colour and
            // depth, plus pointer depth, IDs and the staging buffer.
            assert_eq!(memory::live_resources(), (buffers - 1, textures - 5));
            log.sample(f, "minimised", 0);
        }
        "sketch" => {
            let (drawing, end) = dragging::measured_drawing();
            f.open_native(&drawing.path);
            f.frame(vec![], None);
            f.window
                .input
                .frame(([-20., -20., -20.], [20., 20., 20.]))
                .expect("frame sketch");
            window::enter(&mut f.window, drawing.sketch, ModelEdit::Sketch);
            f.frame(vec![], None);
            log.cycles(f, 2000, |f, i| {
                dragging::measured_drag(&mut f.window, end, if i % 2 == 0 { 8. } else { 15. });
                f.frame(vec![], None);
            });
        }
        "exports" => {
            ferritecad_fixtures::write_plate(&file).expect("plate");
            f.open_native(&file);
            let body = body(&Document::open(&file).expect("document")).expect("body");
            let stl = dir.join("plate.stl");
            let fbx = dir.join("plate.fbx");
            log.cycles(f, 2000, |f, _| {
                let lease = f.window.sessions.export_source().expect("accepted source");
                let intent = exports::StlIntent {
                    print: None,
                    document: lease.path().into(),
                    alias: file.clone(),
                    bodies: vec![body],
                    separate: false,
                    params: Default::default(),
                    lease: Some(lease),
                };
                std::thread::scope(|scope| {
                    scope
                        .spawn(|| {
                            let ctx = OperationContext::default();
                            let mesh =
                                exports::run_stl_export(&intent, &stl, true, &ctx).expect("STL");
                            assert!(mesh.triangles > 0);
                            exports::run_export(&intent.document, &fbx, true, &ctx).expect("FBX");
                            assert!(fbx.metadata().expect("published FBX").len() > 0);
                        })
                        .join()
                        .expect("export worker")
                });
                f.frame(vec![], None);
            });
        }
        "corpus" => {
            let path = frame_bodies(dir, 1000, false).expect("1000 bodies");
            f.open_native(&path);
            let ids = f.extrusions();
            assert_eq!(ids.len(), 1000);
            let version = window::version(&f.window);
            log.cycles(f, 2000, |f, i| {
                f.sweep(ids[(i * 97) % ids.len()]);
                let cancel = f.widget("sweep actions", "Cancel");
                f.click(cancel);
                assert!(!f.window.creates.sketch.sweeps.active());
                assert_eq!(window::version(&f.window), version);
            });
        }
        other => panic!("unknown scenario {other}"),
    }
}
