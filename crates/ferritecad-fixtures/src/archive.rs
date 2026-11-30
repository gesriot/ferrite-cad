// SPDX-License-Identifier: MIT
//! Comparing native rebuild measurements with a cold reference.

use ferritecad_eval::{CacheEvent, CacheOutcome};
use ferritecad_kernel::{GeometryKernel, ShapeHandle, archive_error_fraction};
use ferritecad_types::Vec3;

/// Whether a cached rebuild restored any feature from its archive.
///
/// A feature computed from restored geometry inherits its last-bit differences, so
/// once anything is restored the whole rebuild compares at archive precision. A
/// rebuild with only misses must still reproduce the cold result exactly.
pub fn restored_any(events: &[CacheEvent]) -> bool {
    events
        .iter()
        .any(|event| event.outcome == CacheOutcome::Hit)
}

/// Compare a scalar at its physical scale. A rebuild using only misses must be exact.
#[track_caller]
pub fn assert_measurement(fresh: f64, actual: f64, scale: f64, from_archive: bool) {
    if from_archive {
        let fraction = archive_error_fraction(fresh, actual, scale);
        if fraction > 0.0 {
            eprintln!("archive tolerance fraction {fraction:e} (fresh={fresh}, restored={actual})");
        }
        assert!(
            fraction <= 1.0,
            "{fresh} versus {actual} at scale {scale}: {fraction:e}"
        );
    } else {
        assert_eq!(fresh.to_bits(), actual.to_bits(), "{fresh} versus {actual}");
    }
}

/// Compare a volume, area or radius using its fresh magnitude as the scale.
#[track_caller]
pub fn assert_magnitude(fresh: f64, actual: f64, from_archive: bool) {
    assert_measurement(fresh, actual, fresh.abs(), from_archive);
}

/// Measure the bounding-box diagonal used as the scale for model coordinates.
pub fn bounds_diagonal(kernel: &mut impl GeometryKernel, shape: ShapeHandle) -> f64 {
    [Vec3::X, Vec3::Y, Vec3::Z]
        .map(|axis| {
            let [lo, hi] = kernel.projected_bounds(shape, axis).expect("model bounds");
            hi - lo
        })
        .into_iter()
        .fold(0.0, f64::hypot)
}

/// Preserve the surface sequence and kinds, comparing cylinder radii at archive precision.
#[track_caller]
pub fn assert_surfaces(
    fresh: &[ferritecad_kernel::FaceSurface],
    actual: &[ferritecad_kernel::FaceSurface],
    from_archive: bool,
) {
    use ferritecad_kernel::FaceSurface::Cylinder;
    assert_eq!(fresh.len(), actual.len());
    for (a, b) in fresh.iter().zip(actual) {
        match (a, b) {
            (Cylinder { radius: a }, Cylinder { radius: b }) => {
                assert_magnitude(*a, *b, from_archive)
            }
            _ => assert_eq!(a, b),
        }
    }
}
