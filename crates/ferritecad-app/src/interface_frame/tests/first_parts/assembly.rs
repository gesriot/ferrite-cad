// SPDX-License-Identifier: MIT
//! Assembly workflows with real window widgets and depth-tested picks.
use super::*;
use ferritecad_document::{
    AssemblyEdit, AssemblyMate, DatumPlane, Document, EditChange, EndCondition, EntityKind,
    EntityReference, Expression, FeatureAddition, MateAnchor, MateEnd, MateKind, Point2,
    ReferenceMeaning, Selection, Sketch, SketchCurve, SketchGeometry, SolidOperation,
};
use ferritecad_eval::rebuild_cold;
use ferritecad_jobs::prepare_external_part;
use ferritecad_kernel::{AnalyticEdge, GeometryKernel, OperationContext, SubShapeKind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ObjectId, OccurrenceId, StableEntityId, Transform, Vec3};
use ferritecad_ui::{Language, LanguagePreference};

fn create_demo_assembly(dir: &Path, assembled: bool) -> PathBuf {
    // 1. External screw.fcad
    let screw_path = dir.join("screw.fcad");
    let mut sdoc = Document::create(&screw_path).expect("screw.fcad");
    let sp = ObjectId::new();
    let ss = ObjectId::new();
    let se = ObjectId::new();
    let sb = ObjectId::new();
    let hs = ObjectId::new();
    let he = ObjectId::new();
    sdoc.write_changes(&[
        EditChange::AddDatumPlane {
            object: sp,
            name: Some("Screw Plane".into()),
            plane: DatumPlane::Fixed {
                placement: Transform::IDENTITY,
            },
        },
        EditChange::AddSketch {
            object: ss,
            name: Some("Shank Sketch".into()),
            sketch: Sketch {
                plane: sp,
                curves: vec![SketchCurve {
                    id: StableEntityId::new(),
                    construction: false,
                    projection: None,
                    geometry: SketchGeometry::Circle {
                        center: Point2::new(0.0, 0.0).expect("test value"),
                        radius: 2.5,
                    },
                }],
                constraints: Vec::new(),
            },
        },
        EditChange::AddBody {
            object: sb,
            name: Some("M5 Screw".into()),
            feature_object: se,
            feature_name: Some("Shank".into()),
            feature: FeatureAddition::Extrude {
                profile: ss,
                regions: Vec::new(),
                end_condition: EndCondition::Blind {
                    distance: Expression::constant(12.0).expect("test value"),
                },
                reversed: false,
                operation: SolidOperation::NewBody,
            },
        },
        EditChange::AddSketch {
            object: hs,
            name: Some("Head Sketch".into()),
            sketch: Sketch {
                plane: sp,
                curves: vec![SketchCurve {
                    id: StableEntityId::new(),
                    construction: false,
                    projection: None,
                    geometry: SketchGeometry::Circle {
                        center: Point2::new(0.0, 0.0).expect("test value"),
                        radius: 4.5,
                    },
                }],
                constraints: Vec::new(),
            },
        },
        EditChange::AddFeature {
            object: he,
            body: sb,
            name: Some("Head".into()),
            feature: FeatureAddition::Extrude {
                profile: hs,
                regions: Vec::new(),
                end_condition: EndCondition::Blind {
                    distance: Expression::constant(3.0).expect("test value"),
                },
                reversed: true,
                operation: SolidOperation::Add,
            },
        },
    ])
    .expect("screw geometry");

    let mut kernel = OcctKernel::new().expect("occt");
    let ctx = OperationContext::default();
    let sbuilt = rebuild_cold(&sdoc, &mut kernel, &ctx).expect("rebuild screw");
    let shoulder = sbuilt
        .topology()
        .feature(he)
        .expect("test value")
        .bindings
        .iter()
        .find_map(|(name, handles)| {
            if name.kind != SubShapeKind::Edge || handles.len() != 1 {
                return None;
            }
            let h = *handles.first().expect("test value");
            match kernel.analytic_edge(h).ok()? {
                AnalyticEdge {
                    circle: Some(circle),
                    ..
                } if circle.center.z.abs() < 1e-3 && (circle.radius - 2.5).abs() < 1e-3 => {
                    Some(EntityReference::new(ReferenceMeaning {
                        producer: sbuilt.topology().producer(&name.digest)?,
                        kind: EntityKind::Edge,
                        digest: name.digest,
                        selection: Selection::One,
                    }))
                }
                _ => None,
            }
        })
        .expect("screw shoulder circle");
    sbuilt.release_all(&mut kernel);
    sdoc.close().expect("close screw");

    // 2. Box + Lid + 4 screws assembly
    let asm_path = dir.join("enclosure.fcad");
    let mut doc = Document::create(&asm_path).expect("enclosure.fcad");
    let rect = |w: f64, d: f64| {
        let (x0, x1, y0, y1) = (-w / 2.0, w / 2.0, -d / 2.0, d / 2.0);
        let seg = |ax, ay, bx, by| SketchCurve {
            id: StableEntityId::new(),
            construction: false,
            projection: None,
            geometry: SketchGeometry::Line {
                start: Point2::new(ax, ay).expect("test value"),
                end: Point2::new(bx, by).expect("test value"),
            },
        };
        vec![
            seg(x0, y0, x1, y0),
            seg(x1, y0, x1, y1),
            seg(x1, y1, x0, y1),
            seg(x0, y1, x0, y0),
        ]
    };
    let (bp, bs, be, bb) = (
        ObjectId::new(),
        ObjectId::new(),
        ObjectId::new(),
        ObjectId::new(),
    );
    let (lp, ls, le, lb) = (
        ObjectId::new(),
        ObjectId::new(),
        ObjectId::new(),
        ObjectId::new(),
    );
    let (hs_lid, hc_lid) = (ObjectId::new(), ObjectId::new());
    let corners = [(-22.0, -12.0), (22.0, -12.0), (22.0, 12.0), (-22.0, 12.0)];
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: bp,
            name: Some("Box Plane".into()),
            plane: DatumPlane::Fixed {
                placement: Transform::IDENTITY,
            },
        },
        EditChange::AddSketch {
            object: bs,
            name: Some("Box Sketch".into()),
            sketch: Sketch {
                plane: bp,
                curves: rect(60.0, 40.0),
                constraints: Vec::new(),
            },
        },
        EditChange::AddBody {
            object: bb,
            name: Some("Box".into()),
            feature_object: be,
            feature_name: Some("Box Extrude".into()),
            feature: FeatureAddition::Extrude {
                profile: bs,
                regions: Vec::new(),
                end_condition: EndCondition::Blind {
                    distance: Expression::constant(28.0).expect("test value"),
                },
                reversed: false,
                operation: SolidOperation::NewBody,
            },
        },
        EditChange::AddDatumPlane {
            object: lp,
            name: Some("Lid Plane".into()),
            plane: DatumPlane::Fixed {
                placement: Transform::IDENTITY,
            },
        },
        EditChange::AddSketch {
            object: ls,
            name: Some("Lid Sketch".into()),
            sketch: Sketch {
                plane: lp,
                curves: rect(60.0, 40.0),
                constraints: Vec::new(),
            },
        },
        EditChange::AddBody {
            object: lb,
            name: Some("Lid".into()),
            feature_object: le,
            feature_name: Some("Lid Extrude".into()),
            feature: FeatureAddition::Extrude {
                profile: ls,
                regions: Vec::new(),
                end_condition: EndCondition::Blind {
                    distance: Expression::constant(5.0).expect("test value"),
                },
                reversed: false,
                operation: SolidOperation::NewBody,
            },
        },
        EditChange::AddSketch {
            object: hs_lid,
            name: Some("Lid Holes Sketch".into()),
            sketch: Sketch {
                plane: lp,
                curves: corners
                    .iter()
                    .map(|&(x, y)| SketchCurve {
                        id: StableEntityId::new(),
                        construction: false,
                        projection: None,
                        geometry: SketchGeometry::Circle {
                            center: Point2::new(x, y).expect("test value"),
                            radius: 2.5,
                        },
                    })
                    .collect(),
                constraints: Vec::new(),
            },
        },
        EditChange::AddFeature {
            object: hc_lid,
            body: lb,
            name: Some("Lid Holes".into()),
            feature: FeatureAddition::Extrude {
                profile: hs_lid,
                regions: Vec::new(),
                end_condition: EndCondition::Blind {
                    distance: Expression::constant(5.0).expect("test value"),
                },
                reversed: false,
                operation: SolidOperation::Cut,
            },
        },
    ])
    .expect("box + lid");

    if !assembled {
        doc.close().expect("close stock");
        return asm_path;
    }
    let base = rebuild_cold(&doc, &mut kernel, &ctx).expect("rebuild");
    let find_face = |feat: ObjectId, dir: Vec3, proj: f64, k: &mut OcctKernel| {
        base.topology()
            .feature(feat)
            .expect("test value")
            .bindings
            .iter()
            .find_map(|(name, handles)| {
                if name.kind != SubShapeKind::Face || handles.len() != 1 {
                    return None;
                }
                let p = k
                    .support_plane(&[*handles.first().expect("test value")], &ctx)
                    .ok()?;
                let d = p.normal().dot(dir);
                let pr = p.point().x * dir.x + p.point().y * dir.y + p.point().z * dir.z;
                if d > 0.999 && (pr - proj).abs() < 1e-3 {
                    Some(EntityReference::new(ReferenceMeaning {
                        producer: base.topology().producer(&name.digest)?,
                        kind: EntityKind::Face,
                        digest: name.digest,
                        selection: Selection::One,
                    }))
                } else {
                    None
                }
            })
            .expect("face")
    };
    let box_top = find_face(be, Vec3::Z, 28.0, &mut kernel);
    let lid_bot = find_face(
        hc_lid,
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: -1.0,
        },
        0.0,
        &mut kernel,
    );
    let hole_edges: Vec<EntityReference> = corners
        .iter()
        .map(|&(cx, cy)| {
            base.topology()
                .feature(hc_lid)
                .expect("test value")
                .bindings
                .iter()
                .find_map(|(name, handles)| {
                    if name.kind != SubShapeKind::Edge || handles.len() != 1 {
                        return None;
                    }
                    match kernel
                        .analytic_edge(*handles.first().expect("test value"))
                        .ok()?
                    {
                        AnalyticEdge {
                            circle: Some(circle),
                            ..
                        } if (circle.center.x - cx).abs() < 1e-3
                            && (circle.center.y - cy).abs() < 1e-3
                            && (circle.center.z - 5.0).abs() < 1e-3
                            && (circle.radius - 2.5).abs() < 1e-3 =>
                        {
                            Some(EntityReference::new(ReferenceMeaning {
                                producer: base.topology().producer(&name.digest)?,
                                kind: EntityKind::Edge,
                                digest: name.digest,
                                selection: Selection::One,
                            }))
                        }
                        _ => None,
                    }
                })
                .expect("hole edge")
        })
        .collect();
    base.release_all(&mut kernel);

    let asm_id = ObjectId::new();
    let (c_box, c_lid, c_screw) = (ObjectId::new(), ObjectId::new(), ObjectId::new());
    let (i_box, i_lid) = (OccurrenceId::new(), OccurrenceId::new());
    let screw_in = prepare_external_part(&screw_path, None).expect("screw");
    let mut changes = vec![
        EditChange::Assembly(Box::new(AssemblyEdit::RenameAssembly {
            id: asm_id,
            name: "Enclosure".into(),
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddLocalComponent {
            id: c_box,
            name: Some("Box".into()),
            body: bb,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddLocalComponent {
            id: c_lid,
            name: Some("Lid".into()),
            body: lb,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddExternalComponent {
            id: c_screw,
            name: Some("M5 Screw".into()),
            part: Box::new(screw_in),
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id: i_box,
            component: c_box,
            name: Some("Box 1".into()),
            placement: Transform::IDENTITY,
            grounded: true,
            visible: true,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id: i_lid,
            component: c_lid,
            name: Some("Lid 1".into()),
            placement: Transform::IDENTITY,
            grounded: false,
            visible: true,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddMate {
            mate: Box::new(AssemblyMate {
                id: ObjectId::new(),
                name: "Lid on Box".into(),
                kind: MateKind::Rigid,
                first: MateEnd {
                    instance: i_box,
                    anchor: MateAnchor::Face { entity: box_top },
                },
                second: MateEnd {
                    instance: i_lid,
                    anchor: MateAnchor::Face { entity: lid_bot },
                },
                offset_mm: 2.0,
                slide_x_mm: 0.0,
                slide_y_mm: 0.0,
                angle_rad: 0.0,
                flipped: false,
                linear_limits: None,
                angular_limits: None,
            }),
        })),
    ];
    for (idx, edge) in hole_edges.into_iter().enumerate() {
        let isc = OccurrenceId::new();
        changes.push(EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id: isc,
            component: c_screw,
            name: Some(format!("Screw {}", idx + 1)),
            placement: Transform::IDENTITY,
            grounded: false,
            visible: true,
        })));
        changes.push(EditChange::Assembly(Box::new(AssemblyEdit::AddMate {
            mate: Box::new(AssemblyMate {
                id: ObjectId::new(),
                name: format!("Screw {} Mate", idx + 1),
                kind: MateKind::Rigid,
                first: MateEnd {
                    instance: i_lid,
                    anchor: MateAnchor::CircleCenter { entity: edge },
                },
                second: MateEnd {
                    instance: isc,
                    anchor: MateAnchor::CircleCenter { entity: shoulder },
                },
                offset_mm: 0.0,
                slide_x_mm: 0.0,
                slide_y_mm: 0.0,
                angle_rad: 0.0,
                flipped: false,
                linear_limits: None,
                angular_limits: None,
            }),
        })));
    }
    doc.write_changes(&changes).expect("write assembly");
    doc.close().expect("close");
    asm_path
}

#[test]
fn assembly_window_displays_model_tree_and_3d_scene_in_en_and_ru() {
    let Some(mut lesson) = Lesson::new() else {
        return;
    };
    let asm_path = create_demo_assembly(lesson.files.path(), true);

    // Open assembly through the real window loader!
    let (scene, tab) = sessions::open_for_view(
        lesson.frame.window.private.path(),
        &asm_path,
        &OperationContext::default(),
    )
    .expect("open assembly for view");
    assert_eq!(scene.snapshot.meshes().len(), 3);
    assert_eq!(scene.snapshot.draws().len(), 6);
    let path = tab.current().path().to_owned();
    lesson.frame.snapshot = install(
        &mut lesson.frame.window,
        &path,
        scene,
        sessions::Bind::Open(Box::new(tab)),
    );
    frame_scene(
        &lesson.frame.window.scene.visibility,
        &lesson.frame.snapshot,
        &mut lesson.frame.window.input,
    )
    .expect("frame assembly");

    // 1. English window check & screenshot.
    Language::configure(
        &lesson.frame.ctx,
        LanguagePreference::English,
        Language::English,
    );
    lesson.settle();
    let en_texts: Vec<String> = lesson
        .visible()
        .into_iter()
        .map(|(t, _)| t.to_owned())
        .collect();
    assert!(
        en_texts.iter().any(|t| t == "Enclosure · Assembly"),
        "expected Assembly row 'Enclosure · Assembly' in EN tree: {en_texts:?}"
    );
    assert!(
        en_texts.iter().any(|t| t == "Box 1 · Instance"),
        "expected 'Box 1 · Instance' row in EN tree: {en_texts:?}"
    );
    assert!(
        en_texts.iter().any(|t| t == "Lid on Box · Mate"),
        "expected 'Lid on Box · Mate' row in EN tree: {en_texts:?}"
    );
    // Click on Enclosure row (read-only: must not crash and must not show broken form).
    let enc_rect = lesson.rect("Enclosure · Assembly");
    lesson.click(enc_rect);
    lesson.settle();
    lesson.capture("assembly-en");

    // 2. Russian window check & screenshot.
    Language::configure(
        &lesson.frame.ctx,
        LanguagePreference::Russian,
        Language::Russian,
    );
    lesson.settle();
    let ru_texts: Vec<String> = lesson
        .visible()
        .into_iter()
        .map(|(t, _)| t.to_owned())
        .collect();
    assert!(
        ru_texts.iter().any(|t| t == "Enclosure · Сборка"),
        "expected 'Enclosure · Сборка' in RU tree: {ru_texts:?}"
    );
    assert!(
        ru_texts.iter().any(|t| t == "Box 1 · Экземпляр"),
        "expected 'Box 1 · Экземпляр' in RU tree: {ru_texts:?}"
    );
    assert!(
        ru_texts.iter().any(|t| t == "Lid on Box · Сопряжение"),
        "expected 'Lid on Box · Сопряжение' in RU tree: {ru_texts:?}"
    );
    assert!(
        !ru_texts.iter().any(|t| t.contains("Соединение")),
        "Mate must be translated as 'Сопряжение', never 'Соединение': {ru_texts:?}"
    );
    lesson.click(lesson.rect("Сборка"));
    lesson.settle();
    assert!(lesson.frame.window.creates.sketch.assembly.tab);
    lesson.capture("assembly-ru");
}

impl Lesson {
    fn assembly_tool(&mut self, tool: &str) {
        self.settle();
        let rect = self
            .frame
            .ctx
            .data(|d| d.get_temp(egui::Id::new(("top button", tool))))
            .unwrap_or_else(|| panic!("no tool {tool}"));
        self.click(rect);
        self.settle();
    }
    fn assembly_pick(&mut self, point: [f64; 3], preview: bool) {
        let w = &mut self.frame.window;
        let model = self
            .renderer
            .prepare(self.frame.snapshot.clone())
            .expect("prepare");
        let [x, y] = w.input.camera().project_point(point).expect("project");
        let (hit, draw) = self
            .renderer
            .placed_hit(
                &model,
                w.input.camera(),
                &w.scene.visibility,
                x.round() as u32,
                y.round() as u32,
                1.,
            )
            .expect("sample");
        let s = &self.frame.snapshot;
        let picked = selection_at(hit, s, &w.scene.faces, &w.scene.edges, &w.scene.vertices);
        let id = draw.and_then(|d| w.scene.faces.occurrence(d, s));
        let editor = &mut w.creates.sketch.assembly;
        assert!(editor.mating(), "expected Mate at {point:?}");
        assert!(
            editor.hover(id, &picked),
            "unnamed pick {point:?} {hit:?} {picked:?} {draw:?}"
        );
        if preview {
            let request = self
                .compose(vec![], SIZE, None)
                .preview
                .expect("hover preview");
            assert!(
                matches!(request.changes.last(), Some(EditChange::Assembly(a)) if matches!(a.as_ref(),AssemblyEdit::AddMate{..}))
            );
            let sessions = &mut self.frame.window.sessions;
            let (address, result) = sessions::preview::tests::receive(sessions, request);
            let preview = sessions
                .finish_preview(address, result, |s| Ok(s.snapshot.clone()))
                .expect("solved preview");
            let accepted = std::mem::replace(&mut self.frame.snapshot, Arc::new(preview));
            self.capture("assembly-pair");
            self.frame.snapshot = accepted;
        }
        let w = &mut self.frame.window;
        assert!(w.creates.sketch.assembly.pick(
            &w.scene,
            draw,
            &picked,
            &self.frame.snapshot,
            w.tabs.model_navigation(w.sessions.tab()),
            &self.frame.ctx
        ));
        self.clicks += 1;
        self.settle();
    }
    fn assembly_look(&mut self, button: &str) {
        let rect = self
            .frame
            .ctx
            .data(|d| d.get_temp(egui::Id::new(("view control", button))))
            .expect("view control");
        self.click(rect);
        self.frame.frame_number += 12;
        self.settle();
    }
    fn assembly_source(&self) -> &crate::sketch_facts::Source {
        self.frame
            .window
            .scene
            .edit_source
            .as_ref()
            .expect("assembly facts")
    }
    fn open_stock(&mut self) {
        let file = create_demo_assembly(self.files.path(), false);
        let w = &mut self.frame.window;
        let (scene, tab) =
            sessions::open_for_view(w.private.path(), &file, &OperationContext::default())
                .expect("stock");
        let path = tab.current().path().to_owned();
        self.frame.snapshot = install(w, &path, scene, sessions::Bind::Open(Box::new(tab)));
        self.settle();
        self.click(self.rect("Assembly"));
        for label in ["Box", "Lid"] {
            self.assembly_tool("Insert");
            self.click(self.rect(label));
            self.settle();
        }
        let a = self.assembly_source().assembly.as_ref().expect("inserted");
        assert_eq!(a.instances.len(), 2);
        assert!(a.instances[0].grounded);
        assert_eq!(a.instances[1].placement.rows()[0][3], 70.);
    }
}

#[test]
fn assembly_window_box_lid_four_screws_in_under_25_clicks() {
    let Some(mut l) = Lesson::new() else { return };
    l.open_stock();
    l.assembly_tool("Mate");
    l.assembly_pick([0., 0., 28.], false);
    l.assembly_look("View along Z");
    l.assembly_look("View along Z");
    l.assembly_pick([70., 0., 0.], true);
    let s = l.assembly_source();
    let a = s.assembly.as_ref().expect("assembly");
    assert_eq!(a.mates.len(), 1);
    assert!((s.instance_world[&a.instances[1].id].rows()[2][3] - 28.).abs() < 1e-9);
    l.assembly_look("Isometric view");
    l.frame
        .window
        .creates
        .sketch
        .assembly
        .drop_part(l.files.path().join("screw.fcad"));
    l.clicks += 1;
    l.settle();
    l.assembly_tool("Mate");
    l.assembly_pick([22., -14.5, 33.], false);
    l.assembly_pick([70., -2.5, 0.], true);
    l.assembly_look("View along Z");
    for (x, y) in [(-22., -12.), (-22., 12.), (22., 12.)] {
        l.assembly_tool("Repeat mate");
        l.assembly_pick([x, y - 2.5, 33.], true);
    }
    l.assembly_look("Isometric view");
    let s = l.assembly_source();
    let asm = s.assembly.as_ref().expect("assembly");
    assert_eq!((asm.instances.len(), asm.mates.len()), (6, 5));
    assert_eq!(l.frame.snapshot.meshes().len(), 3);
    let mut centres = Vec::new();
    for i in &asm.instances[2..] {
        let t = s.instance_world[&i.id];
        assert!(
            (t.rows()[2][3] - 33.).abs() < 1e-9 && t.rows()[2][2] < -0.99999999,
            "{t:?}"
        );
        let (x, y) = (t.rows()[0][3], t.rows()[1][3]);
        assert!((x.abs() - 22.).abs() < 1e-9 && (y.abs() - 12.).abs() < 1e-9);
        assert!(!centres.contains(&(x, y)));
        centres.push((x, y));
    }
    eprintln!("Enclosure: {} clicks", l.clicks);
    assert!(l.clicks < 25);
    l.capture("assembly-finished");
}

#[test]
fn assembly_window_edit_lid_on_its_placed_face() {
    let Some(mut l) = Lesson::new() else { return };
    l.open_stock();
    l.assembly_tool("Move");
    l.capture("assembly-arrows");
    let arrow = l
        .frame
        .ctx
        .data(|d| d.get_temp(egui::Id::new(("instance axis", "Z"))))
        .expect("Z arrow");
    l.click(arrow);
    l.settle();
    let s = l.assembly_source();
    let id = s.assembly.as_ref().expect("assembly").instances[1].id;
    assert_eq!(s.instance_world[&id].rows()[2][3], 10.);
    let target = [70., 0., 15.];
    let w = &mut l.frame.window;
    let [x, y] = w.input.camera().project_point(target).expect("project");
    let model = l
        .renderer
        .prepare(l.frame.snapshot.clone())
        .expect("prepare");
    let (hit, draw) = l
        .renderer
        .placed_hit(
            &model,
            w.input.camera(),
            &w.scene.visibility,
            x.round() as u32,
            y.round() as u32,
            1.,
        )
        .expect("sample");
    let s = &l.frame.snapshot;
    w.scene.selection = selection_at(hit, s, &w.scene.faces, &w.scene.edges, &w.scene.vertices);
    assert!(matches!(
        w.scene.selection,
        ferritecad_scene::Selection::Face(_)
    ));
    assert!(w.creates.sketch.assembly.pick(
        &w.scene,
        draw,
        &w.scene.selection,
        s,
        w.tabs.model_navigation(w.sessions.tab()),
        &l.frame.ctx
    ));
    let tab = l
        .visible()
        .iter()
        .find(|(label, r)| *label == "Model" && r.top() < 75.)
        .expect("Model tab")
        .1;
    l.click(tab);
    l.assembly_tool("Hole…");
    let w = &l.frame.window;
    let s = &l.frame.snapshot;
    assert!(w.creates.sketch.viewport.active(), "{:?}", l.visible());
    let (local, draw) = w
        .creates
        .sketch
        .assembly
        .view(&w.scene, s)
        .expect("view")
        .expect("in place");
    let picture = s.editing_view(&local, draw).expect("editing");
    assert_eq!(picture.draws()[draw].transform[12..15], [0., 0., 0.]);
    assert_ne!(picture.draws()[0].colour, s.draws()[0].colour);
    l.capture("assembly-edit");
}

#[test]
fn assembly_window_double_click_focus_return_ground_and_flip() {
    let Some(mut l) = Lesson::new() else { return };
    l.open_stock();
    // Keep the preceding Insert click outside the triple-click interval.
    l.frame.frame_number += 60;
    let lid = l.rect("Lid 1 · Instance");
    l.click(lid);
    l.click(lid);
    l.settle();
    assert!(l.frame.window.creates.sketch.assembly.focused());
    l.capture("assembly-focus");
    l.click(l.rect("Return to assembly"));
    l.settle();
    assert!(!l.frame.window.creates.sketch.assembly.focused());
    for expected in [true, false] {
        l.assembly_tool("Ground");
        assert_eq!(
            l.assembly_source()
                .assembly
                .as_ref()
                .expect("assembly")
                .instances[1]
                .grounded,
            expected
        );
    }
    l.assembly_tool("Mate");
    l.assembly_pick([0., 0., 28.], false);
    l.assembly_tool("Flip");
    l.assembly_pick([70., 0., 5.], false);
    let s = l.assembly_source();
    let a = s.assembly.as_ref().expect("assembly");
    assert!(a.mates[0].flipped);
    assert!((s.instance_world[&a.instances[1].id].rows()[2][3] - 23.).abs() < 1e-9);
}

#[test]
fn assembly_window_drag_moves_only_the_selected_duplicate() {
    let Some(mut l) = Lesson::new() else { return };
    l.open_stock();
    l.assembly_tool("Duplicate");
    let before = l.assembly_source().instance_world.clone();
    let a = l.assembly_source().assembly.as_ref().expect("assembly");
    let id = a.instances[2].id;
    assert_eq!(a.instances[2].component, a.instances[1].component);
    l.assembly_tool("Move");
    let arrow: Rect = l
        .frame
        .ctx
        .data(|d| d.get_temp(egui::Id::new(("instance axis", "Z"))))
        .expect("Z arrow");
    let at = arrow.center();
    let to = at - egui::vec2(0., 40.);
    l.send(vec![Event::PointerMoved(at)]);
    l.send(vec![button(at, true)]);
    l.send(vec![Event::PointerMoved(to)]);
    l.send(vec![button(to, false)]);
    l.settle();
    let after = &l.assembly_source().instance_world;
    for (which, t) in before {
        if which == id {
            assert!(after[&which].rows()[2][3] > t.rows()[2][3]);
        } else {
            assert_eq!(after[&which], t);
        }
    }
    assert_eq!(l.frame.snapshot.meshes().len(), 2);
}
