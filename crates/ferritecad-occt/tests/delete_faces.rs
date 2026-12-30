// SPDX-License-Identifier: MIT
#[path = "support/direct.rs"]
pub mod direct;
#[path = "support/measurement.rs"]
mod measurement;
use direct::{stock::id, *};
use ferritecad_document::*;
use ferritecad_eval::RebuildResult;
use ferritecad_kernel::SubShapeKind as Kind;
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ObjectId, Result};
use std::{collections::BTreeSet, fmt::Write, path::Path};

fn names(b: &RebuildResult, at: ObjectId) -> BTreeSet<ferritecad_types::ContentHash> {
    let f = &b.topology().features[&at];
    f.topology
        .entities(Kind::Face)
        .map(|h| f.entities[&h].digest)
        .collect()
}

#[test]
fn remove_whole_details_and_recover_the_original_six_named_faces() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let mut table = measurement::header();
    for (case, count) in [
        ("through", 1),
        ("drill", 2),
        ("flat", 2),
        ("countersink", 2),
        ("counterbore", 3),
        ("boss", 5),
        ("pocket", 5),
        ("round", 1),
        ("chamfer", 1),
        ("chain", 4),
        ("stacked", 4),
    ] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("part.fcad");
        let mut k = OcctKernel::new()?;
        let (mut doc, at) = part(&path, &mut k, case)?;
        let b = build(&doc, &mut k)?;
        let faces = detail(&b, at);
        assert_eq!(faces.len(), count, "{case}");
        let original = names(&b, id(3));
        b.release_all(&mut k);
        doc.write_changes(&[append(20, FeatureAddition::DeleteFaces { faces })])?;
        doc.close()?;
        let doc = Document::open_read_only(&path)?;
        let b = build(&doc, &mut k)?;
        let shape = b.shape(id(20)).expect("healed plate");
        assert!(k.is_valid(shape)?);
        let (n, v) = k.shape_stats(shape)?;
        assert_eq!(n, 6);
        assert!((v - 24000.).abs() < 1e-7, "{case} {v}");
        assert_eq!(names(&b, id(20)), original, "{case}");
        assert_eq!(b.topology().features[&id(20)].ambiguous().count(), 0);
        writeln!(table, "{}", measurement::row(case, &b, &mut k, id(20))?).expect("table");
        b.release_all(&mut k);
    }
    if let Some(dir) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write;
        std::fs::File::create_new(Path::new(&dir).join("delete-faces.tsv"))?
            .write_all(table.as_bytes())?;
    }
    Ok(())
}

#[test]
fn a_kernel_refusal_never_returns_the_predecessor_or_a_partial_repair() -> Result<()> {
    use ferritecad_kernel::{FaceSurface, GeometryKernel, OperationContext};
    use ferritecad_types::ErrorKind;
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let (doc, at) = part(&dir.path().join("bore.fcad"), &mut k, "through")?;
    let b = build(&doc, &mut k)?;
    let shape = b.shape(at).expect("bore");
    let before = k.shape_stats(shape)?;
    let count = k.live_shape_count();
    let f = &b.topology().features[&at];
    let all: Vec<_> = f.topology.entities(Kind::Face).collect();
    let wall = *all
        .iter()
        .find(|h| matches!(k.face_surface(**h), Ok(FaceSurface::Cylinder { .. })))
        .expect("wall");
    let side = *all
        .iter()
        .find(|h| k.face_plane(**h).is_ok_and(|(_, n, _)| n[0].abs() > 0.99))
        .expect("side");
    for faces in [vec![side], vec![wall, side], all] {
        let error = k
            .delete_faces(shape, &faces, &OperationContext::default())
            .expect_err("cannot close");
        assert_eq!(error.kind(), ErrorKind::Kernel);
        assert_eq!(k.live_shape_count(), count);
        assert_eq!(k.shape_stats(shape)?, before);
    }
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn the_archive_restores_the_original_names_after_filling_a_countersink() -> Result<()> {
    use ferritecad_eval::{CacheOutcome, rebuild_cached};
    use ferritecad_kernel::{GeometryKernel, OperationContext};
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let (mut doc, at) = part(&dir.path().join("stock.fcad"), &mut k, "countersink")?;
    let b = build(&doc, &mut k)?;
    let mut faces = detail(&b, at);
    let original = names(&b, id(3));
    b.release_all(&mut k);
    doc.write_changes(&[append(
        20,
        FeatureAddition::DeleteFaces {
            faces: faces.clone(),
        },
    )])?;
    let mut cache = CacheStore::open(
        dir.path().join("cache"),
        doc.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    for want in [CacheOutcome::Miss, CacheOutcome::Hit] {
        let ctx = OperationContext::default();
        let (warm, events) = rebuild_cached(&doc, &mut k, &mut cache, &ctx)?;
        assert!(
            events
                .iter()
                .any(|e| e.feature == id(20) && e.outcome == want)
        );
        assert_eq!(names(&warm, id(20)), original);
        warm.release_all(&mut k);
        if want == CacheOutcome::Miss {
            faces.reverse();
            doc.write_changes(&[EditChange::SetFaces {
                object: id(20),
                faces: faces.clone(),
            }])?;
        }
    }
    Ok(())
}

#[test]
fn the_end_of_a_smooth_spline_band_refuses_before_extending_the_sides() -> Result<()> {
    use ferritecad_kernel::{GeometryKernel, OperationContext};
    if !native() {
        return Ok(());
    }
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/step/interoperability/c3d-ap203-complex-assembly.stp");
    let mut kernel = OcctKernel::new()?;
    let imported = kernel.import_step(&std::fs::read(file)?)?;
    let scene = imported.scene().expect("assembly");
    let mut ends = 0;
    for shape in scene.shapes() {
        let topology = kernel.shape_topology(shape)?;
        if topology.entities(Kind::Face).count() != 6 {
            continue;
        }
        let planes: Vec<_> = topology
            .entities(Kind::Face)
            .filter_map(|face| {
                kernel
                    .face_plane(face)
                    .ok()
                    .map(|(_, _, area)| (face, area))
            })
            .collect();
        if planes.len() != 2
            || planes
                .iter()
                .any(|(_, a)| (a - std::f64::consts::PI).abs() > 0.001)
        {
            continue;
        }
        for (face, _) in planes {
            let error = kernel
                .delete_faces(shape, &[face], &OperationContext::default())
                .expect_err("no continuation to an intersection");
            assert_eq!(
                error.to_string(),
                concat!(
                    "geometry kernel failure: deleting faces: ",
                    "cannot close a smooth band of spline surfaces"
                )
            );
            ends += 1;
        }
    }
    for shape in scene.shapes() {
        kernel.release(shape);
    }
    assert_eq!(ends, 2);
    Ok(())
}
