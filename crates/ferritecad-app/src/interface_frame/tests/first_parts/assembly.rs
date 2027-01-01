// SPDX-License-Identifier: MIT
//! Read-only window display and Russian/English Model tree verification for assemblies (PR 1).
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

fn create_demo_assembly(dir: &Path) -> PathBuf {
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
    let asm_path = create_demo_assembly(lesson.files.path());

    let error = ferritecad_jobs::drawing::prepare(
        &asm_path,
        &Default::default(),
        OcctKernel::new,
        &OperationContext::default(),
    )
    .expect_err("whole assembly drawing");
    let message = crate::exports::drawing::drawing_error(&error);
    assert_eq!(message.as_str(Language::English), error.to_string());
    assert!(message.as_str(Language::Russian).contains("сборки"));
    let mut assembly = Document::open_read_only(&asm_path)
        .expect("assembly document")
        .assembly()
        .expect("assembly document")
        .expect("assembly document");
    for kind in [
        MateKind::Rigid,
        MateKind::Slider,
        MateKind::Revolute,
        MateKind::Cylindrical,
        MateKind::Planar,
    ] {
        assembly.mates[0].kind = kind;
        let mut tree = ferritecad_document::ModelTree::project(&[], &[]);
        tree.append_assembly(&assembly, &Default::default());
        for row in &tree.rows {
            let translated =
                crate::language::phrases::model_tree_note(Language::Russian, &row.note);
            assert_ne!(translated, row.note);
            assert!(!translated.contains("DOF"), "{translated}");
        }
    }
    assembly.mates.clear();
    let mut tree = ferritecad_document::ModelTree::project(&[], &[]);
    tree.append_assembly(&assembly, &Default::default());
    assert!(tree.rows.iter().any(|row| {
        crate::language::phrases::model_tree_note(Language::Russian, &row.note)
            .contains("не закреплён")
    }));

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
    lesson.capture("assembly-ru");
}
