// SPDX-License-Identifier: MIT
//! The window applies changes to a private version. Save As publishes that version.
use crate::sessions::{Edited, tests::tabs::Drawn};
use crate::sketch_facts::Source as ExtrudeEditSource;
use crate::sketch_mode::tests::window::{apply, open, version};
use ferritecad_document::{Document, EndCondition, ObjectPayload};
use ferritecad_jobs::{EditRequest, SaveTarget};
use ferritecad_kernel::OperationContext;
use ferritecad_kernel::{GeometryKernel, ProgressSink};
use ferritecad_types::CadError;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

pub(crate) fn expression_request(
    object: &str,
    kind: &str,
    value: &str,
    unit: &str,
) -> tempfile::NamedTempFile {
    let file = tempfile::NamedTempFile::new().expect("request file");
    std::fs::write(file.path(), format!(r#"{{"request_version":1,"changes":[{{"kind":"set_expression","object":"{object}","slot":{{"kind":"{kind}"}},"value":{value},"unit":"{unit}"}}]}}"#)).expect("request JSON");
    file
}
fn native() -> bool {
    if ferritecad_occt::is_available() {
        return true;
    }

    ferritecad_fixtures::native_dependencies(&[(false, "OCCT")]);
    false
}
fn cli(args: &[&OsStr]) -> std::process::Output {
    std::process::Command::new(crate::creates::tests::ferritecad())
        .args(args)
        .output()
        .expect("real CLI process")
}
fn run(args: &[&OsStr]) -> String {
    let result = cli(args);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).expect("text")
}
fn make(root: &Path, sizes: [&str; 3]) -> (PathBuf, ferritecad_types::ObjectId) {
    let source = root.join("Исходная плита.fcad");
    run(&[
        "create".as_ref(),
        source.as_os_str(),
        "--sample".as_ref(),
        "--size".as_ref(),
        sizes[0].as_ref(),
        sizes[1].as_ref(),
        sizes[2].as_ref(),
        "--length-unit".as_ref(),
        "in".as_ref(),
    ]);
    // The documented public discovery route. No source or SQLite read to find UUID.
    let inspection = run(&["inspect".as_ref(), source.as_os_str()]);
    let ids: Vec<_> = inspection
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let id = fields.next()?;
            (fields.next()? == "feature.extrude").then(|| id.parse().expect("public UUID"))
        })
        .collect();
    assert_eq!(ids.len(), 1);
    (source, ids[0])
}
fn opened(path: &Path) -> ferritecad_scene::LoadedScene {
    let mut kernel = ferritecad_occt::OcctKernel::new().expect("native kernel");
    ferritecad_scene::snapshot_of(
        path,
        &mut kernel,
        |k, bytes| k.import_step(bytes),
        &ferritecad_kernel::TessellationParams::default(),
        &OperationContext::default(),
    )
    .expect("ordinary native load")
}
pub(crate) fn copy_request(
    source: &Path,
    reading: &ExtrudeEditSource,
    feature: ferritecad_types::ObjectId,
    value: f64,
    destination: &Path,
) -> EditRequest {
    EditRequest {
        source: source.to_owned(),
        expected: reading.version,
        changes: vec![
            ferritecad_document::EditChange::constant(
                feature,
                ferritecad_document::ExpressionSlot::ExtrudeDistance,
                value,
            )
            .expect("distance"),
        ],
        destination: destination.to_owned(),
    }
}
#[test]
fn refused_apply_matches_cli_and_clears_details_on_retry() {
    if !native() {
        return;
    }
    use crate::fillets::tests::session_apply::{fixture, selected};
    use ferritecad_document::{EditChange, ExpressionSlot};

    let (root, source, reading) = fixture(1);
    let before = std::fs::read(&source).expect("original");
    let feature = selected(&reading, 0).feature;
    let destination = root.path().join("refused.fcad");
    let json = expression_request(&feature.to_string(), "fillet_radius", "100", "mm");
    let reply = cli(&[
        "edit".as_ref(),
        source.as_os_str(),
        "--expect-version".as_ref(),
        reading.version.content.to_string().as_ref(),
        "--request".as_ref(),
        json.path().as_os_str(),
        "--output".as_ref(),
        destination.as_os_str(),
        "--json".as_ref(),
    ]);
    assert_eq!(reply.status.code(), Some(2));
    let report: serde_json::Value = serde_json::from_slice(&reply.stdout).expect("CLI report");
    let error = &report["error"];
    let message = error["message"].as_str().expect("summary");
    let details = error["details"].as_str().expect("diagnostics");
    assert!(message.contains("radius 100 mm"));
    assert!(!message.contains(&feature.to_string()));
    assert!(details.contains(&feature.to_string()));

    let request = EditRequest {
        source: source.clone(),
        expected: reading.version,
        changes: vec![
            EditChange::constant(feature, ExpressionSlot::FilletRadius, 100.).expect("radius"),
        ],
        destination: destination.clone(),
    };

    let mut w = open(&source, Drawn::Native);
    assert!(!apply(&mut w, request));
    let outcome = w.sessions.outcome(ferritecad_ui::Language::English);
    assert_eq!(
        outcome.text,
        format!("Could not apply the change: {message}")
    );
    assert_eq!(outcome.details, Some(details));
    assert!(!destination.exists());
    assert_eq!(version(&w), reading.version);
    assert_eq!(std::fs::read(&source).expect("source"), before);
    let next = w
        .sessions
        .begin_apply(|_, _, _| std::thread::spawn(|| {}))
        .expect("retry");
    assert_eq!(
        w.sessions.outcome(ferritecad_ui::Language::English).details,
        None
    );
    assert_eq!(
        w.sessions.finish_apply(next, Err(CadError::Cancelled)),
        Edited::Failed
    );
}

pub(crate) fn apply_and_save(request: EditRequest) -> bool {
    let mut w = open(&request.source, Drawn::Native);
    let destination = request.destination.clone();
    assert!(apply(&mut w, request));
    assert!(w.sessions.dirty());
    w.save(SaveTarget::As(destination)).published
}

fn ui_edit(
    source: &Path,
    reading: &ExtrudeEditSource,
    feature: ferritecad_types::ObjectId,
    destination: &Path,
) -> PathBuf {
    assert!(apply_and_save(copy_request(
        source,
        reading,
        feature,
        27.,
        destination
    )));
    destination.to_owned()
}
/// Every SQL cell, including payload bytes and identity/link columns.
/// Only meta.modified_at is ignored: two commits occur at different times.
fn tables(path: &Path) -> Vec<(String, Vec<Vec<rusqlite::types::Value>>)> {
    let connection =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("read raw saved content");
    let names: Vec<String> = connection
        .prepare("SELECT name FROM sqlite_schema WHERE type = 'table' ORDER BY name")
        .expect("tables")
        .query_map([], |r| r.get(0))
        .expect("rows")
        .collect::<rusqlite::Result<_>>()
        .expect("names");
    names
        .into_iter()
        .map(|name| {
            let mut query = connection
                .prepare(&format!("SELECT * FROM \"{}\"", name.replace('"', "\"\"")))
                .expect("query");
            let count = query.column_count();
            let modified = query.column_names().position(|c| c == "modified_at");
            let mut rows: Vec<Vec<_>> = query
                .query_map([], |row| {
                    (0..count)
                        .map(|i| {
                            if name == "meta" && Some(i) == modified {
                                Ok(rusqlite::types::Value::Null)
                            } else {
                                row.get(i)
                            }
                        })
                        .collect::<rusqlite::Result<Vec<rusqlite::types::Value>>>()
                })
                .expect("rows")
                .collect::<rusqlite::Result<_>>()
                .expect("values");
            rows.sort_by_key(|row| format!("{row:?}"));
            (name, rows)
        })
        .collect()
}
fn stl_facts(bytes: &[u8]) -> ([f64; 3], [f64; 3], f64) {
    let count = u32::from_le_bytes(bytes[80..84].try_into().expect("count")) as usize;
    assert_eq!(bytes.len(), 84 + count * 50);
    let mut min = [f64::INFINITY; 3];
    let mut max = [f64::NEG_INFINITY; 3];
    let mut volume = 0.0;
    for triangle in bytes[84..].as_chunks::<50>().0 {
        let mut points = [[0.0; 3]; 3];
        for (v, point) in points.iter_mut().enumerate() {
            for (axis, coordinate) in point.iter_mut().enumerate() {
                let offset = 12 + v * 12 + axis * 4;
                *coordinate =
                    f32::from_le_bytes(triangle[offset..offset + 4].try_into().expect("float"))
                        as f64;
                min[axis] = min[axis].min(*coordinate);
                max[axis] = max[axis].max(*coordinate);
            }
        }
        let [a, b, c] = points;
        volume += (a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0]))
            / 6.0;
    }
    (min, max, volume.abs())
}

#[test]
fn one_source_ui_and_cli_preserve_all_ids_rebuild_and_export_the_changed_model() {
    if !native() {
        return;
    }
    for size in [["80", "50", "12"], ["91", "53", "17"]] {
        let root = tempfile::tempdir().expect("outside checkout");
        let (source, feature) = make(root.path(), size);
        let original = std::fs::read(&source).expect("source bytes");
        let loaded = opened(&source);
        let reading = &crate::sketch_facts::Source::from(
            loaded.edit_source.clone().expect("same reading as scene"),
        );
        let ui = root.path().join("UI edited.fcad");
        let command = root.path().join("CLI edited.fcad");
        let open = ui_edit(&source, reading, feature, &ui);
        assert_eq!(open, ui);
        {
            let request = expression_request(&feature.to_string(), "extrude_distance", "27", "mm");
            run(&[
                "edit".as_ref(),
                source.as_os_str(),
                "--expect-version".as_ref(),
                reading.version.content.to_string().as_ref(),
                "--request".as_ref(),
                request.path().as_os_str(),
                "--output".as_ref(),
                command.as_os_str(),
            ])
        };
        assert_eq!(
            tables(&ui),
            tables(&command),
            "all SQL cells; no UUID normalization"
        );
        let original_document = Document::open_read_only(&source).expect("original");
        let mut exports = Vec::new();
        for path in [&ui, &command] {
            let doc = Document::open_read_only(path).expect("reopen");
            assert!(doc.validate().expect("validate").is_ok());
            assert_eq!(doc.meta().document_id, original_document.meta().document_id);
            assert_eq!(doc.objects().expect("objects").len(), 4);
            assert_eq!(
                doc.dependencies().expect("links"),
                original_document.dependencies().expect("original links")
            );
            assert_eq!(
                crate::test_names::names(&doc),
                crate::test_names::names(&original_document)
            );
            for old in original_document.objects().expect("objects") {
                let new = doc
                    .object(old.id)
                    .expect("object by original UUID")
                    .expect("same UUID");
                if old.id == feature {
                    let ObjectPayload::Extrude(e) = &new.payload else {
                        panic!("not extrusion");
                    };
                    assert_eq!(
                        e.end_condition,
                        EndCondition::Blind {
                            distance: ferritecad_document::Expression::constant(27.0)
                                .expect("literal")
                        }
                    );
                    assert_eq!(old.parent, new.parent);
                    assert_eq!(old.ordinal, new.ordinal);
                    assert_eq!(old.name, new.name);
                } else {
                    assert_eq!(old, new, "unselected object changed");
                }
            }
            doc.close().expect("close");
            let rebuilt = run(&["rebuild".as_ref(), path.as_os_str(), "--cold".as_ref()]);
            assert!(
                rebuilt.contains("4 objects evaluated, 1 shape built"),
                "{rebuilt}"
            );
            assert!(
                rebuilt
                    .lines()
                    .filter(|line| line.contains(" kind=face "))
                    .count()
                    == 6,
                "{rebuilt}"
            );
            opened(path);
            let stl = path.with_extension("stl");
            let fbx = path.with_extension("fbx");
            let window_fbx = path.with_extension("window.fbx");
            run(&[
                "export-stl".as_ref(),
                path.as_os_str(),
                "-o".as_ref(),
                stl.as_os_str(),
            ]);
            run(&[
                "export-fbx".as_ref(),
                path.as_os_str(),
                "-o".as_ref(),
                fbx.as_os_str(),
            ]);
            let document = path.to_path_buf();
            let destination = window_fbx.clone();
            std::thread::spawn(move || {
                crate::exports::run_export(
                    &document,
                    &destination,
                    false,
                    &OperationContext::default(),
                )
            })
            .join()
            .expect("export thread")
            .expect("UI export");
            let stl_bytes = std::fs::read(stl).expect("STL");
            let fbx_bytes = std::fs::read(fbx).expect("FBX");
            assert_eq!(fbx_bytes, std::fs::read(window_fbx).expect("window FBX"));
            let (min, max, volume) = stl_facts(&stl_bytes);
            let x: f64 = size[0].parse().expect("X");
            let y: f64 = size[1].parse().expect("Y");
            assert_eq!(min, [0.0, 0.0, 0.0]);
            assert_eq!(max, [x, y, 27.0]);
            assert!((volume - x * y * 27.0).abs() < 1e-6, "volume {volume}");
            exports.push((stl_bytes, fbx_bytes));
        }
        assert_eq!(
            exports[0], exports[1],
            "both copies export byte-identically, identities included"
        );
        let stl = root.path().join("original.stl");
        run(&[
            "export-stl".as_ref(),
            source.as_os_str(),
            "-o".as_ref(),
            stl.as_os_str(),
        ]);
        let (_, max, volume) = stl_facts(&std::fs::read(stl).expect("original STL"));
        let dimensions: Vec<f64> = size.iter().map(|v| v.parse().expect("size")).collect();
        assert_eq!(max, [dimensions[0], dimensions[1], dimensions[2]]);
        assert!((volume - dimensions.iter().product::<f64>()).abs() < 1e-6);
        assert_eq!(original, std::fs::read(&source).expect("source unchanged"));
    }
}

#[test]
fn imported_blobs_unknown_tables_and_unselected_payloads_survive_edit() {
    if !native() {
        return;
    }
    let root = tempfile::tempdir().expect("directory");
    let (source, feature) = make(root.path(), ["83", "47", "13"]);
    let mut kernel = ferritecad_occt::OcctKernel::new().expect("kernel");
    let bytes = std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/step/canonical/01-single-part.step"),
    )
    .expect("STEP fixture");
    let imported = kernel.import_step(&bytes).expect("read STEP");
    let mut document = Document::open(&source).expect("source");
    document
        .store_step_import(ferritecad_document::StepImportRequest {
            object: ferritecad_types::ObjectId::new(),
            name: Some("Stored import"),
            source: &bytes,
            source_name: Some("removed.step"),
            import: &imported,
            importer: kernel.identity(),
        })
        .expect("store import");
    document.close().expect("close");
    if let Some(scene) = imported.scene() {
        for shape in scene.shapes() {
            kernel.release(shape);
        }
    }
    let raw = rusqlite::Connection::open(&source).expect("fixture data");
    raw.execute_batch("CREATE TABLE extra_data (id INTEGER PRIMARY KEY, payload BLOB); INSERT INTO extra_data VALUES (1, X'001122FF');").expect("unknown extension table");
    drop(raw);
    let before = tables(&source);
    let bytes = std::fs::read(&source).expect("before");
    let output = root.path().join("mixed edited.fcad");
    let reading = opened(&source)
        .edit_source
        .expect("accepted reading")
        .into();
    ui_edit(&source, &reading, feature, &output);
    let after = tables(&output);
    for table in before.iter().filter(|(name, _)| name != "objects") {
        assert!(after.contains(table), "table {} changed", table.0);
    }
    let old = Document::open_read_only(&source).expect("old");
    let new = Document::open_read_only(&output).expect("new");
    for object in old
        .objects()
        .expect("objects")
        .into_iter()
        .filter(|o| o.id != feature)
    {
        assert_eq!(new.object(object.id).expect("object"), Some(object));
    }
    opened(&output);
    assert_eq!(bytes, std::fs::read(&source).expect("same bytes"));
}

#[test]
fn hidden_row_identity_and_stored_triggers_refuse_publication() {
    if !native() {
        return;
    }
    for trigger in [false, true] {
        let root = tempfile::tempdir().expect("directory");
        let (source, feature) = make(root.path(), ["80", "50", "12"]);
        let sql = rusqlite::Connection::open(&source).expect("fixture connection");
        sql.execute_batch(if trigger {
            "CREATE TRIGGER extension_write AFTER UPDATE OF payload ON objects BEGIN \
                 UPDATE objects SET name = 'unexpected rename' WHERE kind = 'body'; END;"
        } else {
            "CREATE TABLE extension(rowid TEXT, value BLOB); \
                 INSERT INTO extension(_rowid_, rowid, value) VALUES (1, 'kept', X'0102');"
        })
        .expect("extension");
        let reading = opened(&source)
            .edit_source
            .expect("accepted reading")
            .into();
        let reason = if trigger {
            "extension_write"
        } else {
            "source has changed"
        };
        if trigger {
            assert!(
                !crate::sketch::tests::angle_apply::begin(
                    &mut Default::default(),
                    &source,
                    &reading,
                    feature,
                ),
                "UI must refuse before Save"
            );
            assert!(
                reading
                    .unavailable_reason()
                    .expect("named refusal")
                    .contains(reason)
            );
        } else {
            sql.execute("UPDATE extension SET _rowid_ = 42", [])
                .expect("change only row identity");
        }
        let before = std::fs::read(&source).expect("source before rejected edit");
        let destination = root.path().join("refused.fcad");
        let result = {
            let request = expression_request(&feature.to_string(), "extrude_distance", "27", "mm");
            cli(&[
                "edit".as_ref(),
                source.as_os_str(),
                "--expect-version".as_ref(),
                reading.version.content.to_string().as_ref(),
                "--request".as_ref(),
                request.path().as_os_str(),
                "--output".as_ref(),
                destination.as_os_str(),
            ])
        };
        assert_eq!(result.status.code(), Some(2));
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(reason),
            "{result:?}"
        );
        assert!(!destination.exists());
        assert_eq!(std::fs::read(&source).expect("source"), before);
        if !trigger {
            // Also change only rowid after the worker has built the copy:
            // the final source recheck must see it before publication.
            let current: crate::sketch_facts::Source =
                opened(&source).edit_source.expect("fresh reading").into();
            let request = EditRequest {
                source: source.clone(),
                expected: current.version,
                changes: vec![
                    ferritecad_document::EditChange::constant(
                        feature,
                        ferritecad_document::ExpressionSlot::ExtrudeDistance,
                        27.0,
                    )
                    .expect("height"),
                ],
                destination,
            };
            let changing_source = source.clone();
            let context =
                OperationContext::default().with_progress(ProgressSink::new(move |fraction| {
                    if fraction == 0.95 {
                        rusqlite::Connection::open(&changing_source)
                            .expect("writer")
                            .execute("UPDATE extension SET _rowid_ = 77", [])
                            .expect("late rowid change");
                    }
                }));
            let error = ferritecad_jobs::edit_copy(
                &request,
                &mut ferritecad_occt::OcctKernel::new().expect("kernel"),
                &context,
            )
            .expect_err("late change must refuse");
            assert!(error.to_string().contains(reason), "{error}");
            assert!(!request.destination.exists());
        }
        assert_eq!(
            std::fs::read_dir(root.path()).expect("only source").count(),
            1
        );
    }
}

#[test]
fn foreign_key_actions_refuse_publication_without_changing_extension_data() {
    if !native() {
        return;
    }
    for extension in [
        "CREATE UNIQUE INDEX extension_key ON objects(payload_hash); \
             CREATE TABLE extension(value BLOB REFERENCES objects(payload_hash) ON UPDATE CASCADE); \
             INSERT INTO extension SELECT payload_hash FROM objects WHERE kind = 'feature.extrude';",
        "CREATE UNIQUE INDEX extension_key ON meta(document_id); CREATE TABLE extension(value BLOB REFERENCES meta(document_id) ON DELETE CASCADE); \
             INSERT INTO extension SELECT document_id FROM meta;",
    ] {
        let root = tempfile::tempdir().expect("directory");
        let (source, feature) = make(root.path(), ["80", "50", "12"]);
        rusqlite::Connection::open(&source)
            .expect("SQL")
            .execute_batch(extension)
            .expect("extension");
        let before = std::fs::read(&source).expect("source bytes");
        let reading = opened(&source).edit_source.expect("readable model").into();
        assert!(!crate::sketch::tests::angle_apply::begin(
            &mut Default::default(),
            &source,
            &reading,
            feature,
        ));
        let reason = reading.unavailable_reason().expect("named refusal");
        assert!(
            reason.contains("extension") && reason.contains("foreign-key action"),
            "{reason}"
        );
        let output = root.path().join("refused.fcad");
        let result = {
            let request = expression_request(&feature.to_string(), "extrude_distance", "27", "mm");
            cli(&[
                "edit".as_ref(),
                source.as_os_str(),
                "--expect-version".as_ref(),
                crate::sketch_facts::read(std::path::Path::new(source.as_os_str()))
                    .expect("reading")
                    .version
                    .content
                    .to_string()
                    .as_ref(),
                "--request".as_ref(),
                request.path().as_os_str(),
                "--output".as_ref(),
                output.as_os_str(),
            ])
        };
        assert_eq!(result.status.code(), Some(2));
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(reason),
            "{result:?}"
        );
        assert_eq!(std::fs::read(&source).expect("unchanged source"), before);
        assert_eq!(
            std::fs::read_dir(root.path())
                .expect("no scratch or output")
                .count(),
            1
        );
    }
}

#[test]
fn cancelled_or_late_apply_never_replaces_the_accepted_version() {
    if !native() {
        return;
    }
    let root = tempfile::tempdir().expect("directory");
    let (source, feature) = make(root.path(), ["80", "50", "12"]);
    let before = std::fs::read(&source).expect("source");
    let mut w = open(&source, Drawn::Native);
    let initial = version(&w);
    for late in [false, true] {
        let changes = copy_request(
            &source,
            w.scene.edit_source.as_ref().expect("reading"),
            feature,
            27.,
            Path::new(""),
        )
        .changes;
        let (tx, rx) = mpsc::channel();
        let address = w
            .sessions
            .apply(initial, changes, move |_, result| {
                tx.send(result).expect("reply")
            })
            .expect("start");
        assert!(
            w.sessions
                .begin_apply(|_, _, _| panic!("second edit"))
                .is_none()
        );
        if !late {
            assert!(w.sessions.cancel());
        }
        let result = rx
            .recv_timeout(std::time::Duration::from_secs(60))
            .expect("worker");
        if late {
            assert!(result.is_ok());
            assert!(w.sessions.cancel());
        }
        assert_eq!(w.sessions.finish_apply(address, result), Edited::Failed);
        let next = w
            .sessions
            .begin_apply(|_, _, _| std::thread::spawn(|| {}))
            .expect("retry");
        assert_eq!(
            w.sessions
                .finish_apply(address, Err(CadError::input("late"))),
            Edited::Ignore
        );
        assert!(w.sessions.busy());
        assert_eq!(
            w.sessions.finish_apply(next, Err(CadError::Cancelled)),
            Edited::Failed
        );
        assert_eq!(version(&w), initial);
        assert!(!w.sessions.dirty());
        assert_eq!(std::fs::read(&source).expect("source"), before);
    }
}

#[test]
fn shutdown_cancels_and_joins_apply_before_it_can_publish() {
    let dir = tempfile::tempdir().expect("dir");
    let source = dir.path().join("plate.fcad");
    crate::sessions::tests::tabs::plate(&source, 10.);
    let before = std::fs::read(&source).expect("source");
    let mut w = open(&source, Drawn::Mock);
    let (tx, rx) = mpsc::channel();
    w.sessions
        .begin_apply(|_, _, token| {
            let token = token.clone();
            std::thread::spawn(move || {
                let limit = std::time::Instant::now() + std::time::Duration::from_secs(10);
                while !token.is_cancelled() && std::time::Instant::now() < limit {
                    std::thread::yield_now();
                }
                tx.send(token.is_cancelled()).expect("joined");
            })
        })
        .expect("Apply");
    w.sessions.stop_all();
    assert!(rx.try_recv().expect("joined worker"));
    assert_eq!(std::fs::read(&source).expect("source"), before);
}

#[test]
fn published_output_and_open_failure_are_separate_from_the_accepted_scene() {
    if !native() {
        return;
    }
    let root = tempfile::tempdir().expect("directory");
    let (source, feature) = make(root.path(), ["80", "50", "12"]);
    let mut input = ferritecad_ui::ViewportInput::new();
    input.resize(800, 600);
    let mut scene = crate::LiveScene::new(
        None,
        (),
        Vec::new(),
        Default::default(),
        Default::default(),
        Default::default(),
        Default::default(),
        Vec::new(),
    );
    let prepared = crate::prepare_load(&input, &source, Ok(opened(&source)), |_, _| Ok(()));
    crate::commit_scene(&mut scene, &mut input, prepared).expect("accept original");
    let accepted = scene.edit_source.clone();
    let camera = *input.camera();
    let output = root.path().join("saved but not opened.fcad");
    let path = ui_edit(
        scene.document.as_ref().expect("accepted path"),
        scene.edit_source.as_ref().expect("accepted version"),
        feature,
        &output,
    );
    assert_eq!(scene.document.as_ref(), Some(&source));
    let refused = crate::prepare_load(
        &input,
        &path,
        Err(CadError::rendering("deterministic Open upload refusal")),
        |_, _| Ok(()),
    );
    assert!(crate::commit_scene(&mut scene, &mut input, refused).is_err());
    assert!(output.is_file());
    assert_eq!(scene.document.as_ref(), Some(&source));
    assert_eq!(scene.edit_source, accepted);
    assert_eq!(*input.camera(), camera);
    assert!(crate::can_export(&scene));
    let next = crate::prepare_load(&input, &path, Ok(opened(&path)), |_, _| Ok(()));
    crate::commit_scene(&mut scene, &mut input, next).expect("ordinary successful Open");
    assert_eq!(scene.document.as_ref(), Some(&output));
    assert_ne!(
        scene.edit_source.as_ref().expect("edited version").version,
        accepted.expect("old version").version
    );
    assert_eq!(
        ferritecad_fixtures::expression_slot(
            scene.edit_source.as_ref().expect("edited reading"),
            ferritecad_document::ExpressionSlot::ExtrudeDistance
        )
        .expression
        .value(),
        27.0
    );
}
