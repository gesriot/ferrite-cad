// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::{Document, ObjectPayload};
use std::collections::BTreeSet;
use std::f64::consts::PI;

// At any height one turn has two flats and two linear ramps. The short
// thread leaves a 0.0001 mm radial land at its shoulder (ADR 0055).
fn shaft(depth: f64) -> f64 {
    let pitch = 2.5;
    let major = 10. - 0.0001;
    let minor = 10. - pitch * 5. * 3_f64.sqrt() / 16.;
    let flank = (major - minor) / (pitch * 3_f64.sqrt());
    let thread_area = PI
        * ((0.75 - 2. * flank) * major * major
            + 0.25 * minor * minor
            + 2. * flank * (major * major + major * minor + minor * minor) / 3.);
    10. * thread_area + 10. * PI * 100. - 12. * 4. * depth
}

fn bracket(thickness: f64) -> f64 {
    (50. * 8. + 28. * 8.) * 24. + 20. * 20. * thickness / 2. - 2. * PI * 2.75_f64.powi(2) * 8.
}

fn tray(height: f64) -> f64 {
    60. * 40. * height - 56. * 36. * (height - 2.)
}

fn volumes(path: &Path, mut expected: Vec<f64>) {
    let document = Document::open_read_only(path).expect("reopen part");
    let mut kernel = ferritecad_occt::OcctKernel::new().expect("kernel");
    let model = ferritecad_eval::rebuild_cold(&document, &mut kernel, &OperationContext::default())
        .expect("cold rebuild");
    assert!(model.all_built(), "{:?}", model.report());
    let mut actual = vec![];
    for object in document.objects().expect("body list") {
        if matches!(object.payload, ObjectPayload::Body(_)) {
            let shape = model.shape(object.id).expect("built body");
            actual.push(kernel.shape_stats(shape).expect("volume").1);
        }
    }
    model.release_all(&mut kernel);
    actual.sort_by(f64::total_cmp);
    expected.sort_by(f64::total_cmp);
    eprintln!("volumes {actual:?}, expected {expected:?}");
    assert_eq!(actual.len(), expected.len());
    for (v, want) in actual.into_iter().zip(expected) {
        assert!((v - want).abs() < want * 1e-7, "{v} vs {want}");
    }
}

// Inspect the published binary triangles after the conversion to f32.
// Every oriented edge must occur once, with exactly one reverse.
pub(super) fn closed(path: &Path) -> f64 {
    let bytes = fs::read(path).expect("STL");
    let count = u32::from_le_bytes(bytes[80..84].try_into().expect("triangle count")) as usize;
    assert!(count > 0);
    assert_eq!(bytes.len(), 84 + 50 * count);
    let mut edges = BTreeSet::new();
    let mut volume = 0.;
    for triangle in bytes[84..].as_chunks::<50>().0 {
        let points: [[f64; 3]; 3] = std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                let pos = 12 + 12 * i + 4 * j;
                let v = f32::from_le_bytes(triangle[pos..pos + 4].try_into().expect("coordinate"));
                assert!(v.is_finite());
                f64::from(v) + 0.
            })
        });
        let bits = points.map(|p| p.map(f64::to_bits));
        for i in 0..3 {
            let pair = (bits[i], bits[(i + 1) % 3]);
            assert_ne!(pair.0, pair.1);
            assert!(edges.insert(pair), "duplicate directed edge");
        }
        let [a, b, c] = points;
        for (i, component) in a.into_iter().enumerate() {
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            volume += component * (b[j] * c[k] - b[k] * c[j]) / 6.;
        }
    }
    assert!(
        edges.iter().all(|&(a, b)| edges.contains(&(b, a))),
        "open mesh"
    );
    eprintln!("{path:?}: {count} triangles, closed, volume {volume}");
    volume
}

pub(super) fn expected(name: &str, resized: bool) -> Vec<f64> {
    match name {
        "box" => vec![
            tray(if resized { 22. } else { 10. }),
            65. * 45. * 7. - 61. * 41. * 5.,
        ],
        "shaft" => vec![shaft(if resized { 4. } else { 3. })],
        "bracket" => vec![bracket(if resized { 4. } else { 3. })],
        _ => unreachable!(),
    }
}

pub(super) fn before(path: &Path, name: &str) {
    volumes(path, expected(name, false));
}

pub(super) fn check(root: &Path, name: &str) {
    let expected = expected(name, true);
    let document = root.join(format!("{name}.fcad"));
    volumes(&document, expected.clone());
    let names = match name {
        "box" => vec!["Plate", "Box"],
        _ => vec![name],
    };
    let mut parts = vec![document];
    for (stem, want) in names.into_iter().zip(expected) {
        let path = root.join(format!("{stem}.stl"));
        let mesh = closed(&path);
        assert!(
            (mesh - want).abs() < want * 0.005,
            "STL volume {mesh} vs {want}"
        );
        parts.push(path);
    }
    if let Some(dir) = std::env::var_os("FCAD_FIRST_PARTS") {
        for path in parts {
            fs::copy(&path, Path::new(&dir).join(path.file_name().expect("name")))
                .expect("copy part");
        }
    }
}
