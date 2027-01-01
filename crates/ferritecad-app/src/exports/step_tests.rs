// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::{Document, EditChange};
use std::{fs, sync::mpsc, time::Duration};

#[test]
fn step_suggestion_and_source_protection_use_the_selected_format() {
    let format = ModelFormat::Step;
    let dir = tempfile::tempdir().expect("temp");
    let file = dir.path().join("Крышка.v2.fcad");
    fs::write(&file, "source").expect("source");
    assert_eq!(
        crate::suggested_export_name(&file, format),
        "Крышка.v2.step"
    );
    assert_eq!(
        crate::suggested_export_name(&file, ModelFormat::Fbx),
        "Крышка.v2.fbx"
    );
    let mut input = ViewportInput::new();
    let mut exports = Exports {
        format,
        ..Default::default()
    };
    assert!(
        begin_export(
            &mut exports,
            &mut input,
            Some(&file),
            Some(file.clone()),
            |_, _, _, _| unreachable!()
        )
        .is_none()
    );
    assert!(
        exports
            .status()
            .line(ferritecad_ui::Language::English)
            .ends_with("the native document cannot also be the STEP output")
    );
    assert_eq!(fs::read(&file).expect("source"), b"source");
}

#[test]
fn native_step_replacement_reports_each_omission_and_cancel_keeps_the_previous_file()
-> ferritecad_types::Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("source.fcad");
    let output = dir.path().join("previous.stp");
    let mut doc = Document::create(&source)?;
    let plate = ferritecad_fixtures::result_sets::plate;
    plate(&mut doc)?;
    let empty = plate(&mut doc)?;
    let suppressed = plate(&mut doc)?;
    doc.write_changes(&[
        EditChange::RenameObject {
            object: empty.body,
            name: "Base".into(),
        },
        EditChange::RemoveObject { object: empty.base },
        EditChange::RenameObject {
            object: suppressed.body,
            name: "Cover".into(),
        },
        EditChange::SetSuppressed {
            object: suppressed.base,
            suppressed: true,
        },
    ])?;
    doc.close()?;
    let mut input = ViewportInput::new();
    let mut exports = Exports {
        format: ModelFormat::Step,
        ..Default::default()
    };
    for cancel in [true, false] {
        fs::write(&output, "previous")?;
        assert!(
            begin_export(
                &mut exports,
                &mut input,
                Some(&source),
                Some(output.clone()),
                |_, _, _, _| unreachable!()
            )
            .is_none()
        );
        assert_eq!(exports.pending(), Some(output.as_path()));
        assert_eq!(exports.format, ModelFormat::Step);
        let (release, wait) = mpsc::channel();
        let (deliver, receive) = mpsc::channel();
        let generation = confirm_export(
            &mut exports,
            &mut input,
            Some(&source),
            ReplaceChoice::Replace,
            |path, replace, _, token| {
                assert!(replace);
                assert_eq!(path, output);
                let from = source.clone();
                let to = path.to_path_buf();
                let ctx = OperationContext::default().with_cancel(token.clone());
                spawn_export(
                    move || {
                        wait.recv_timeout(Duration::from_secs(30)).expect("start");
                        run_step_export(&from, &to, replace, &ctx)
                    },
                    move |outcome| deliver.send(outcome).expect("deliver"),
                )
            },
        )
        .expect("started");
        assert!(exports.running());
        if cancel {
            assert!(cancel_export(&mut exports, &mut input));
        }
        release.send(()).expect("release");
        let result = receive
            .recv_timeout(Duration::from_secs(60))
            .expect("STEP job");
        assert!(finish_step_export(
            &mut exports,
            &mut input,
            generation,
            result
        ));
        assert!(!exports.running());
        if cancel {
            assert!(matches!(exports.status(), ExportStatus::Cancelled { .. }));
            assert_eq!(fs::read(&output)?, b"previous");
        } else {
            let (line, missing) = words(exports.status(), ferritecad_ui::Language::English);
            let view = shown(
                exports.status(),
                &line,
                &missing,
                ferritecad_ui::Language::English,
            )
            .expect("published");
            assert_eq!(line, format!("Partial STEP export: {}", output.display()));
            let size = fs::metadata(&output)?.len();
            let expected = format!(
                "{size} bytes · mm\nOmitted Base: the body is empty\n\
                 Omitted Cover: the shown feature is suppressed"
            );
            assert_eq!(view.step, Some(expected.as_str()));
            assert!(view.stl.is_none() && view.file.is_none() && view.omissions.is_empty());
            assert_eq!(
                fs::read_to_string(&output)?.matches(" = PRODUCT(").count(),
                1
            );
        }
    }
    exports.stop_all();
    Ok(())
}
