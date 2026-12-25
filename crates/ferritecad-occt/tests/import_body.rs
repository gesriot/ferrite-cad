// SPDX-License-Identifier: MIT
#[path = "support/measurement.rs"]
mod measurement;
#[path = "../../ferritecad-fixtures/tests/support/combine_model.rs"]
pub mod model;
use ferritecad_document::*;
use ferritecad_eval::{CacheOutcome, rebuild_cached, rebuild_cold};
use ferritecad_kernel::{GeometryKernel, Measurement, OperationContext, ShapeHandle, SubShapeKind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Result, Vec3};
use model::id;
use std::{fs, path::Path};

fn available() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn properties(k: &mut OcctKernel, shape: ShapeHandle) -> Result<[f64; 5]> {
    let Measurement::Body {
        area,
        volume,
        dimensions: [x, y, z],
        ..
    } = k.measure(shape, None)?
    else {
        unreachable!()
    };
    Ok([area, volume, x, y, z])
}

#[test]
fn canonical_parts_keep_geometry_placement_and_names_on_disk_and_in_cache() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/step/canonical");
    let mut paths = fs::read_dir(root)?
        .map(|e| e.map(|x| x.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    paths.retain(|p| p.extension().is_some_and(|e| e == "step"));
    paths.sort();
    assert_eq!(paths.len(), 7);
    let ctx = OperationContext::default();
    let mut table = measurement::header();
    for (path, count) in paths.into_iter().zip([1, 2, 4, 4, 1, 2, 1]) {
        let case = path
            .file_stem()
            .expect("fixture")
            .to_str()
            .expect("fixture");
        let file = dir.path().join(format!("{case}.fcad"));
        let mut doc = Document::create(&file)?;
        let data = fs::read(path.as_path())?;
        let mut k = OcctKernel::new()?;
        let import = k.import_step(&data)?;
        let source = doc.store_step_import(StepImportRequest {
            object: id(1),
            name: Some("Supplier"),
            source: &data,
            source_name: None,
            import: &import,
            importer: k.identity(),
        })?;
        let ferritecad_exchange::Import::Imported { scene, .. } = import else {
            unreachable!()
        };
        let mut changes = Vec::new();
        let mut expected = Vec::new();
        for (i, leaf) in source.leaves().enumerate() {
            let definition = scene
                .definitions
                .iter()
                .find(|d| d.key == leaf.definition)
                .expect("fixture");
            expected.push(properties(&mut k, definition.shape)?);
            changes.push(EditChange::AddBody {
                object: id(10 + i),
                name: None,
                feature_object: id(20 + i),
                feature_name: None,
                feature: FeatureAddition::StepBody {
                    import: id(1),
                    occurrence: leaf.occurrence,
                },
            });
        }
        assert_eq!(changes.len(), count);
        for shape in scene.shapes() {
            k.release(shape);
        }
        doc.write_changes(&changes)?;
        let version = doc.content_version()?;
        assert!(
            doc.write_changes(&[EditChange::AddBody {
                object: id(70),
                name: None,
                feature_object: id(71),
                feature_name: None,
                feature: FeatureAddition::StepBody {
                    import: id(1),
                    occurrence: source.leaves().next().expect("fixture").occurrence
                }
            }])
            .is_err()
        );
        assert_eq!(doc.content_version()?, version);
        doc.close()?;
        let d = Document::open_read_only(&file)?;
        let mut k = OcctKernel::new()?;
        let b = rebuild_cold(&d, &mut k, &ctx)?;
        assert!(b.all_built(), "{case}: {:?}", b.report());
        let mut rows = Vec::new();
        for (i, original) in expected.iter().enumerate() {
            let feature = id(20 + i);
            let placed = b.shape(feature).expect("fixture");
            for (a, b) in original.iter().zip(properties(&mut k, placed)?) {
                assert!((a - b).abs() <= a.abs() * 1e-12, "{case} {a} vs {b}");
            }
            if case.starts_with("03") && i == 3 {
                assert_eq!(k.projected_bounds(placed, Vec3::X)?, [30., 50.]);
                assert_eq!(k.projected_bounds(placed, Vec3::Y)?, [40., 60.]);
            }
            let names = &b.topology().features[&feature];
            assert_eq!(names.ambiguous().count(), 0, "{case}");
            if case.starts_with("01") {
                let mut labels = vec![];
                for h in names.topology.entities(SubShapeKind::Face) {
                    let text = b.topology().describe(feature, names.entities[&h])?;
                    let label = text
                        .split_once("STEP face #")
                        .expect("fixture")
                        .1
                        .split(' ')
                        .next()
                        .expect("fixture");
                    labels.push(label.parse::<u32>().expect("fixture"));
                }
                labels.sort();
                assert_eq!(labels, [17, 137, 237, 284, 331, 338]);
            }
            let row = measurement::row(&format!("{case}-{i}"), &b, &mut k, feature)?;
            println!("{}", row.split('\t').take(13).collect::<Vec<_>>().join(" "));
            table.push_str(&row);
            table.push('\n');
            rows.push(row);
        }
        b.release_all(&mut k);
        let mut cache = CacheStore::open(
            dir.path().join(format!("{case}-cache")),
            d.meta().document_id,
            k.identity().id(),
            k.identity().version(),
        )?;
        for outcome in [CacheOutcome::Miss, CacheOutcome::Hit] {
            let (b, events) = rebuild_cached(&d, &mut k, &mut cache, &ctx)?;
            for (i, row) in rows.iter().enumerate() {
                let feature = id(20 + i);
                assert!(
                    events
                        .iter()
                        .any(|e| e.feature == feature && e.outcome == outcome),
                    "{case} {events:?}"
                );
                let current = measurement::row(case, &b, &mut k, feature)?;
                assert!(
                    current.split('\t').skip(8).eq(row.split('\t').skip(8)),
                    "{case} {i}"
                );
            }
            b.release_all(&mut k);
        }
        assert_eq!(k.live_shape_count(), 0);
    }
    if let Some(root) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write;
        fs::File::create_new(Path::new(&root).join("import-body.tsv"))?
            .write_all(table.as_bytes())?;
    }
    Ok(())
}
