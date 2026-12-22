// SPDX-License-Identifier: MIT
//! Independent CLI edit and saved-window comparison on a fresh rebuild.
use crate::sessions::tests::tabs::Window;
use ferritecad_document::{Document, EditChange};
use ferritecad_kernel::OperationContext;
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ObjectId, Result};
use std::{collections::BTreeSet, fs, path::Path, process::Command};

pub(crate) fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

pub(crate) fn cli(
    source: &Path,
    dst: &Path,
    changes: &[EditChange],
    code: i32,
) -> Result<serde_json::Value> {
    let input = dst.with_extension("json");
    fs::write(
        &input,
        ferritecad_fixtures::edit_request_json(changes).to_string(),
    )?;
    let version = Document::open_read_only(source)?.content_version()?;
    let output = Command::new(crate::creates::tests::ferritecad())
        .arg("edit")
        .arg(source)
        .arg("--expect-version")
        .arg(version.to_string())
        .arg("--request")
        .arg(input)
        .arg("-o")
        .arg(dst)
        .arg("--json")
        .output()?;
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    assert_eq!(dst.exists(), code == 0);
    Ok(serde_json::from_slice(&output.stdout).expect("CLI response"))
}

pub(crate) fn compare(
    w: &mut Window,
    source: &Path,
    changes: &[EditChange],
    feature: ObjectId,
    expected_faces: u64,
    expected_volume: f64,
) -> Result<()> {
    compare_shapes(w, source, changes, feature, expected_faces, |volume| {
        assert!(
            (volume - expected_volume).abs() < 1e-6,
            "{volume} vs {expected_volume}"
        );
    })
}

pub(crate) fn compare_shapes(
    w: &mut Window,
    source: &Path,
    changes: &[EditChange],
    feature: ObjectId,
    expected_faces: u64,
    check_volume: impl Fn(f64),
) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let saved = dir.path().join("window.fcad");
    let peer = dir.path().join("peer.fcad");
    cli(source, &peer, changes, 0)?;
    assert!(
        w.save(ferritecad_jobs::SaveTarget::As(saved.clone()))
            .published
    );
    let window = Document::open_read_only(&saved)?;
    let peer = Document::open_read_only(&peer)?;
    assert_eq!(window.objects()?, peer.objects()?);
    let measure = |document: &Document| -> Result<_> {
        let mut kernel = OcctKernel::new()?;
        let built =
            ferritecad_eval::rebuild_cold(document, &mut kernel, &OperationContext::default())?;
        assert!(built.all_built(), "{:?}", built.report());
        let (faces, volume) = kernel.shape_stats(built.shape(feature).expect("built result"))?;
        let names = built.topology().features[&feature]
            .bindings
            .keys()
            .copied()
            .collect::<BTreeSet<_>>();
        built.release_all(&mut kernel);
        assert_eq!(faces, expected_faces);
        check_volume(volume);
        Ok((volume, names))
    };
    let (volume, names) = measure(&window)?;
    let (other, peer_names) = measure(&peer)?;
    assert_eq!(names, peer_names);
    assert!((volume - other).abs() < volume.abs() * 1e-7);
    println!(
        "Cold parity: {expected_faces} faces, {volume:.6} mm³, {} names",
        names.len()
    );
    Ok(())
}
