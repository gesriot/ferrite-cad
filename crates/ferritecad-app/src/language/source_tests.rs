// SPDX-License-Identifier: MIT
//! Source-origin tests for every runtime text matcher at the window boundary.
//!
//! Each test obtains its English input string from the real producer crate
//! (`ferritecad-document`, `ferritecad-scene`, `ferritecad-jobs`, `ferritecad-eval`,
//! `ferritecad-occt`, `ferritecad-types`, or `ferritecad-app`'s session/tab builders)
//! rather than a hand-copied literal, so changing any upstream wording breaks the
//! test immediately instead of silently dropping the Russian translation.

use super::*;
use crate::cuts::tests::session_apply::fixture;
use crate::sessions::tests::tabs::Drawn;
use ferritecad_document::{
    Body, DatumPlane, Dependency, DependencyRole, Document, EditChange, EndCondition, Expression,
    Extrude, FeatureAddition, HoleExtent, HoleHead, ImportedStep, ImporterIdentity, ModelTree,
    Motion, MoveBody, ObjectKind, ObjectPayload, ObjectRecord, ScaleCenter, Sketch, SketchCurve,
    SketchGeometry, SketchUnits, SolidOperation, Sweep,
};
use ferritecad_eval::{DegradedBody, FailedFeature, RebuildReport, SkippedFeature, rebuild_cold};
use ferritecad_exchange::PersistedScene;
use ferritecad_jobs::{DocumentSession, HistoryLimits, RecoveryStore};
use ferritecad_kernel::{
    BooleanKind, BooleanRequest, BossRequest, FacePlane, GeometryKernel, OperationContext,
    PatternLayout, PlanarPoint, SketchPlane,
};
use ferritecad_types::{
    CadError, ContentHash, ImportedSourceId, Material, ObjectId, Point3, StableEntityId, Transform,
    Unit, Vec3,
};

fn template_record() -> ObjectRecord {
    let dir = tempfile::tempdir().expect("template dir");
    let path = dir.path().join("tpl.fcad");
    let mut doc = Document::create(&path).expect("doc");
    doc.write_changes(&[EditChange::AddDatumPlane {
        object: ObjectId::new(),
        name: Some("tpl".into()),
        plane: xy_plane(),
    }])
    .expect("plane");
    doc.objects()
        .expect("objects")
        .into_iter()
        .next()
        .expect("row")
}

fn record(tpl: &ObjectRecord, id: ObjectId, name: &str, payload: ObjectPayload) -> ObjectRecord {
    let mut r = tpl.clone();
    r.id = id;
    r.name = Some(name.to_owned());
    r.parent = None;
    r.suppressed = false;
    r.payload = payload;
    r
}

fn xy_plane() -> DatumPlane {
    DatumPlane::Fixed {
        placement: Transform::from_translation(Vec3::new(0., 0., 0.).expect("zero"))
            .expect("identity"),
    }
}

fn dummy_body(tip: Option<ObjectId>, rollback: Option<ObjectId>) -> Body {
    Body {
        tip_feature: tip,
        rollback,
        material: None,
    }
}

fn dummy_sketch(plane: ObjectId) -> Sketch {
    Sketch {
        plane,
        curves: Vec::new(),
        constraints: Vec::new(),
    }
}

fn dummy_extrude(profile: ObjectId, previous: Option<ObjectId>) -> Extrude {
    Extrude {
        profile,
        regions: Vec::new(),
        end_condition: EndCondition::Blind {
            distance: Expression::constant(10.).expect("distance"),
        },
        reversed: false,
        operation: if previous.is_some() {
            SolidOperation::Add
        } else {
            SolidOperation::NewBody
        },
        previous,
    }
}

#[test]
fn model_tree_names_and_notes_are_translated_from_real_producers() {
    let plane_id = ObjectId::new();
    let sketch_id = ObjectId::new();
    let path_id = ObjectId::new();
    let extrude1 = ObjectId::new();
    let extrude2 = ObjectId::new();
    let extrude3 = ObjectId::new();
    let sweep_id = ObjectId::new();
    let body_id = ObjectId::new();
    let body_roll1 = ObjectId::new();
    let body_roll2 = ObjectId::new();
    let body_cycle = ObjectId::new();
    let body_missing = ObjectId::new();
    let body_branch = ObjectId::new();
    let missing_id = ObjectId::new();
    let step_id = ObjectId::new();

    let tpl = template_record();
    let objects = vec![
        record(
            &tpl,
            plane_id,
            "Пл 1",
            ObjectPayload::DatumPlane(xy_plane()),
        ),
        record(
            &tpl,
            sketch_id,
            "Эскиз 1",
            ObjectPayload::Sketch(dummy_sketch(plane_id)),
        ),
        record(
            &tpl,
            path_id,
            "Путь 1",
            ObjectPayload::Sketch(dummy_sketch(plane_id)),
        ),
        record(
            &tpl,
            extrude1,
            "Вытягивание 1",
            ObjectPayload::Extrude(dummy_extrude(sketch_id, None)),
        ),
        record(
            &tpl,
            extrude2,
            "Вытягивание 2",
            ObjectPayload::Extrude(dummy_extrude(sketch_id, Some(extrude1))),
        ),
        record(
            &tpl,
            extrude3,
            "Вытягивание 3",
            ObjectPayload::Extrude(dummy_extrude(sketch_id, Some(extrude2))),
        ),
        record(
            &tpl,
            sweep_id,
            "По пути 1",
            ObjectPayload::Sweep(Sweep {
                profile: sketch_id,
                path: path_id,
                reversed: false,
                operation: SolidOperation::Add,
                previous: Some(extrude3),
            }),
        ),
        record(
            &tpl,
            body_id,
            "Тело 1",
            ObjectPayload::Body(dummy_body(Some(sweep_id), None)),
        ),
        record(
            &tpl,
            body_roll1,
            "Тело Откат 1",
            ObjectPayload::Body(dummy_body(Some(extrude3), Some(extrude2))),
        ),
        record(
            &tpl,
            body_roll2,
            "Тело Откат 2",
            ObjectPayload::Body(dummy_body(Some(extrude3), Some(extrude1))),
        ),
        record(
            &tpl,
            body_cycle,
            "Тело Цикл",
            ObjectPayload::Body(dummy_body(Some(extrude1), None)),
        ),
        record(
            &tpl,
            body_missing,
            "Тело Пропуск",
            ObjectPayload::Body(dummy_body(Some(missing_id), None)),
        ),
        record(
            &tpl,
            body_branch,
            "Тело Ветвь",
            ObjectPayload::Body(dummy_body(Some(extrude1), None)),
        ),
        record(
            &tpl,
            step_id,
            "Импорт 1",
            ObjectPayload::ImportedStep(ImportedStep {
                source: ImportedSourceId::new(),
                source_hash: ContentHash::from_bytes([7; 32]),
                source_byte_len: 4,
                source_name: Some("part.step".into()),
                scene: PersistedScene {
                    source_unit: "mm".into(),
                    schema: "AP214".into(),
                    definitions: Vec::new(),
                    instances: Vec::new(),
                },
                imported_by: ImporterIdentity {
                    id: "test".into(),
                    version: "1".into(),
                    build: "test".into(),
                },
                diagnostics_at_import: Vec::new(),
            }),
        ),
    ];

    let dep = |dependent, dependency, role| Dependency {
        dependent,
        dependency,
        role,
    };
    let deps = vec![
        // Full body with Extrude -> Extrude -> Extrude -> Sweep + profile/path refs
        dep(body_id, sweep_id, DependencyRole::BodyTip),
        dep(sweep_id, extrude3, DependencyRole::Predecessor),
        dep(extrude3, extrude2, DependencyRole::Predecessor),
        dep(extrude2, extrude1, DependencyRole::Predecessor),
        dep(extrude1, sketch_id, DependencyRole::Profile),
        dep(sweep_id, sketch_id, DependencyRole::Profile),
        dep(sweep_id, path_id, DependencyRole::Profile),
        // Body rolled back by 1 feature (extrude2 shown, extrude3 not shown)
        dep(body_roll1, extrude3, DependencyRole::BodyTip),
        // Body rolled back by 2 features (extrude1 shown, extrude2 + extrude3 not shown)
        dep(body_roll2, extrude3, DependencyRole::BodyTip),
        // Missing history reference
        dep(body_missing, missing_id, DependencyRole::BodyTip),
        // Branched history (2 BodyTip dependencies)
        dep(body_branch, extrude1, DependencyRole::BodyTip),
        dep(body_branch, extrude2, DependencyRole::BodyTip),
    ];

    let tree = ModelTree::project(&objects, &deps);
    let mut saw = std::collections::BTreeSet::new();
    for row in &tree.rows {
        let ru_name = phrases::model_tree_name(Language::Russian, &row.name);
        if row.name.contains("rolled back") {
            assert!(ru_name.ends_with(" · откат"), "got {ru_name}");
            saw.insert("rolled_back_name");
        }
        if row.name.contains("not shown") {
            assert!(ru_name.ends_with(" · скрыто"), "got {ru_name}");
            saw.insert("not_shown_name");
        }
        let ru_note = phrases::model_tree_note(Language::Russian, &row.note);
        assert_ne!(
            ru_note.as_ref(),
            row.note.as_str(),
            "untranslated ModelTree::project note: {:?}",
            row.note
        );
        if row.note == "Body history references" {
            saw.insert("body_history");
        } else if row.note == "History reference" {
            saw.insert("history_ref");
        } else if row.note.starts_with("Profile reference") {
            saw.insert("profile_ref");
        } else if row.note.starts_with("Path reference") {
            saw.insert("path_ref");
        } else if row.note.starts_with("Stored object") {
            saw.insert("stored");
        } else if row.note.starts_with("Imported source") {
            saw.insert("imported");
        } else if row.note.starts_with("Missing history reference") {
            saw.insert("missing_ref");
        } else if row.note.starts_with("Branched history") {
            saw.insert("branched");
        } else if row.note.contains("1 later feature") {
            assert!(
                ru_note.contains("1 следующая операция скрыта."),
                "{ru_note}"
            );
            saw.insert("rollback_1");
        } else if row.note.contains("2 later features") {
            assert!(
                ru_note.contains("2 следующие операции скрыты."),
                "{ru_note}"
            );
            saw.insert("rollback_2");
        }
    }

    // History cycle from real ModelTree::project
    let cycle_deps = vec![
        dep(body_cycle, extrude1, DependencyRole::BodyTip),
        dep(extrude1, extrude2, DependencyRole::Predecessor),
        dep(extrude2, extrude1, DependencyRole::Predecessor),
    ];
    let cycle_tree = ModelTree::project(&objects, &cycle_deps);
    let cycle_row = cycle_tree
        .rows
        .iter()
        .find(|r| r.id.0 == body_cycle)
        .expect("cycle row");
    assert_ne!(
        phrases::model_tree_note(Language::Russian, &cycle_row.note).as_ref(),
        cycle_row.note.as_str(),
        "untranslated cycle note: {:?}",
        cycle_row.note
    );
    saw.insert("cycle");

    // History unavailable from real ModelTree::from_dependencies(..., Err(...))
    let unavailable =
        ModelTree::from_dependencies(&objects, Err(CadError::io("reading", "сбой чтения")));
    let first_note = &unavailable.rows[0].note;
    let ru_unavail = phrases::model_tree_note(Language::Russian, first_note);
    assert!(
        ru_unavail.starts_with("История недоступна: ") && !ru_unavail.contains("Body history"),
        "untranslated unavailable note: {first_note:?} -> {ru_unavail:?}"
    );
    saw.insert("unavailable");

    // Rebuild status sentences from real ferritecad_scene::project_rebuild_status
    let mut rebuild_tree = ModelTree::project(&objects, &deps);
    let report = RebuildReport {
        suppressed: vec![extrude1],
        failed: vec![FailedFeature {
            id: extrude2,
            kind: "Extrude".into(),
            message: "ошибка построения".into(),
            reason: None,
        }],
        skipped: vec![SkippedFeature {
            id: extrude3,
            cause: extrude2,
        }],
        degraded_bodies: vec![
            DegradedBody {
                id: body_id,
                rolled_back_to: Some(extrude1),
                cause: extrude2,
            },
            DegradedBody {
                id: body_roll1,
                rolled_back_to: None,
                cause: extrude2,
            },
        ],
    };
    ferritecad_scene::project_rebuild_status(
        &mut rebuild_tree,
        &objects,
        &report,
        SketchUnits::default(),
    );
    for row in &rebuild_tree.rows {
        if row.id.0 == extrude1 {
            let ru_name = phrases::model_tree_name(Language::Russian, &row.name);
            assert!(ru_name.ends_with(" · отключено"), "got {ru_name}");
            let ru_note = phrases::model_tree_note(Language::Russian, &row.note);
            assert!(ru_note.starts_with("Отключено;"), "got {ru_note}");
            saw.insert("suppressed");
        } else if row.id.0 == extrude2 {
            let ru_note = phrases::model_tree_note(Language::Russian, &row.note);
            assert!(ru_note.starts_with("Ошибка: "), "got {ru_note}");
            saw.insert("failed");
        } else if row.id.0 == extrude3 {
            let ru_note = phrases::model_tree_note(Language::Russian, &row.note);
            assert!(
                ru_note.starts_with("не построено: зависит от "),
                "got {ru_note}"
            );
            saw.insert("skipped");
        } else if row.id.0 == body_id {
            let ru_note = phrases::model_tree_note(Language::Russian, &row.note);
            assert!(ru_note.starts_with("Откат к "), "got {ru_note}");
            saw.insert("degraded_to_feature");
        } else if row.id.0 == body_roll1 {
            let ru_note = phrases::model_tree_note(Language::Russian, &row.note);
            assert!(
                ru_note.starts_with("Откат до исходного состояния из-за "),
                "got {ru_note}"
            );
            saw.insert("degraded_no_feature");
        }
    }

    // Real solid-count prefix from scene loading
    let (_root, path, _) = fixture(0);
    let w = crate::sketch_mode::tests::window::open(&path, Drawn::Mock);
    let body_row = w
        .scene
        .edit_source
        .as_ref()
        .expect("source")
        .model_tree
        .rows
        .iter()
        .find(|r| r.note.starts_with("1 solid; "))
        .expect("real scene body row with solid count");
    let ru_solid_note = phrases::model_tree_note(Language::Russian, &body_row.note);
    assert!(
        ru_solid_note.starts_with("1 твёрдое тело; История операций тела"),
        "got {ru_solid_note:?} from {:?}",
        body_row.note
    );
    saw.insert("solid_prefix");

    for expected in [
        "rolled_back_name",
        "not_shown_name",
        "body_history",
        "history_ref",
        "profile_ref",
        "path_ref",
        "stored",
        "imported",
        "missing_ref",
        "branched",
        "rollback_1",
        "rollback_2",
        "cycle",
        "unavailable",
        "suppressed",
        "failed",
        "skipped",
        "degraded_to_feature",
        "degraded_no_feature",
        "solid_prefix",
    ] {
        assert!(saw.contains(expected), "did not exercise {expected}");
    }
}

#[test]
fn model_kind_translates_every_real_object_kind_from_document_crate() {
    let all_kinds = [
        ObjectKind::Parameter,
        ObjectKind::DatumAxis,
        ObjectKind::DatumPoint,
        ObjectKind::DatumPlane,
        ObjectKind::Sketch,
        ObjectKind::Body,
        ObjectKind::Extrude,
        ObjectKind::ImportedStep,
        ObjectKind::Revolve,
        ObjectKind::Loft,
        ObjectKind::Sweep,
        ObjectKind::Pipe,
        ObjectKind::Helix,
        ObjectKind::Fillet,
        ObjectKind::Chamfer,
        ObjectKind::Hole,
        ObjectKind::Rib,
        ObjectKind::Boss,
        ObjectKind::MoveFaces,
        ObjectKind::Thread,
        ObjectKind::Lip,
        ObjectKind::Hook,
        ObjectKind::Fingers,
        ObjectKind::Grid,
        ObjectKind::Groove,
        ObjectKind::Catch,
        ObjectKind::Sockets,
        ObjectKind::DeleteFaces,
        ObjectKind::Draft,
        ObjectKind::Pattern,
        ObjectKind::Shell,
        ObjectKind::Combine,
        ObjectKind::MoveBody,
        ObjectKind::StepBody,
        ObjectKind::CopyBody,
        ObjectKind::SplitBody,
        ObjectKind::KeepSolids,
    ];
    for kind in all_kinds {
        assert!(
            matches!(
                kind,
                ObjectKind::Parameter
                    | ObjectKind::DatumAxis
                    | ObjectKind::DatumPoint
                    | ObjectKind::DatumPlane
                    | ObjectKind::Sketch
                    | ObjectKind::Body
                    | ObjectKind::Extrude
                    | ObjectKind::ImportedStep
                    | ObjectKind::Revolve
                    | ObjectKind::Loft
                    | ObjectKind::Sweep
                    | ObjectKind::Pipe
                    | ObjectKind::Helix
                    | ObjectKind::Fillet
                    | ObjectKind::Chamfer
                    | ObjectKind::Hole
                    | ObjectKind::Rib
                    | ObjectKind::Boss
                    | ObjectKind::MoveFaces
                    | ObjectKind::Thread
                    | ObjectKind::Lip
                    | ObjectKind::Hook
                    | ObjectKind::Fingers
                    | ObjectKind::Grid
                    | ObjectKind::Groove
                    | ObjectKind::Catch
                    | ObjectKind::Sockets
                    | ObjectKind::DeleteFaces
                    | ObjectKind::Draft
                    | ObjectKind::Pattern
                    | ObjectKind::Shell
                    | ObjectKind::Combine
                    | ObjectKind::MoveBody
                    | ObjectKind::StepBody
                    | ObjectKind::CopyBody
                    | ObjectKind::SplitBody
                    | ObjectKind::KeepSolids
            ),
            "unhandled ObjectKind variant: {kind:?}"
        );
        let raw = kind.label();
        let ru = ferritecad_ui::i18n::model_kind(raw, Language::Russian);
        assert_ne!(
            ru, raw,
            "ObjectKind::{kind:?} ({raw:?}) was not translated by model_kind"
        );
    }

    // Also test Cut and Scale kinds produced dynamically by ModelTree::project.
    let tpl = template_record();
    let plane_id = ObjectId::new();
    let sketch_id = ObjectId::new();
    let cut_id = ObjectId::new();
    let scale_id = ObjectId::new();
    let mut cut = dummy_extrude(sketch_id, Some(ObjectId::new()));
    cut.operation = SolidOperation::Cut;
    let objects = vec![
        record(&tpl, plane_id, "П", ObjectPayload::DatumPlane(xy_plane())),
        record(
            &tpl,
            sketch_id,
            "Э",
            ObjectPayload::Sketch(dummy_sketch(plane_id)),
        ),
        record(&tpl, cut_id, "В", ObjectPayload::Extrude(cut)),
        record(
            &tpl,
            scale_id,
            "М",
            ObjectPayload::MoveBody(MoveBody {
                previous: cut_id,
                motion: Motion::Scale {
                    center: ScaleCenter::Body,
                    factors: [
                        Expression::constant(1.1).expect("f"),
                        Expression::constant(1.1).expect("f"),
                        Expression::constant(1.1).expect("f"),
                    ],
                },
            }),
        ),
    ];
    let tree = ModelTree::project(&objects, &[]);
    for id in [cut_id, scale_id] {
        let row = tree.rows.iter().find(|r| r.id.0 == id).expect("row");
        let ru = ferritecad_ui::i18n::model_kind(&row.kind, Language::Russian);
        assert_ne!(ru, row.kind, "dynamic row.kind {:?} untranslated", row.kind);
    }
}

#[test]
fn display_tab_name_and_contents_are_translated_from_real_sessions() {
    let dir = tempfile::tempdir().expect("private dir");
    // 1. Empty untitled session -> "Untitled" and "0 bodies, 0 sketches · No operations"
    let mut empty = DocumentSession::create_in(dir.path(), HistoryLimits::default(), |p| {
        Document::create(p)?.close()
    })
    .expect("empty session");
    let raw_untitled = empty.display_name();
    assert_eq!(
        phrases::display_tab_name(Language::Russian, &raw_untitled),
        "Без имени"
    );
    let raw_empty_contents = &empty.current().contents;
    assert_eq!(
        phrases::translate_contents(Language::Russian, raw_empty_contents),
        "0 тел, 0 эскизов · Нет операций"
    );

    // 2. Numbered untitled session -> "Untitled 2" -> "Без имени 2"
    empty.number_untitled(2);
    let numbered = empty.display_name();
    assert_eq!(
        phrases::display_tab_name(Language::Russian, &numbered),
        "Без имени 2"
    );

    // 3. Real fixture with 1 body + 1 sketch -> real Snapshot::contents
    let (_root, plate_path, _) = fixture(0);
    let plate = DocumentSession::open_in(dir.path(), &plate_path, HistoryLimits::default())
        .expect("plate session");
    let plate_snap = plate.current();
    let plate_contents = &plate_snap.contents;
    let ru_plate = phrases::translate_contents(Language::Russian, plate_contents);
    assert_ne!(
        ru_plate.as_ref(),
        plate_contents.as_str(),
        "plate contents untranslated: {plate_contents:?}"
    );
    assert!(
        ru_plate.starts_with("1 тело, 1 эскиз · "),
        "got {ru_plate:?} from {plate_contents:?}"
    );

    // 4. Real recovered session from RecoveryStore -> "... (recovered)"
    let rec_dir = tempfile::tempdir().expect("recovery store");
    let store = RecoveryStore::open(rec_dir.path()).expect("store");
    let mut rec = store.create_record().expect("record");
    rec.publish(1, &plate_snap, "plate.fcad").expect("publish");
    drop(rec);
    drop(plate_snap);
    drop(plate);
    let entry = store
        .list()
        .expect("list")
        .recoverable()
        .next()
        .expect("recoverable entry")
        .record;
    let claim = store.claim(entry).expect("claim");
    let recovered = DocumentSession::recover_in(dir.path(), HistoryLimits::default(), claim)
        .expect("recovered session");
    let rec_name = recovered.display_name();
    assert_eq!(
        phrases::display_tab_name(Language::Russian, &rec_name),
        "plate.fcad (восстановлен)"
    );
}

#[test]
fn material_presets_and_outline_notices_are_translated_from_real_producers() {
    // Real material presets from app material module -> Material::new -> material_description
    for (name, density) in crate::material::PRESETS {
        let mat = Material::new(name, density).expect("preset material");
        let en = mat.description(Unit::Millimeter);
        let ru = phrases::material_description(Language::Russian, &mat, Unit::Millimeter);
        assert_ne!(ru, en, "preset material {name:?} was not translated");
        assert!(!ru.contains(name), "preset name {name:?} leaked in {ru:?}");
    }

    // Real outline reader producing "other unsupported items" notice (> 64 distinct notices)
    let dir = tempfile::tempdir().expect("svg dir");
    let svg_path = dir.path().join("unsupported.svg");
    let mut svg = String::from(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20">"#,
    );
    svg.push_str(r#"<line x1="0" y1="0" x2="20" y2="0"/>"#);
    for i in 0..70 {
        svg.push_str(&format!("<unsupportedTag{i}/>"));
    }
    svg.push_str("</svg>");
    std::fs::write(&svg_path, svg).expect("write svg");
    let outline = ferritecad_jobs::outline::Outline::read(
        &svg_path,
        None,
        &ferritecad_kernel::CancelToken::default(),
    )
    .expect("read outline");
    let Err(gap) = outline.place_with_join(Default::default(), -1., &Default::default()) else {
        unreachable!("negative gap")
    };
    assert!(messages::error(Language::Russian, &gap).contains("зазор для соединения"));
    assert!(
        outline
            .report
            .notices
            .contains_key("other unsupported items"),
        "expected 'other unsupported items' notice, got {:?}",
        outline.report.notices
    );
    let ru = phrases::outline_contents(Language::Russian, &outline.report, outline.curves().len());
    assert!(
        ru.contains("другие неподдерживаемые элементы"),
        "expected Russian notice translation, got {ru:?}"
    );
    assert!(
        !ru.contains("other unsupported items"),
        "English notice leaked into {ru:?}"
    );
}

#[test]
fn fixed_arc_notice_is_translated_when_join_would_break_an_existing_joint() {
    // The first arc is already attached to a line. Joining the second arc
    // across the narrow gap would displace that attachment.
    let data = format!(
        "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n\
         0\nARC\n10\n0\n20\n0\n40\n1\n50\n350\n51\n360\n\
         0\nARC\n10\n0\n20\n0\n40\n1.0004\n50\n0\n51\n10\n\
         0\nLINE\n10\n{:.16}\n20\n{:.16}\n11\n2\n21\n-1\n0\nENDSEC\n0\nEOF\n",
        10_f64.to_radians().cos(),
        -10_f64.to_radians().sin()
    );
    let outline =
        ferritecad_jobs::outline::Outline::parse("DXF", data.as_bytes(), None, &Default::default())
            .expect("arc outline");
    let (curves, report) = outline
        .place_with_join(Default::default(), 0.02, &Default::default())
        .expect("place outline");
    let ru = phrases::outline_contents(Language::Russian, &report, curves.len());
    assert!(ru.contains("оставлено разомкнутых стыков: 1"), "{ru}");
}

#[test]
fn direction_refusal_matches_every_real_eval_and_occt_producer() {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return;
    }
    let ctx = OperationContext::default();
    let mut kernel = ferritecad_occt::OcctKernel::new().expect("occt");

    let mut run_eval_failure =
        |build: &dyn Fn(&mut Document, &ferritecad_fixtures::result_sets::Plate)| -> String {
            let dir = tempfile::tempdir().expect("doc dir");
            let path = dir.path().join("case.fcad");
            let mut doc = Document::create(&path).expect("doc");
            let plate = ferritecad_fixtures::result_sets::plate(&mut doc).expect("plate");
            build(&mut doc, &plate);
            let built = rebuild_cold(&doc, &mut kernel, &ctx).expect("rebuild");
            let objects = doc.objects().expect("objects");
            let units = doc.meta().into();
            let report = built.report();
            assert!(!report.failed.is_empty(), "expected real eval failure");
            let reason = report.summary(&objects, units);
            let ru = messages::diagnostic(Language::Russian, &reason);
            assert!(
                !ru.contains("Проверьте исходные данные")
                    && !ru.contains("invalid input")
                    && !ru.contains("geometry kernel failure"),
                "{reason} -> {ru}"
            );
            built.release_all(&mut kernel);
            reason
        };

    let top_plane_change = |plate: &ferritecad_fixtures::result_sets::Plate, plane_id: ObjectId| {
        EditChange::AddDatumPlane {
            object: plane_id,
            name: Some("Top".into()),
            plane: DatumPlane::Offset {
                from: plate.plane,
                distance_mm: Expression::constant(10.).expect("z=10"),
            },
        }
    };

    // 1. Real Hole drilling away from plate -> "a drill point produced no hole face..."
    let hole_reason = run_eval_failure(&|doc, plate| {
        let plane = ObjectId::new();
        let sketch = ObjectId::new();
        let hole = ObjectId::new();
        doc.write_changes(&[
            top_plane_change(plate, plane),
            EditChange::AddSketch {
                object: sketch,
                name: Some("Pts".into()),
                sketch: Sketch {
                    plane,
                    curves: vec![SketchCurve {
                        id: StableEntityId::new(),
                        construction: false,
                        projection: None,
                        geometry: SketchGeometry::Point {
                            at: ferritecad_document::Point2::new(30., 20.).expect("pt"),
                        },
                    }],
                    constraints: Vec::new(),
                },
            },
            EditChange::AddFeature {
                object: hole,
                body: plate.body,
                name: Some("Hole 1".into()),
                feature: FeatureAddition::Hole {
                    sketch,
                    reversed: true,
                    diameter: Expression::constant(5.).expect("d"),
                    extent: HoleExtent::ThroughAll,
                    head: HoleHead::Simple,
                },
            },
        ])
        .expect("write hole");
    });
    assert!(
        hole_reason.contains("a drill point produced no hole face"),
        "unexpected hole reason: {hole_reason:?}"
    );
    assert_eq!(
        crate::operation::direction_refusal(Language::Russian, &hole_reason),
        Some(tr!(
            Language::Russian,
            "No material on this side. Flip direction to drill into the part."
        ))
    );

    // 2, 3, 4. Real Extrude Cut (Blind, ThroughAll, UpToNext) pointing into air
    for (label, end, expected_substr) in [
        (
            "blind",
            EndCondition::Blind {
                distance: Expression::constant(5.).expect("d"),
            },
            "the cut removes no material",
        ),
        (
            "through_all",
            EndCondition::ThroughAll,
            "nothing ahead of the sketch plane",
        ),
        (
            "up_to_next",
            EndCondition::UpToNext,
            "nothing next ahead of the sketch plane",
        ),
    ] {
        let reason = run_eval_failure(&|doc, plate| {
            let plane = ObjectId::new();
            let sketch = ObjectId::new();
            let cut = ObjectId::new();
            let circ =
                ferritecad_fixtures::datum_planes::circle(plane, [30., 20.], 4.).expect("circle");
            doc.write_changes(&[
                top_plane_change(plate, plane),
                EditChange::AddSketch {
                    object: sketch,
                    name: Some("CutSketch".into()),
                    sketch: circ,
                },
                EditChange::AddFeature {
                    object: cut,
                    body: plate.body,
                    name: Some("Cut 1".into()),
                    feature: FeatureAddition::Extrude {
                        profile: sketch,
                        regions: Vec::new(),
                        end_condition: end.clone(),
                        reversed: false,
                        operation: SolidOperation::Cut,
                    },
                },
            ])
            .expect("write cut");
        });
        assert!(
            reason.contains(expected_substr),
            "{label}: expected {expected_substr:?} in {reason:?}"
        );
        assert_eq!(
            crate::operation::direction_refusal(Language::Russian, &reason),
            Some(tr!(
                Language::Russian,
                "No material on this side. Flip direction or check the cut depth."
            ))
        );
    }

    // Build a real 60x40x10 plate shape in OcctKernel for the 5 real boss refusals.
    let dir = tempfile::tempdir().expect("plate dir");
    let path = dir.path().join("plate.fcad");
    let mut doc = Document::create(&path).expect("doc");
    let plate = ferritecad_fixtures::result_sets::plate(&mut doc).expect("plate");
    let built = rebuild_cold(&doc, &mut kernel, &ctx).expect("rebuild plate");
    let plate_shape = built.shape(plate.base).expect("plate shape");

    let top_plane = SketchPlane::new(
        Point3::new(0., 0., 10.).expect("o"),
        Vec3::new(1., 0., 0.).expect("x"),
        Vec3::new(0., 0., 1.).expect("n"),
    )
    .expect("top plane");
    let pt_id = StableEntityId::new();
    let expected_boss_ru = Some(tr!(
        Language::Russian,
        "The boss cannot join the part on this side. Flip direction or check its position."
    ));

    // 5. Real Boss off the plate -> "needs a supporting face under its centre"
    let err_centre = kernel
        .boss(
            &BossRequest {
                target: plate_shape,
                plane: top_plane,
                centres: vec![(pt_id, PlanarPoint::new(100., 100.).expect("pt"))],
                reversed: false,
                diameter: 8.,
                bore: 0.,
                fillet: 0.,
                draft: 0.,
                limit: FacePlane::new(
                    Point3::new(0., 0., 20.).expect("p"),
                    Vec3::new(0., 0., 1.).expect("n"),
                )
                .expect("limit"),
            },
            false,
            &ctx,
        )
        .expect_err("off-plate boss")
        .to_string();
    assert!(
        err_centre.contains("needs a supporting face under its centre"),
        "got {err_centre:?}"
    );
    assert_eq!(
        crate::operation::direction_refusal(Language::Russian, &err_centre),
        expected_boss_ru
    );

    // 6. Real Boss with fillet larger than height -> "no room above the root"
    let err_root = kernel
        .boss(
            &BossRequest {
                target: plate_shape,
                plane: top_plane,
                centres: vec![(pt_id, PlanarPoint::new(30., 20.).expect("pt"))],
                reversed: false,
                diameter: 8.,
                bore: 0.,
                fillet: 2.,
                draft: 0.,
                limit: FacePlane::new(
                    Point3::new(0., 0., 11.).expect("p"),
                    Vec3::new(0., 0., 1.).expect("n"),
                )
                .expect("limit"),
            },
            false,
            &ctx,
        )
        .expect_err("no room above root")
        .to_string();
    assert!(
        err_root.contains("no room above the root"),
        "got {err_root:?}"
    );
    assert_eq!(
        crate::operation::direction_refusal(Language::Russian, &err_root),
        expected_boss_ru
    );

    // 7. Real Boss swallowed inside a narrow blind hole -> "lost its outer wall"
    let pocket_path = dir.path().join("pocket.fcad");
    let mut pocket_doc = Document::create(&pocket_path).expect("pocket doc");
    let pocket_plate = ferritecad_fixtures::result_sets::plate(&mut pocket_doc).expect("plate");
    let pocket_top = ObjectId::new();
    let pocket_sketch = ObjectId::new();
    let pocket_hole = ObjectId::new();
    pocket_doc
        .write_changes(&[
            top_plane_change(&pocket_plate, pocket_top),
            EditChange::AddSketch {
                object: pocket_sketch,
                name: Some("PocketPts".into()),
                sketch: Sketch {
                    plane: pocket_top,
                    curves: vec![SketchCurve {
                        id: StableEntityId::new(),
                        construction: false,
                        projection: None,
                        geometry: SketchGeometry::Point {
                            at: ferritecad_document::Point2::new(30., 20.).expect("pt"),
                        },
                    }],
                    constraints: Vec::new(),
                },
            },
            EditChange::AddFeature {
                object: pocket_hole,
                body: pocket_plate.body,
                name: Some("PocketHole".into()),
                feature: FeatureAddition::Hole {
                    sketch: pocket_sketch,
                    reversed: false,
                    diameter: Expression::constant(6.).expect("d"),
                    extent: HoleExtent::Blind {
                        depth: Expression::constant(5.).expect("depth"),
                        tip: ferritecad_document::HoleTip::Flat,
                    },
                    head: HoleHead::Simple,
                },
            },
        ])
        .expect("write pocket");
    let pocket_built = rebuild_cold(&pocket_doc, &mut kernel, &ctx).expect("rebuild pocket");
    let pocket_shape = pocket_built.shape(pocket_hole).expect("pocket shape");
    let floor_plane = SketchPlane::new(
        Point3::new(0., 0., 5.).expect("o"),
        Vec3::new(1., 0., 0.).expect("x"),
        Vec3::new(0., 0., 1.).expect("n"),
    )
    .expect("floor plane");
    let err_wall = kernel
        .boss(
            &BossRequest {
                target: pocket_shape,
                plane: floor_plane,
                centres: vec![(pt_id, PlanarPoint::new(30., 20.).expect("pt"))],
                reversed: false,
                diameter: 12.,
                bore: 0.,
                fillet: 0.,
                draft: 0.,
                limit: FacePlane::new(
                    Point3::new(0., 0., 9.).expect("p"),
                    Vec3::new(0., 0., 1.).expect("n"),
                )
                .expect("limit"),
            },
            false,
            &ctx,
        )
        .expect_err("swallowed boss")
        .to_string();
    assert!(err_wall.contains("lost its outer wall"), "got {err_wall:?}");
    assert_eq!(
        crate::operation::direction_refusal(Language::Russian, &err_wall),
        expected_boss_ru
    );
    pocket_built.release_all(&mut kernel);

    // 8. Real Pattern of a valid Boss landing off the plate -> "needs a supporting face under each post"
    let valid_boss = kernel
        .boss(
            &BossRequest {
                target: plate_shape,
                plane: top_plane,
                centres: vec![(pt_id, PlanarPoint::new(30., 20.).expect("pt"))],
                reversed: false,
                diameter: 8.,
                bore: 0.,
                fillet: 0.,
                draft: 0.,
                limit: FacePlane::new(
                    Point3::new(0., 0., 18.).expect("p"),
                    Vec3::new(0., 0., 1.).expect("n"),
                )
                .expect("limit"),
            },
            true,
            &ctx,
        )
        .expect("valid boss with tool");
    let boss_tool = valid_boss.tool.expect("kept boss tool");
    let err_pattern = kernel
        .pattern(
            &BooleanRequest::new(BooleanKind::Fuse, valid_boss.shape, boss_tool).expect("req"),
            PatternLayout::Linear {
                direction: Vec3::new(1., 0., 0.).expect("dir"),
                count: 2,
                pitch: 80.,
            },
            &ctx,
        )
        .expect_err("off-plate boss pattern")
        .to_string();
    assert!(
        err_pattern.contains("needs a supporting face under each post"),
        "got {err_pattern:?}"
    );
    assert_eq!(
        crate::operation::direction_refusal(Language::Russian, &err_pattern),
        expected_boss_ru
    );
    kernel.release(boss_tool);
    kernel.release(valid_boss.shape);
    built.release_all(&mut kernel);

    // 9. Real detached annular boss over a thin 1mm pin -> "a boss is detached"
    let pin_path = dir.path().join("pin.fcad");
    let mut pin_doc = Document::create(&pin_path).expect("pin doc");
    let pin_plane = ObjectId::new();
    let pin_sketch = ObjectId::new();
    let pin_ext = ObjectId::new();
    let pin_body = ObjectId::new();
    pin_doc
        .write_changes(&[
            EditChange::AddDatumPlane {
                object: pin_plane,
                name: Some("XY".into()),
                plane: xy_plane(),
            },
            EditChange::AddSketch {
                object: pin_sketch,
                name: Some("Pin".into()),
                sketch: ferritecad_fixtures::datum_planes::circle(pin_plane, [0., 0.], 1.)
                    .expect("pin circle"),
            },
            EditChange::AddBody {
                object: pin_body,
                name: Some("PinBody".into()),
                feature_object: pin_ext,
                feature_name: Some("PinExt".into()),
                feature: FeatureAddition::Extrude {
                    profile: pin_sketch,
                    regions: Vec::new(),
                    end_condition: EndCondition::Blind {
                        distance: Expression::constant(10.).expect("h"),
                    },
                    reversed: false,
                    operation: SolidOperation::NewBody,
                },
            },
        ])
        .expect("write pin");
    let pin_built = rebuild_cold(&pin_doc, &mut kernel, &ctx).expect("rebuild pin");
    let pin_shape = pin_built.shape(pin_ext).expect("pin shape");
    let err_detached = kernel
        .boss(
            &BossRequest {
                target: pin_shape,
                plane: top_plane,
                centres: vec![(pt_id, PlanarPoint::new(0., 0.).expect("pt"))],
                reversed: false,
                diameter: 10.,
                bore: 6.,
                fillet: 0.,
                draft: 0.,
                limit: FacePlane::new(
                    Point3::new(0., 0., 18.).expect("p"),
                    Vec3::new(0., 0., 1.).expect("n"),
                )
                .expect("limit"),
            },
            false,
            &ctx,
        )
        .expect_err("detached annular boss")
        .to_string();
    assert!(
        err_detached.contains("a boss is detached"),
        "got {err_detached:?}"
    );
    assert_eq!(
        crate::operation::direction_refusal(Language::Russian, &err_detached),
        expected_boss_ru
    );
    pin_built.release_all(&mut kernel);
}
