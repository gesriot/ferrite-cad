// SPDX-License-Identifier: MIT
//! How far apart the lines of a reference grid should be.
//!
//! A model drawn against nothing has no scale and no orientation. A planar
//! part looks the same at any zoom, a symmetric one looks the same from
//! several directions, and after an orbit there is nothing on screen to say
//! where the world's origin or its XY plane went. A grid answers all three,
//! and none of it is part of the model: what is decided here is where to draw
//! lines, never what the document contains.
//!
//! # Deciding, not drawing
//!
//! This module is arithmetic. It knows a camera and produces numbers; nothing
//! here allocates, iterates or touches a GPU, so the rule that decides spacing
//! can be examined without one. Both the offscreen renderer and the window use
//! the answer it gives, which is what stops the two from drifting apart.

use crate::Camera;
use ferritecad_types::{Dimension, Unit};

/// The closest two minor lines may come on screen, in pixels.
///
/// Lines nearer than this stop reading as a grid and start reading as a
/// texture, and at a shallow angle they alias into moire.
pub const MIN_PIXELS: f32 = 8.0;

/// The furthest apart they may be, in pixels.
///
/// Follows from the ladder rather than being chosen: the largest ratio the
/// steps below can produce is two and a half times the minimum, when the
/// wanted spacing lands just above one step and has to take the next.
pub const MAX_PIXELS: f32 = MIN_PIXELS * 2.5;

/// How many minor lines make a major one.
///
/// Ten, because the ladder is decimal and a person counting squares between
/// heavy lines is counting in tens.
pub const MAJOR_EVERY: u32 = 10;

/// How far the grid runs from the origin, in minor steps each way.
///
/// A fixed count, so the number of lines never depends on the camera: what
/// changes with zoom is how far apart they are, and therefore how much world
/// the same lines cover. A count that grew with distance would be an
/// allocation that grew with it too.
pub const HALF_LINES: u32 = 120;

/// Where to put the lines of a reference grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GridPlan {
    /// The distance between minor lines, in millimetres like everything else.
    pub minor: f32,
    /// The distance between the heavier lines.
    pub major: f32,
    /// How far the grid reaches from the origin along each axis.
    pub extent: f32,
}

/// The first readable decimal ladder step at or above `wanted`.
///
/// Kept separate from [`plan`] because this is the policy: the camera only
/// supplies the scale to ask it about. Tests at the step boundaries must call
/// this implementation rather than repeat it and prove only their own copy.
fn ladder_step(wanted: f32) -> Option<f32> {
    if !wanted.is_finite() || wanted <= 0.0 {
        return None;
    }

    let decade = 10.0f32.powf(wanted.log10().floor());
    if !decade.is_finite() || decade <= 0.0 {
        return None;
    }

    let step = if wanted <= decade {
        decade
    } else if wanted <= 2.0 * decade {
        2.0 * decade
    } else if wanted <= 5.0 * decade {
        5.0 * decade
    } else {
        10.0 * decade
    };
    step.is_finite().then_some(step)
}

/// Where a grid's lines should go for this camera, if a grid can be drawn.
///
/// `None` for a viewport with no area and for a camera whose scale is not a
/// finite positive number. Both mean the same thing: there is no screen to
/// measure against, so there is no spacing that could be right.
///
/// # The ladder
///
/// Spacings come from 1, 2 and 5 times a power of ten and nowhere else. That
/// is what makes a grid readable: every square is a round number of
/// millimetres, and zooming steps between round numbers rather than sliding
/// through arbitrary ones. The smallest step no closer than [`MIN_PIXELS`] is
/// taken, which bounds the result at [`MAX_PIXELS`].
///
/// The arithmetic is straight-line: one logarithm and three comparisons. There
/// is no search to fail to terminate and nothing to allocate.
pub fn plan(camera: &Camera) -> Option<GridPlan> {
    let per_pixel = camera.world_per_pixel();
    if !per_pixel.is_finite() || per_pixel <= 0.0 {
        return None;
    }

    // The smallest spacing that would still read as a grid.
    let wanted = per_pixel * MIN_PIXELS;
    if !wanted.is_finite() || wanted <= 0.0 {
        return None;
    }

    dimensions(ladder_step(wanted)?)
}

/// A window measures the width at the camera target in document units.
/// The 1-2-5 ladder can round up by at most 2.5, so 36 nominal intervals
/// give 14.4 to 36 cells regardless of pixel density. The floor is still
/// drawn in millimetres. Keep the exact ladder value for the caption.
pub fn window_grid(camera: &Camera, unit: Unit) -> Option<(GridPlan, f32)> {
    if unit.dimension() != Dimension::Length || !camera.is_drawable() {
        return None;
    }
    let mm = unit.per_base_unit() as f32;
    let width = camera.world_per_pixel() * camera.width() as f32;
    let step = ladder_step(width / (36.0 * mm))?;
    Some((dimensions(step * mm)?, step))
}

fn dimensions(minor: f32) -> Option<GridPlan> {
    let major = minor * MAJOR_EVERY as f32;
    let extent = minor * HALF_LINES as f32;
    if minor <= 0.0 || !minor.is_finite() || !major.is_finite() || !extent.is_finite() {
        // A camera far enough away to overflow the extent has nothing useful
        // to draw at this scale anyway.
        return None;
    }

    Some(GridPlan {
        minor,
        major,
        extent,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A camera whose scale is one world unit per pixel times `scale`.
    ///
    /// Built by moving the camera rather than by writing a number into it: the
    /// spacing rule reads the camera, so a test that bypassed the camera would
    /// be testing arithmetic nobody runs.
    fn camera_at(distance: f32) -> Camera {
        let mut camera = Camera::new();
        camera.resize(800, 600);
        camera
            .frame((
                [-distance, -distance, -distance],
                [distance, distance, distance],
            ))
            .expect("a finite box can be framed");
        camera
    }

    fn spacings_across(range: std::ops::Range<i32>) -> Vec<f32> {
        (range)
            .map(|step| {
                let distance = 10.0f32.powf(step as f32 / 4.0);
                plan(&camera_at(distance))
                    .expect("a drawable camera has a grid")
                    .minor
            })
            .collect()
    }

    #[test]
    fn window_grid_counts_cells_in_the_document_unit_at_both_scales() {
        for unit in [
            Unit::Millimeter,
            Unit::Centimeter,
            Unit::Meter,
            Unit::Inch,
            Unit::Foot,
        ] {
            for width in [458, 750, 1390] {
                for exponent in -12..=16 {
                    let mut camera = camera_at(10.0f32.powf(exponent as f32 / 4.0));
                    let mut previous = None;
                    for scale in [1, 2] {
                        camera.resize(width * scale, 680 * scale);
                        let (grid, step) = window_grid(&camera, unit).expect("visible floor");
                        let cells = camera.width() as f32 * camera.world_per_pixel() / grid.minor;
                        assert!((10.0..=40.0).contains(&cells), "{cells} cells");
                        assert!(
                            (grid.minor / unit.per_base_unit() as f32 / step - 1.).abs() < 1e-5
                        );
                        assert_eq!(grid.major, 10. * grid.minor);
                        let factor = step / 10f32.powf(step.log10().round());
                        assert!([0.5, 1., 2.].iter().any(|f| (factor - f).abs() < 1e-4));
                        if let Some(first) = previous {
                            assert_eq!(first, grid);
                        }
                        previous = Some(grid);
                    }
                }
            }
        }
        let mut camera = camera_at(50.);
        assert_ne!(
            window_grid(&camera, Unit::Inch),
            window_grid(&camera, Unit::Millimeter)
        );
        camera.resize(0, 0);
        assert!(window_grid(&camera, Unit::Inch).is_none());
    }

    #[test]
    fn every_spacing_is_one_two_or_five_times_a_power_of_ten() {
        for minor in spacings_across(-16..16) {
            let decade = 10.0f32.powf(minor.log10().floor());
            let mantissa = minor / decade;
            assert!(
                (mantissa - 1.0).abs() < 1e-3
                    || (mantissa - 2.0).abs() < 1e-3
                    || (mantissa - 5.0).abs() < 1e-3,
                "{minor} is not on the ladder: mantissa {mantissa}"
            );
        }
    }

    #[test]
    fn both_sides_of_a_decade_choose_the_step_they_should() {
        // These are the policy boundaries themselves. Calling the production
        // helper matters: a second implementation here would stay green when
        // the one `plan` uses drifted.
        let cases = [
            (0.9_f32, 1.0_f32),
            (1.0, 1.0),
            (1.1, 2.0),
            (2.0, 2.0),
            (2.1, 5.0),
            (5.0, 5.0),
            (5.1, 10.0),
            (9.9, 10.0),
        ];
        for exponent in -6..=6 {
            let scale = 10.0f32.powi(exponent);
            for (wanted, expected) in cases {
                let wanted = wanted * scale;
                let expected = expected * scale;
                let chosen = ladder_step(wanted).expect("a positive finite spacing has a step");
                assert!(
                    (chosen / expected - 1.0).abs() < 1e-5,
                    "a wanted spacing of {wanted} chose {chosen} rather than {expected}"
                );
            }
        }

        assert_eq!(ladder_step(0.0), None);
        assert_eq!(ladder_step(f32::NAN), None);
        assert_eq!(ladder_step(f32::INFINITY), None);
    }

    #[test]
    fn zooming_changes_the_spacing_by_one_step_at_a_time() {
        let mut previous: Option<f32> = None;
        for minor in spacings_across(-16..16) {
            if let Some(before) = previous {
                let ratio = minor / before;
                assert!(
                    (ratio - 1.0).abs() < 1e-3
                        || (ratio - 2.0).abs() < 1e-3
                        || (ratio - 2.5).abs() < 1e-3
                        || (ratio - 5.0).abs() < 1e-3,
                    "the spacing jumped by {ratio} between neighbouring zooms"
                );
            }
            previous = Some(minor);
        }
    }

    #[test]
    fn lines_stay_within_the_distance_a_person_can_read() {
        for step in -16..16 {
            let camera = camera_at(10.0f32.powf(step as f32 / 4.0));
            let plan = plan(&camera).expect("a drawable camera has a grid");
            let pixels = plan.minor / camera.world_per_pixel();
            assert!(
                (MIN_PIXELS..MAX_PIXELS).contains(&pixels),
                "minor lines {pixels} pixels apart, outside {MIN_PIXELS}..{MAX_PIXELS}"
            );
        }
    }

    #[test]
    fn the_heavier_lines_and_the_axes_come_from_the_same_origin() {
        let plan = plan(&camera_at(50.0)).expect("a drawable camera has a grid");

        // A major line every ten minor ones, measured from zero, so the axes
        // are lines of the grid rather than something drawn beside it.
        assert!((plan.major / plan.minor - f32::from(MAJOR_EVERY as u16)).abs() < 1e-3);
        assert!((plan.extent / plan.minor - HALF_LINES as f32).abs() < 1e-3);

        // Zero is on every one of them, which is what makes the origin
        // findable at any zoom.
        for spacing in [plan.minor, plan.major] {
            assert!((0.0f32 % spacing).abs() < 1e-6);
        }
    }

    #[test]
    fn a_camera_with_no_screen_has_no_grid() {
        let mut camera = Camera::new();
        camera.resize(0, 0);
        assert_eq!(plan(&camera), None);

        camera.resize(800, 0);
        assert_eq!(plan(&camera), None);
    }

    #[test]
    fn extreme_but_finite_cameras_answer_finitely_or_not_at_all() {
        for exponent in [-30, -20, -10, 0, 10, 20, 30] {
            let camera = camera_at(10.0f32.powi(exponent));
            // Refusing is an answer. What must not happen is a number that
            // is not a number.
            if let Some(plan) = plan(&camera) {
                assert!(plan.minor.is_finite() && plan.minor > 0.0, "{plan:?}");
                assert!(
                    plan.major.is_finite() && plan.extent.is_finite(),
                    "{plan:?}"
                );
                let pixels = plan.minor / camera.world_per_pixel();
                assert!(
                    pixels.is_finite() && pixels > 0.0,
                    "{pixels} pixels between lines"
                );
            }
        }
    }
}
