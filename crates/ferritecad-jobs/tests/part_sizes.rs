// SPDX-License-Identifier: MIT
#[allow(dead_code)]
#[path = "../../ferritecad-fixtures/tests/support/hole_model.rs"]
mod housing;
use ferritecad_document::*;
use ferritecad_fixtures::{
    datum_planes::{circle, sweep_face},
    result_sets::{extrusion, rectangle},
};
use ferritecad_jobs::{
    DocumentSession, EditRequest,
    drawing::Sheet,
    edit_copy,
    sizes::{self, Format},
};
use ferritecad_kernel::{NamingInput, OperationContext, ProgressSink, SubShapeKind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{
    CadError, ContentHash, Dimension, ObjectId, Result, StableEntityId, Transform, Unit,
};
use housing::{id, number};
use std::{fs, path::Path};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
fn length(name: &str, value: &str) -> EditChange {
    EditChange::AddParameter {
        object: id(10),
        name: name.into(),
        dimension: Dimension::Length,
        expression: value.into(),
    }
}
fn driver(object: ObjectId, name: &str) -> EditChange {
    EditChange::SetExpressionText {
        object,
        slot: ExpressionSlot::ExtrudeDistance,
        source: name.into(),
    }
}
fn install(doc: &mut Document, csv: &str) -> Result<SizeTable> {
    let table = SizeTable::from_csv(csv, &doc.objects()?, doc.sizes()?.as_ref())?;
    doc.write_changes(&[EditChange::SetSizes(Box::new(table))])?;
    Ok(doc.sizes()?.expect("table"))
}
fn plate(path: &Path) -> Result<Document> {
    let mut doc = Document::create(path)?;
    let p = ferritecad_fixtures::result_sets::plate(&mut doc)?;
    doc.write_changes(&[length("depth", "10 mm"), driver(p.base, "depth")])?;
    Ok(doc)
}

#[test]
fn check_and_refuse_a_broken_size_without_moving_the_session() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("block.fcad");
    let mut doc = plate(&path)?;
    let table = install(&mut doc, "Size,depth\nA,5\nBroken,-2\nB,")?;
    doc.close()?;
    let bytes = fs::read(&path)?;
    let mut kernel = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let rows = sizes::check(&path, &mut kernel, &ctx)?;
    assert_eq!(rows.len(), 3);
    let first = rows[0].result.as_ref().expect("A");
    assert!((first.volume_mm3 - 12000.).abs() < 1e-6);
    assert!((first.bounds_mm[2][1] - 5.).abs() < 1e-6);
    let problem = rows[1].result.as_ref().expect_err("negative depth");
    assert!(
        problem.contains("Broken") && problem.to_lowercase().contains("extrud"),
        "{problem}"
    );
    assert!((rows[2].result.as_ref().expect("B").volume_mm3 - 24000.).abs() < 1e-6);
    assert_eq!(fs::read(&path)?, bytes);
    let mut session = DocumentSession::open(&path)?;
    let before = session.current().version();
    for name in ["Broken", "B"] {
        let step = session.begin_step().run(|source, expected, destination| {
            edit_copy(
                &EditRequest {
                    source: source.into(),
                    expected,
                    changes: vec![table.selected(name)?],
                    destination: destination.into(),
                },
                &mut kernel,
                &ctx,
            )?;
            Ok(())
        });
        if name == "Broken" {
            use ferritecad_eval::RebuildRefusal;
            let Err(error) = step else {
                return Err(CadError::input("negative depth should be refused"));
            };
            for text in [
                RebuildRefusal::window(&error, session.current().units()),
                RebuildRefusal::diagnostic(&error),
                RebuildRefusal::message(&error),
            ] {
                assert!(
                    text.contains(name) && text.to_lowercase().contains("extrud"),
                    "{text}"
                );
            }
            assert_eq!(session.current().version(), before);
            assert!(!session.can_undo());
        } else {
            session.commit_step(step?)?;
            assert_eq!(session.undo_depth(), 1);
            session.commit_move(session.begin_undo().expect("one undo"))?;
            assert_eq!(session.current().version(), before);
        }
    }
    Ok(())
}

#[test]
fn export_each_size_preflight_collisions_and_cancel_between_files() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("block.fcad");
    let mut doc = plate(&path)?;
    install(&mut doc, "Size,depth\nA/1,5\nB,11\nA?1,12")?;
    doc.close()?;
    let out = dir.path().join("files");
    fs::create_dir(&out)?;
    let ctx = OperationContext::default();
    assert!(sizes::export(&path, &out, &[], Format::Stl, OcctKernel::new, &ctx).is_err());
    assert_eq!(fs::read_dir(&out)?.count(), 0);
    for f in [Format::Stl, Format::ThreeMf, Format::Step, Format::Pdf] {
        let report = sizes::export(
            &path,
            &out,
            &["A/1".into(), "B".into()],
            f,
            OcctKernel::new,
            &ctx,
        )?;
        assert!(report.failures.is_empty(), "{report:?}");
        let files = report.files;
        assert_eq!(files.len(), 2);
        let a = fs::read(&files[0])?;
        let b = fs::read(&files[1])?;
        assert!(a.len() > 84 && b.len() > 84);
        assert!(a != b, "{f:?} wrote the same size twice");
        if f == Format::Stl {
            let top = |data: &[u8]| {
                data[84..]
                    .as_chunks::<50>()
                    .0
                    .iter()
                    .flat_map(|tri| tri[12..48].as_chunks::<12>().0.iter())
                    .map(|p| f32::from_le_bytes(p[8..].try_into().expect("coordinate")))
                    .fold(0., f32::max)
            };
            assert_eq!((top(&a), top(&b)), (5., 11.));
        }
    }
    let cancel = ctx.cancel().clone();
    let ctx = ctx.with_progress(ProgressSink::new(move |_| cancel.cancel()));
    assert!(
        sizes::export(
            &path,
            dir.path(),
            &["B".into(), "A/1".into()],
            Format::Stl,
            OcctKernel::new,
            &ctx
        )
        .is_err()
    );
    assert_eq!(
        fs::read(dir.path().join("block-B.stl"))?,
        fs::read(out.join("block-B.stl"))?
    );
    assert!(!dir.path().join("block-A_1.stl").exists());
    Ok(())
}

fn case(path: &Path) -> Result<Document> {
    let mut doc = housing::plate(
        path,
        Unit::Millimeter,
        3.,
        vec![housing::centre(1, 10., 10.)?, housing::centre(2, 50., 30.)?],
    )?;
    doc.write_changes(&[
        EditChange::AddSketch {
            object: id(8),
            name: None,
            sketch: rectangle(id(5), [2., 2.], [58., 38.])?,
        },
        EditChange::AddFeature {
            object: id(9),
            name: None,
            body: id(2),
            feature: extrusion(id(8), SolidOperation::Cut, 30.)?,
        },
        housing::add(FeatureAddition::Boss {
            sketch: id(6),
            reversed: false,
            extent: BossExtent::Height { height: number(6.) },
            bore: number(3.),
            diameter: number(7.),
            draft: number(0.),
            fillet: number(0.),
        }),
        length("height", "10 mm"),
        driver(id(3), "height"),
    ])?;
    Ok(doc)
}

#[test]
fn check_and_refuse_a_size_whose_pocket_misses_the_body() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("housing.fcad");
    let mut doc = case(&source)?;
    let t = install(&mut doc, "Size,height\nStandard,10\nToo flat,1")?;
    let expected = DocumentVersion {
        document_id: doc.meta().document_id,
        content: doc.content_version()?,
    };
    doc.close()?;
    let destination = dir.path().join("flat.fcad");
    let Err(error) = edit_copy(
        &EditRequest {
            source,
            expected,
            changes: vec![t.selected("Too flat")?],
            destination: destination.clone(),
        },
        &mut OcctKernel::new()?,
        &OperationContext::default(),
    ) else {
        return Err(CadError::input("pocket starts above the top face"));
    };
    use ferritecad_eval::RebuildRefusal;
    for text in [
        RebuildRefusal::window(&error, Default::default()),
        RebuildRefusal::diagnostic(&error),
        RebuildRefusal::message(&error),
    ] {
        assert!(text.contains("Too flat"), "{text}");
    }
    assert!(!destination.exists());
    Ok(())
}

fn round_part(path: &Path, washer: bool) -> Result<Document> {
    let mut doc = Document::create(path)?;
    let mut profile = circle(id(1), [0., 0.], 5.)?;
    let outer = profile.curves[0].id;
    let mut changes = vec![EditChange::AddDatumPlane {
        object: id(1),
        name: None,
        plane: DatumPlane::Fixed {
            placement: Transform::IDENTITY,
        },
    }];
    if washer {
        profile.curves.extend(circle(id(1), [0., 0.], 2.)?.curves);
        for (c, text) in profile.curves.iter().zip(["bore * 1.25", "bore / 2"]) {
            profile.constraints.push(SketchConstraint {
                id: StableEntityId::new(),
                rule: SketchConstraintRule::Radius {
                    curve: c.id,
                    radius: Expression::new(text, 1.)?,
                },
            });
        }
        changes.push(length("bore", "4 mm"));
    } else {
        changes.push(length("length", "22 mm"));
    }
    changes.extend([
        EditChange::AddSketch {
            object: id(4),
            name: None,
            sketch: profile,
        },
        EditChange::AddBody {
            object: id(2),
            name: None,
            feature_object: id(3),
            feature_name: None,
            feature: extrusion(id(4), SolidOperation::NewBody, 2.)?,
        },
        driver(id(3), if washer { "bore / 4" } else { "length" }),
    ]);
    doc.write_changes(&changes)?;
    if !washer {
        let mut kernel = OcctKernel::new()?;
        let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &Default::default())?;
        let face = sweep_face(&built, &mut kernel, id(3), NamingInput::Curve(outer))?;
        built.release_all(&mut kernel);
        doc.write_changes(&[EditChange::AddFeature {
            object: id(7),
            body: id(2),
            name: None,
            feature: FeatureAddition::Thread {
                faces: vec![face],
                spec: ThreadSpec {
                    size: 10.,
                    pitch: 1.5,
                    length_mm: Some(12.),
                    clearance_mm: 0.,
                    left_handed: false,
                    reversed: false,
                    chamfer: false,
                    cosmetic: false,
                },
            },
        }])?;
    }
    Ok(doc)
}
fn sheet(doc: &Document) -> Result<Sheet> {
    Sheet::read(
        doc,
        &Default::default(),
        OcctKernel::new,
        &Default::default(),
    )
}
fn geometry(doc: &Document) -> Result<(f64, Vec<(ObjectId, ContentHash)>)> {
    let mut k = OcctKernel::new()?;
    let built = ferritecad_eval::rebuild_cold(doc, &mut k, &Default::default())?;
    assert!(built.all_built(), "{:?}", built.report());
    let volume = k.shape_stats(built.shape(id(2)).expect("part"))?.1;
    let mut names = vec![];
    for (feature, f) in &built.topology().features {
        for (h, n) in &f.entities {
            if h.kind() == SubShapeKind::Face {
                names.push((*feature, n.digest));
            }
        }
    }
    names.sort();
    built.release_all(&mut k);
    Ok((volume, names))
}
fn compare(mut doc: Document, csv: &str) -> Result<()> {
    let mut s = sheet(&doc)?;
    s.auto()?;
    doc.write_changes(&[EditChange::SetDrawing(Box::new(s.plan))])?;
    let path = doc.path().with_extension("manual.fcad");
    doc.snapshot_to(&path)?;
    let mut manual = Document::open(&path)?;
    let table = install(&mut doc, csv)?;
    for row in &table.rows {
        doc.write_changes(&[table.selected(&row.name)?])?;
        let mut changes = vec![EditChange::SetParameter {
            object: id(10),
            expression: row.cells[0].clone(),
        }];
        if row.cells.len() > 1 {
            changes.push(EditChange::SetSuppressed {
                object: id(7),
                suppressed: row.cells[1] == "false",
            });
        }
        manual.write_changes(&changes)?;
        let (volume, names) = geometry(&doc)?;
        let (v, expected) = geometry(&manual)?;
        assert_eq!(names, expected);
        assert!((volume - v).abs() <= v * 1e-7);
        let (a, b) = (sheet(&doc)?.page(), sheet(&manual)?.page());
        assert!(a.labels().any(|label| label.text == row.name));
        let labels = |p: &ferritecad_jobs::drawing::Page| {
            p.dimensions
                .iter()
                .map(|d| d.label.text.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(labels(&a), labels(&b));
        // Exclude the title block, which has an extra size cell.
        let ink = |p: &ferritecad_jobs::drawing::Page| {
            p.lines()
                .filter(|l| l.points.iter().all(|pt| pt[1] < p.size[1] - 30.))
                .map(|l| l.points.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ink(&a), ink(&b));
    }
    Ok(())
}

#[test]
fn housing_and_threaded_bolt_match_manual_edits() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    compare(
        case(&dir.path().join("case.fcad"))?,
        &format!(
            "Size,height,enabled:{}\nA,10,true\nB,11,false\nC,12,true\nD,14,false",
            id(7)
        ),
    )?;
    compare(
        round_part(&dir.path().join("bolt.fcad"), false)?,
        "Size,length\nShort,18\nLong,30",
    )
}
#[test]
fn ten_washers_match_manual_edits() -> Result<()> {
    if !native() || !ferritecad_eval::solver_available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut text = String::from("Size,bore\n");
    for i in 3..=12 {
        text.push_str(&format!("M{i},{i} mm\n"));
    }
    compare(round_part(&dir.path().join("washer.fcad"), true)?, &text)
}

#[test]
fn five_hundred_size_histories_reopen_after_each_step() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("steps.fcad");
    let mut doc = Document::create(&path)?;
    doc.write_changes(&[length("depth", "10")])?;
    install(&mut doc, "Size,depth\nA,\nB,20\nC,30")?;
    doc.close()?;
    let mut state = 731_u64;
    let mut random = || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        state >> 32
    };
    for _ in 0..500 {
        let mut session = DocumentSession::open(&path)?;
        let mut expected = (0usize, [10u64, 20, 30], true, 10u64);
        let mut history = Vec::new();
        for _ in 0..10 {
            let current = session.current();
            let doc = Document::open_read_only(current.path())?;
            let mut table = doc.sizes()?.expect("table");
            let previous = expected;
            let edit = match random() % 6 {
                0 => {
                    expected.0 = (random() % 3) as usize;
                    Some(table.selected(&table.rows[expected.0].name)?)
                }
                1 => {
                    let n = random() % 100 + 1;
                    if expected.2 {
                        expected.1[expected.0] = n;
                    } else {
                        expected.3 = n;
                    }
                    Some(EditChange::SetParameter {
                        object: id(10),
                        expression: n.to_string(),
                    })
                }
                2 if session.can_undo() => {
                    session.commit_move(session.begin_undo().expect("undo"))?;
                    expected = history.pop().expect("prior state");
                    None
                }
                3 => {
                    if expected.2 {
                        table.remove_column(0);
                    } else {
                        table.add_column(&doc.object(id(10))?.expect("parameter"))?;
                        expected.1 = [expected.3; 3];
                    }
                    expected.2 = !expected.2;
                    Some(EditChange::SetSizes(Box::new(table)))
                }
                4 => Some(EditChange::RenameParameter {
                    object: id(10),
                    name: format!("p{}", random()),
                }),
                _ => None,
            };
            doc.close()?;
            if let Some(change) = edit {
                let step = session.begin_step().run(|src, _, dst| {
                    Document::open_read_only(src)?.snapshot_to(dst)?;
                    let mut next = Document::open(dst)?;
                    next.write_changes(&[change])?;
                    next.close()
                })?;
                if matches!(
                    session.commit_step(step)?,
                    ferritecad_jobs::StepCommit::Accepted
                ) {
                    history.push(previous);
                }
            }
            let saved = Document::open_read_only(session.current().path())?;
            let t = saved.sizes()?.expect("reopened table");
            assert_eq!(t.active, ["A", "B", "C"][expected.0]);
            let ObjectPayload::Parameter(p) = saved.object(id(10))?.expect("parameter").payload
            else {
                unreachable!()
            };
            assert_eq!(
                p.expression.value(),
                if expected.2 {
                    expected.1[expected.0]
                } else {
                    expected.3
                } as f64
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "local timing comparison on a quiet machine"]
fn time_sixty_operation_housing() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("case.fcad");
    let mut doc = case(&path)?;
    for i in 0..57 {
        doc.write_changes(&[EditChange::AddFeature {
            object: ObjectId::new(),
            body: id(2),
            name: None,
            feature: FeatureAddition::MoveBody {
                motion: Motion::Translate {
                    x: number(if i % 2 == 0 { 1. } else { -1. }),
                    y: number(0.),
                    z: number(0.),
                },
            },
        }])?;
    }
    assert_eq!(
        doc.objects()?
            .iter()
            .filter(|o| o.payload.kind().is_some_and(ObjectKind::is_feature))
            .count(),
        60
    );
    let manual = dir.path().join("manual.fcad");
    doc.snapshot_to(&manual)?;
    let t = install(&mut doc, "Size,height\nA,10\nB,12")?;
    doc.close()?;
    let mut k = OcctKernel::new()?;
    let ctx = OperationContext::default();
    let mut times = [Vec::new(), Vec::new()];
    for i in 0..22 {
        for j in [i % 2, 1 - i % 2] {
            let src = if j == 0 { &manual } else { &path };
            let doc = Document::open_read_only(src)?;
            let expected = DocumentVersion {
                document_id: doc.meta().document_id,
                content: doc.content_version()?,
            };
            doc.close()?;
            let change = if j == 0 {
                EditChange::SetParameter {
                    object: id(10),
                    expression: "12".into(),
                }
            } else {
                t.selected("B")?
            };
            let request = EditRequest {
                source: src.into(),
                expected,
                changes: vec![change],
                destination: dir.path().join(format!("{i}-{j}.fcad")),
            };
            let start = std::time::Instant::now();
            edit_copy(&request, &mut k, &ctx)?;
            if i >= 2 {
                times[j].push(start.elapsed().as_secs_f64() * 1000.);
            }
        }
    }
    let [single, row] = times.map(|mut t| {
        t.sort_by(f64::total_cmp);
        t[9].midpoint(t[10])
    });
    eprintln!(
        "60 features, 20 paired runs, median ms: parameter {single:.3}, size {row:.3}, delta {:.2}%",
        100. * (row / single - 1.)
    );
    assert!(row <= single * 1.1);
    Ok(())
}

#[test]
fn feature_columns_use_unique_tree_labels_or_stable_ids() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("labels.fcad"))?;
    let p = ferritecad_fixtures::result_sets::plate(&mut doc)?;
    let mut objects = doc.objects()?;
    let by_id = format!("Size,enabled:{}\nTall,TRUE\nShort,FALSE", p.base);
    let table = SizeTable::from_csv(&by_id, &objects, None)?;
    let csv = table.to_csv(&objects, false)?;
    assert_eq!(csv, "Size,Base enabled\r\nTall,true\r\nShort,false\r\n");
    let mut other = objects
        .iter()
        .find(|o| o.id == p.base)
        .expect("Base")
        .clone();
    other.id = ObjectId::new();
    objects.push(other);
    let err = SizeTable::from_csv(&csv, &objects, None).expect_err("ambiguous");
    assert!(err.to_string().contains("row 1, column 2"));
    assert!(
        table
            .to_csv(&objects, false)?
            .contains(&format!("enabled:{}", p.base))
    );
    assert_eq!(
        SizeTable::from_csv(&by_id, &objects, None)?.columns,
        [p.base]
    );
    objects.pop();
    objects
        .iter_mut()
        .find(|o| o.id == p.base)
        .expect("base")
        .name = Some("Boss; \"left\", 1".into());
    for sep in [false, true] {
        let out = table.to_csv(&objects, sep)?;
        assert_eq!(SizeTable::from_csv(&out, &objects, None)?.columns, [p.base]);
    }
    Ok(())
}

#[test]
fn export_continues_after_broken_size_and_replaces_only_reviewed_files() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("private.fcad");
    let mut doc = plate(&path)?;
    install(&mut doc, "Size,depth\nSlim,5\nBroken,-1\nTall,15")?;
    doc.close()?;
    let out = dir.path();
    let alias = out.join("Plate.fcad");
    let plan = || sizes::ExportPlan::read(&path, &alias, out, &[], Format::Stl);
    let first = out.join("Plate-Slim.stl");
    let last = out.join("Plate-Tall.stl");
    fs::write(&first, "first")?;
    let reviewed = plan()?;
    assert_eq!(
        reviewed
            .outputs()
            .iter()
            .map(|o| o.exists)
            .collect::<Vec<_>>(),
        [true, false, false]
    );
    fs::write(&last, "late")?;
    let run = |p: &sizes::ExportPlan| {
        p.run(
            &path,
            ferritecad_jobs::Existing::Replace,
            OcctKernel::new,
            &OperationContext::default(),
        )
    };
    assert!(run(&reviewed).is_err());
    assert_eq!(fs::read(&first)?, b"first");
    assert_eq!(fs::read(&last)?, b"late");
    let report = run(&plan()?)?;
    assert_eq!(report.files, [first.clone(), last.clone()]);
    assert!(fs::read(first)?.len() > 84 && fs::read(last)?.len() > 84);
    assert_eq!(report.failures.len(), 1);
    assert_eq!(report.failures[0].0, "Broken");
    assert!(!report.failures[0].1.contains("Broken"));
    assert!(report.failures[0].1.to_lowercase().contains("extrud"));
    assert!(!out.join("Plate-Broken.stl").exists());
    Ok(())
}

#[cfg(unix)]
#[test]
fn export_reports_a_read_only_folder_without_leaving_partial_files() -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("block.fcad");
    let mut doc = plate(&path)?;
    install(&mut doc, "Size,depth\nSmall,5\nLarge,8")?;
    doc.close()?;
    let out = dir.path().join("read-only");
    fs::DirBuilder::new().mode(0o555).create(&out)?;
    // A privileged test runner can write through directory mode bits.
    if fs::write(out.join("probe"), []).is_ok() {
        return Ok(());
    }
    let report = sizes::export(
        &path,
        &out,
        &[],
        Format::Stl,
        OcctKernel::new,
        &OperationContext::default(),
    )?;
    assert!(report.files.is_empty());
    assert_eq!(report.failures.len(), 2);
    assert!(
        report
            .failures
            .iter()
            .all(|(_, reason)| reason.contains("Cannot write") && !reason.contains(".partial"))
    );
    assert_eq!(fs::read_dir(&out)?.count(), 0);
    Ok(())
}

#[test]
fn a_csv_in_the_system_encoding_says_how_to_save_it() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let doc = plate(&dir.path().join("block.fcad"))?;
    let csv = dir.path().join("sizes.csv");
    // "М4" with a Cyrillic letter, as plain CSV from a Russian spreadsheet.
    fs::write(&csv, b"Size;depth\r\n\xcc4;5 mm\r\n")?;
    let refused = sizes::read_csv(&doc, &csv).expect_err("Windows-1251");
    assert!(refused.to_string().contains("CSV UTF-8"), "{refused}");
    fs::write(&csv, "Size;depth\r\nМ4;5 mm\r\n")?;
    assert_eq!(sizes::read_csv(&doc, &csv)?.rows[0].name, "М4");
    Ok(())
}

#[test]
fn size_files_start_with_one_utf8_signature_and_read_with_or_without_it() -> Result<()> {
    let root = tempfile::tempdir()?;
    let path = root.path().join("plate.fcad");
    let mut doc = plate(&path)?;
    let expected = install(&mut doc, "Size,depth\r\nД1,40.5\r\nД2,20\r\n")?;
    doc.close()?;
    let doc = Document::open_read_only(&path)?;
    for semicolon in [false, true] {
        let file = root.path().join(format!("sizes-{semicolon}.csv"));
        sizes::export_csv(&path, &file, semicolon, &OperationContext::default())?;
        let bytes = fs::read(&file)?;
        assert!(bytes.starts_with(b"\xef\xbb\xbfSize"));
        let plain = expected.to_csv(&doc.objects()?, semicolon)?;
        assert_eq!(&bytes[3..], plain.as_bytes());
        let read = sizes::read_csv(&doc, &file)?;
        assert_eq!(read.columns, expected.columns);
        assert_eq!(read.rows, expected.rows);
        assert_eq!(read.active, expected.active);
        fs::write(&file, &bytes[3..])?;
        let plain = sizes::read_csv(&doc, &file)?;
        assert_eq!(plain.columns, read.columns);
        assert_eq!(plain.rows, read.rows);
        assert_eq!(plain.active, read.active);
    }
    Ok(())
}
