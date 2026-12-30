// SPDX-License-Identifier: MIT
//! The solver behind the contract: planegcs, through a flat C boundary.
//!
//! planegcs is LGPL-2.0-or-later, so it is linked dynamically and can be
//! replaced by whoever receives a build. Its terms are recorded separately
//! from Open CASCADE in THIRD_PARTY_LICENSES.md. Nothing of its API appears in
//! Rust: the shim beside it, in `planegcs-bridge/`, is FerriteCAD's own MIT
//! code and holds no planegcs types.
//!
//! # What this module owes the contract
//!
//! - A native system is owned by a value with a destructor, so it is released
//!   exactly once, and a gesture holds one rather than building fifty.
//! - A refusal publishes no positions at all. planegcs writes its answer back
//!   whenever it converged *or* merely minimised, and the second is what an
//!   impossible sketch produces; a state read out of that and handed on would
//!   be a sketch half moved towards something it cannot be.
//! - Native tags leave as the caller's own identifiers, through `Prepared`,
//!   never as the positions they happen to be stored at.
//!
//! # Send and Sync
//!
//! Neither, and not by accident. The session holds a pointer to a C++
//! allocation whose parameter block the native system keeps its own pointers
//! into, and the shim's crossing counters are thread-local — a session made on
//! one thread and solved on another would have its work counted on neither
//! consistently, and the gates that check a gesture built one system would
//! stop meaning anything.
//!
//! It is withheld by a `PhantomData<*const ()>` on `Drag` rather than left to
//! the pointer field, because in a build with no library the session is
//! uninhabited and an uninhabited type is `Send` and `Sync`. Left to the
//! fields, a gesture would be thread-safe exactly when there is no solver, and
//! code that compiled without planegcs would stop compiling with it.
//! `neither_send_nor_sync` in the tests holds both configurations to the same
//! answer and keeps a later `unsafe impl` from being added quietly.
//!
//! The workspace denies `unsafe_code`, so the exception is declared once, in
//! writing, and is greppable.
#![allow(
    unsafe_code,
    reason = "the FFI boundary to planegcs; confined to this module by design"
)]

use std::marker::PhantomData;

use crate::prepared::Prepared;
use crate::{
    ConstraintId, Diagnosis, NotFinite, Outcome, PointId, Position, Sketch, SolverError,
    Unavailable,
};

/// Native tags, as the caller's identifiers.
///
/// Sorted and deduplicated by identifier rather than left in the order the
/// native diagnosis produced them, so three platforms diagnosing one sketch
/// report one list. Anything the caller did not issue — a gesture's own pin —
/// is dropped rather than given a number it never asked for.
fn caller_ids(prepared: &Prepared, stored: &[usize]) -> Result<Vec<ConstraintId>, SolverError> {
    let mut ids = Vec::with_capacity(stored.len());
    for &index in stored {
        if let Some(id) = prepared.caller_id(index)? {
            ids.push(id);
        }
    }
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

/// What a diagnosed system is, before anyone decides what to say about it.
struct Diagnosed {
    degrees_of_freedom: usize,
    conflicting: Vec<ConstraintId>,
    redundant: Vec<ConstraintId>,
}

#[cfg(planegcs_linked)]
mod linked {
    //! Everything that touches the C boundary.

    use std::ffi::{CStr, c_void};
    use std::os::raw::c_char;

    use super::Prepared;
    use crate::{CircleId, Constraint, NativeFailure, PointId, SolverError};

    /// The shim's own return codes. Not planegcs's: those are an
    /// implementation detail of a library that may renumber them, and none of
    /// them reaches a caller of this crate.
    pub(super) const STATUS_SUCCESS: i32 = 0;
    pub(super) const STATUS_NOT_CONVERGED: i32 = 1;
    pub(super) const STATUS_CONVERGED: i32 = 2;

    /// Constraint kinds, stable by number because they cross an ABI.
    const COINCIDENT: i32 = 0;
    const FIXED: i32 = 1;
    const DISTANCE: i32 = 2;
    const HORIZONTAL: i32 = 3;
    const VERTICAL: i32 = 4;
    const EQUAL_LENGTH: i32 = 5;
    const PERPENDICULAR: i32 = 6;
    const PARALLEL: i32 = 7;
    const CIRCLE_RADIUS: i32 = 8;
    const DIRECTED_ANGLE: i32 = 9;
    const COLLINEAR: i32 = 10;
    const ARC_RADIUS: i32 = 11;
    const TANGENT_LINE: i32 = 12;
    const TANGENT_CIRCLES: i32 = 13;
    const JOINT_PERPENDICULAR: i32 = 14;
    const JOINT_PARALLEL: i32 = 15;
    const SYMMETRIC: i32 = 16;
    const MIDPOINT: i32 = 17;
    const POINT_LINE_DISTANCE: i32 = 20;
    const RADIUS_DIFFERENCE: i32 = 21;
    const POINT_ON_ELLIPSE: i32 = 22;
    const TANGENT_ELLIPSE: i32 = 23;
    const POINT_ON_LINE: i32 = 18;
    const POINT_ON_CIRCLE: i32 = 19;

    #[repr(C)]
    pub(super) struct RawArc {
        points: [i32; 3],
        parameters: [f64; 3],
    }

    pub(super) fn encode_arcs(prepared: &Prepared) -> Vec<RawArc> {
        prepared
            .arcs
            .iter()
            .map(|a| RawArc {
                points: [a.center, a.start, a.end].map(|p| (prepared.slot_of(p) / 2) as i32),
                parameters: [a.radius, a.start_angle, a.end_angle],
            })
            .collect()
    }

    /// One circle as the shim reads it: a centre by point index, and a radius.
    #[repr(C)]
    #[derive(Debug, Clone, Copy)]
    pub(super) struct RawCircle {
        center: i32,
        radius: f64,
    }

    #[repr(C)]
    #[derive(Debug, Clone, Copy)]
    pub(super) struct RawConstraint {
        pub(super) kind: i32,
        pub(super) points: [i32; 4],
        /// Radius uses the relevant circle or arc array. Tangency addresses
        /// the two arrays in sequence, circles first. Unused slots stay -1.
        pub(super) circles: [i32; 2],
        pub(super) temporary: i32,
        pub(super) value: f64,
        pub(super) value2: f64,
    }

    /// The layout the shim `static_assert`s on its own side.
    ///
    /// Asserted here as well because the two declarations are written out
    /// separately: a field added to one and not the other still compiles, and
    /// every call then reads the wrong bytes at the wrong offsets.
    pub(super) fn assert_abi_layout() {
        assert_eq!(std::mem::size_of::<RawConstraint>(), 48);
        assert_eq!(std::mem::align_of::<RawConstraint>(), 8);
        assert_eq!(std::mem::offset_of!(RawConstraint, kind), 0);
        assert_eq!(std::mem::offset_of!(RawConstraint, points), 4);
        assert_eq!(std::mem::offset_of!(RawConstraint, circles), 20);
        assert_eq!(std::mem::offset_of!(RawConstraint, temporary), 28);
        assert_eq!(std::mem::offset_of!(RawConstraint, value), 32);
        assert_eq!(std::mem::offset_of!(RawConstraint, value2), 40);
        assert_eq!(std::mem::size_of::<RawArc>(), 40);
        assert_eq!(std::mem::align_of::<RawArc>(), 8);
        assert_eq!(std::mem::offset_of!(RawArc, points), 0);
        assert_eq!(std::mem::offset_of!(RawArc, parameters), 16);
        assert_eq!(std::mem::size_of::<RawCircle>(), 16);
        assert_eq!(std::mem::align_of::<RawCircle>(), 8);
        assert_eq!(std::mem::offset_of!(RawCircle, center), 0);
        assert_eq!(std::mem::offset_of!(RawCircle, radius), 8);
    }

    /// The circles, as indices into the point block the shim was given.
    pub(super) fn encode_circles(prepared: &Prepared) -> Vec<RawCircle> {
        prepared
            .circles()
            .iter()
            .map(|circle| RawCircle {
                center: (prepared.slot_of(circle.center) / 2) as i32,
                radius: circle.radius,
            })
            .collect()
    }

    /// Lays the caller's constraints out the way the shim reads them.
    ///
    /// Point references become positions in the native parameter block. The
    /// translation is one-way and lives here; nothing that comes back out is
    /// read through it.
    pub(super) fn encode(prepared: &Prepared) -> Vec<RawConstraint> {
        let blank = RawConstraint {
            kind: 0,
            points: [-1; 4],
            circles: [-1; 2],
            temporary: 0,
            value: 0.0,
            value2: 0.0,
        };
        // The shim indexes points; a slot is two doubles, so it halves back.
        let at = |point: PointId| (prepared.slot_of(point) / 2) as i32;
        let circular = |curve| match curve {
            crate::CircularCurve::Circle(id) => prepared.circle_slot(id) as i32,
            crate::CircularCurve::Arc(id) => {
                (prepared.circle_count() + prepared.arc_slot(id)) as i32
            }
        };
        let circle_at = |circle: CircleId| prepared.circle_slot(circle) as i32;
        prepared
            .constraints
            .iter()
            .enumerate()
            .map(|(index, constraint)| match *constraint {
                Constraint::ArcRadius { arc, radius } => RawConstraint {
                    kind: ARC_RADIUS,
                    circles: [prepared.arc_slot(arc) as i32, -1],
                    value: radius,
                    ..blank
                },
                Constraint::Radius { circle, radius } => RawConstraint {
                    kind: CIRCLE_RADIUS,
                    circles: [circle_at(circle), -1],
                    value: radius,
                    ..blank
                },
                Constraint::PointLineDistance {
                    point,
                    line,
                    signed_distance,
                } => RawConstraint {
                    kind: POINT_LINE_DISTANCE,
                    points: [at(point), at(line.0), at(line.1), -1],
                    value: signed_distance,
                    ..blank
                },
                Constraint::PointOnLine { point, line } => RawConstraint {
                    kind: POINT_ON_LINE,
                    points: [at(point), at(line.0), at(line.1), -1],
                    ..blank
                },
                Constraint::PointOnCircle { point, curve } => RawConstraint {
                    kind: POINT_ON_CIRCLE,
                    points: [at(point), -1, -1, -1],
                    circles: [circular(curve), -1],
                    ..blank
                },
                Constraint::Coincident { a, b } => RawConstraint {
                    kind: COINCIDENT,
                    points: [at(a), at(b), -1, -1],
                    ..blank
                },
                Constraint::Fixed { point, x, y } => RawConstraint {
                    kind: FIXED,
                    temporary: i32::from(index == prepared.caller_constraints().len()),
                    points: [at(point), -1, -1, -1],
                    value: x,
                    value2: y,
                    ..blank
                },
                Constraint::Distance { a, b, distance } => RawConstraint {
                    kind: DISTANCE,
                    points: [at(a), at(b), -1, -1],
                    value: distance,
                    ..blank
                },
                Constraint::Horizontal { a, b } => RawConstraint {
                    kind: HORIZONTAL,
                    points: [at(a), at(b), -1, -1],
                    ..blank
                },
                Constraint::Vertical { a, b } => RawConstraint {
                    kind: VERTICAL,
                    points: [at(a), at(b), -1, -1],
                    ..blank
                },
                Constraint::EqualLength { a, b } => RawConstraint {
                    kind: EQUAL_LENGTH,
                    points: [at(a.0), at(a.1), at(b.0), at(b.1)],
                    ..blank
                },
                Constraint::Perpendicular { a, b } => RawConstraint {
                    kind: PERPENDICULAR,
                    points: [at(a.0), at(a.1), at(b.0), at(b.1)],
                    ..blank
                },
                Constraint::Parallel { a, b } => RawConstraint {
                    kind: PARALLEL,
                    points: [at(a.0), at(a.1), at(b.0), at(b.1)],
                    ..blank
                },
                // The angle crosses in radians in `value`; `value2` is unused
                // and stays zero, which the shim checks for this kind.
                Constraint::DirectedAngle { a, b, angle } => RawConstraint {
                    kind: DIRECTED_ANGLE,
                    points: [at(a.0), at(a.1), at(b.0), at(b.1)],
                    value: angle,
                    ..blank
                },
                Constraint::PointOnEllipse {
                    axes: [o, u, v],
                    point,
                } => RawConstraint {
                    kind: POINT_ON_ELLIPSE,
                    points: [at(o), at(u), at(v), at(point)],
                    ..blank
                },
                Constraint::TangentEllipse {
                    axes: [o, u, v],
                    line,
                } => RawConstraint {
                    kind: TANGENT_ELLIPSE,
                    points: [at(o), at(u), at(v), at(line.0)],
                    circles: [at(line.1), -1],
                    ..blank
                },
                Constraint::TangentLine { line, curve } => RawConstraint {
                    kind: TANGENT_LINE,
                    points: [at(line.0), at(line.1), -1, -1],
                    circles: [circular(curve), -1],
                    ..blank
                },
                Constraint::RadiusDifference {
                    a,
                    b,
                    signed_distance,
                } => RawConstraint {
                    kind: RADIUS_DIFFERENCE,
                    circles: [circular(a), circular(b)],
                    value: signed_distance,
                    ..blank
                },
                Constraint::TangentCircles { a, b } => RawConstraint {
                    kind: TANGENT_CIRCLES,
                    circles: [circular(a), circular(b)],
                    ..blank
                },
                Constraint::Joint {
                    a,
                    b,
                    perpendicular,
                } => RawConstraint {
                    kind: if perpendicular {
                        JOINT_PERPENDICULAR
                    } else {
                        JOINT_PARALLEL
                    },
                    points: [at(a.0), at(a.1), at(b.0), at(b.1)],
                    ..blank
                },
                Constraint::Symmetric { a, b, axis } => RawConstraint {
                    kind: SYMMETRIC,
                    points: [at(a), at(b), at(axis.0), at(axis.1)],
                    ..blank
                },
                Constraint::Midpoint { point, segment } => RawConstraint {
                    kind: MIDPOINT,
                    points: [at(point), at(segment.0), at(segment.1), -1],
                    ..blank
                },
                // No number crosses: the shim states two PointOnLine equations
                // under this one tag, and checks that both values are zero.
                Constraint::Collinear { a, b } => RawConstraint {
                    kind: COLLINEAR,
                    points: [at(a.0), at(a.1), at(b.0), at(b.1)],
                    ..blank
                },
            })
            .collect()
    }

    unsafe extern "C" {
        pub(super) fn fc_gcs_session_create(
            start: *const f64,
            point_count: usize,
            circles: *const RawCircle,
            circle_count: usize,
            arcs: *const RawArc,
            arc_count: usize,
            constraints: *const RawConstraint,
            constraint_count: usize,
            dragging: i32,
        ) -> *mut c_void;
        pub(super) fn fc_gcs_session_destroy(session: *mut c_void);
        pub(super) fn fc_gcs_session_diagnose(
            session: *mut c_void,
            out_dofs: *mut i32,
            out_conflicting: *mut i32,
            out_redundant: *mut i32,
            out_blamed: *mut i32,
            capacity: usize,
            out_blamed_count: *mut usize,
        ) -> i32;
        pub(super) fn fc_gcs_session_prepare(session: *mut c_void) -> i32;
        pub(super) fn fc_gcs_session_move(
            session: *mut c_void,
            constraint: usize,
            x: f64,
            y: f64,
        ) -> i32;
        pub(super) fn fc_gcs_session_preview(
            session: *const c_void,
            x: f64,
            y: f64,
            out: *mut f64,
            count: usize,
        ) -> i32;
        pub(super) fn fc_gcs_session_solve(session: *mut c_void) -> i32;
        pub(super) fn fc_gcs_session_state(
            session: *const c_void,
            out: *mut f64,
            count: usize,
        ) -> i32;
        pub(super) fn fc_gcs_session_arc_parameters(
            session: *const c_void,
            out: *mut f64,
            arc_count: usize,
        ) -> i32;
        pub(super) fn fc_gcs_session_radii(
            session: *const c_void,
            out: *mut f64,
            count: usize,
        ) -> i32;

        fn fc_gcs_provenance() -> *const c_char;
        fn fc_gcs_native_solves() -> u64;
        fn fc_gcs_native_sessions() -> u64;
        fn fc_gcs_native_live_sessions() -> u64;
    }

    pub(super) fn provenance() -> String {
        // SAFETY: the library forwards a pointer to a string literal with
        // static lifetime and no interior nul beyond its terminator.
        let raw = unsafe { CStr::from_ptr(fc_gcs_provenance()) };
        raw.to_string_lossy().into_owned()
    }

    // SAFETY for all three: each reads a thread-local counter in the shim. No
    // arguments, no pointers, and the value is a plain integer.
    pub(super) fn solves() -> u64 {
        unsafe { fc_gcs_native_solves() }
    }
    pub(super) fn sessions() -> u64 {
        unsafe { fc_gcs_native_sessions() }
    }
    pub(super) fn live_sessions() -> u64 {
        unsafe { fc_gcs_native_live_sessions() }
    }

    pub(super) fn ok(status: i32, failure: NativeFailure) -> Result<(), SolverError> {
        if status == STATUS_SUCCESS {
            Ok(())
        } else {
            Err(failure.into())
        }
    }

    /// Whether the native solver applied a solution.
    ///
    /// Non-convergence is a geometric answer. A negative ABI status or an
    /// unknown value is a broken native call and must remain an error rather
    /// than being reported as a sketch that merely did not converge.
    pub(super) fn solve_applied(status: i32) -> Result<bool, SolverError> {
        match status {
            STATUS_SUCCESS | STATUS_CONVERGED => Ok(true),
            STATUS_NOT_CONVERGED => Ok(false),
            _ => Err(NativeFailure::Refused.into()),
        }
    }
}

/// A native system, owned.
///
/// The pointer is private and never leaves this type, which is what makes the
/// destructor the only route to `fc_gcs_session_destroy`, and therefore makes
/// "released exactly once" a property of the type rather than of every place
/// that uses one.
#[cfg(planegcs_linked)]
struct Session {
    raw: *mut std::ffi::c_void,
    prepared: Prepared,
}

#[cfg(planegcs_linked)]
impl std::fmt::Debug for Session {
    /// Says how big the system is, and not where it is.
    ///
    /// A derived `Debug` would print the native pointer — the address of a C++
    /// allocation, nothing a caller can act on, and an invitation for somebody
    /// to log it and compare two runs by it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session")
            .field("prepared", &self.prepared)
            .finish_non_exhaustive()
    }
}

#[cfg(planegcs_linked)]
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: `raw` came from a non-null fc_gcs_session_create, was never
        // handed to anybody else, and is destroyed exactly once, here.
        unsafe { linked::fc_gcs_session_destroy(self.raw) };
    }
}

#[cfg(planegcs_linked)]
impl Session {
    fn new(prepared: Prepared) -> Result<Self, SolverError> {
        Self::create(prepared, false)
    }

    fn create(prepared: Prepared, release: bool) -> Result<Self, SolverError> {
        // Checked before the first call of every session, so a layout that
        // drifted is caught by the gate that built the system rather than by a
        // coordinate that came back wrong.
        linked::assert_abi_layout();
        let encoded = linked::encode(&prepared);
        let circles = linked::encode_circles(&prepared);
        let arcs = linked::encode_arcs(&prepared);
        // SAFETY: all four slices live across the call and their lengths
        // travel with them; the shim range-checks every reference again.
        let raw = unsafe {
            linked::fc_gcs_session_create(
                prepared.state.as_ptr(),
                prepared.points(),
                circles.as_ptr(),
                circles.len(),
                arcs.as_ptr(),
                arcs.len(),
                encoded.as_ptr(),
                encoded.len(),
                if release {
                    2
                } else {
                    i32::from(encoded.len() > prepared.caller_constraints().len())
                },
            )
        };
        if raw.is_null() {
            return Err(crate::NativeFailure::CouldNotBuild.into());
        }
        Ok(Self { raw, prepared })
    }

    fn diagnose(&mut self) -> Result<Diagnosed, SolverError> {
        let (mut dofs, mut conflicting, mut redundant) = (-1, 0, 0);
        let mut total = 0usize;
        // Ask how much room is needed first. The session caches its native
        // diagnosis, so the second call retrieves rather than recomputes.
        // SAFETY: the session is live for the whole call, and a null blame
        // buffer is paired with a zero capacity, which the shim requires.
        let status = unsafe {
            linked::fc_gcs_session_diagnose(
                self.raw,
                &mut dofs,
                &mut conflicting,
                &mut redundant,
                std::ptr::null_mut(),
                0,
                &mut total,
            )
        };
        linked::ok(status, crate::NativeFailure::CouldNotDiagnose)?;

        let mut blamed = vec![0i32; total];
        let mut returned = 0usize;
        // SAFETY: the buffer is exactly the size the shim is told.
        let status = unsafe {
            linked::fc_gcs_session_diagnose(
                self.raw,
                &mut dofs,
                &mut conflicting,
                &mut redundant,
                blamed.as_mut_ptr(),
                blamed.len(),
                &mut returned,
            )
        };
        linked::ok(status, crate::NativeFailure::CouldNotDiagnose)?;
        if returned != blamed.len() {
            return Err(crate::NativeFailure::CouldNotDiagnose.into());
        }

        // The shim writes the conflicting group first and the redundant group
        // after it, and reports how many of each. Splitting on those counts is
        // what keeps "these cannot all hold" apart from "this repeats what
        // another already said": two different things to be told about a
        // drawing, and two different things to do about it.
        let conflicting = usize::try_from(conflicting.max(0)).unwrap_or(0);
        let redundant = usize::try_from(redundant.max(0)).unwrap_or(0);
        if conflicting + redundant != blamed.len() {
            return Err(crate::NativeFailure::CouldNotDiagnose.into());
        }
        let stored = |group: &[i32]| -> Result<Vec<usize>, SolverError> {
            group
                .iter()
                .map(|&index| {
                    usize::try_from(index)
                        .map_err(|_| SolverError::from(crate::NativeFailure::CouldNotDiagnose))
                })
                .collect()
        };
        Ok(Diagnosed {
            degrees_of_freedom: usize::try_from(dofs.max(0)).unwrap_or(0),
            conflicting: caller_ids(&self.prepared, &stored(&blamed[..conflicting])?)?,
            redundant: caller_ids(&self.prepared, &stored(&blamed[conflicting..])?)?,
        })
    }

    fn prepare(&mut self) -> Result<(), SolverError> {
        // SAFETY: the session is live for the whole call.
        linked::ok(
            unsafe { linked::fc_gcs_session_prepare(self.raw) },
            crate::NativeFailure::Refused,
        )
    }

    /// Solves, and answers whether an acceptable native solution was applied.
    fn solve(&mut self) -> Result<bool, SolverError> {
        // SAFETY: the session is live for the whole call.
        let status = unsafe { linked::fc_gcs_session_solve(self.raw) };
        linked::solve_applied(status)
    }

    /// Move the gesture target and keep the stored system in step with it.
    fn move_pin(&mut self, stored: usize, x: f64, y: f64) -> Result<(), SolverError> {
        // SAFETY: the session is live; the shim range-checks the index and
        // refuses a constraint that is not a pin.
        linked::ok(
            unsafe { linked::fc_gcs_session_move(self.raw, stored, x, y) },
            crate::NativeFailure::Refused,
        )?;
        self.prepared.move_pin(stored, x, y);
        Ok(())
    }

    fn state(&self) -> Result<Vec<f64>, SolverError> {
        let mut out = vec![0.0; self.prepared.points() * 2];
        // SAFETY: the buffer is exactly the size the shim is told.
        let status = unsafe { linked::fc_gcs_session_state(self.raw, out.as_mut_ptr(), out.len()) };
        linked::ok(status, crate::NativeFailure::Refused)?;
        Ok(out)
    }

    /// The radii, asked for separately from the coordinates.
    ///
    /// A radius that came back as nothing or as less than nothing is not a
    /// circle, whatever the solver's status said: planegcs may minimise its
    /// way to a negative parameter, and a document built from one would carry
    /// geometry no kernel will take.
    fn radii(&self) -> Result<Vec<f64>, SolverError> {
        let mut out = vec![0.0; self.prepared.circle_count()];
        // SAFETY: the buffer is exactly the size the shim is told.
        let status = unsafe { linked::fc_gcs_session_radii(self.raw, out.as_mut_ptr(), out.len()) };
        linked::ok(status, crate::NativeFailure::Refused)?;
        Ok(out)
    }

    fn arcs(&self) -> Result<Vec<crate::Arc>, SolverError> {
        let count = self.prepared.arcs.len();
        let mut values = vec![[0.0; 3]; count];
        // SAFETY: the shim copies three scalars per arc and checks the count.
        let status = unsafe {
            linked::fc_gcs_session_arc_parameters(
                self.raw,
                values.as_flattened_mut().as_mut_ptr(),
                count,
            )
        };
        linked::ok(status, crate::NativeFailure::Refused)?;
        Ok(self.arc_values(&values))
    }

    fn arc_values(&self, values: &[[f64; 3]]) -> Vec<crate::Arc> {
        self.prepared
            .arcs
            .iter()
            .zip(values)
            .map(|(&arc, v)| crate::Arc {
                radius: v[0],
                start_angle: v[1],
                end_angle: v[2],
                ..arc
            })
            .collect()
    }

    /// Solves an already diagnosed and partitioned system, and judges it.
    ///
    /// No positions leave this function unless every constraint the caller
    /// wrote is satisfied.
    fn solve_and_judge(&mut self, diagnosed: &Diagnosed) -> Result<Outcome, SolverError> {
        if !self.solve()? {
            // Nothing is read out of the session. planegcs leaves the state
            // alone when it fails outright, but the point is that this path
            // cannot publish one either way.
            return Ok(Outcome::DidNotConverge {
                worst_residual: None,
            });
        }
        Ok(self.judge(diagnosed, &self.state()?, &self.radii()?, self.arcs()?))
    }

    fn judge(
        &self,
        diagnosed: &Diagnosed,
        state: &[f64],
        radii: &[f64],
        arcs: Vec<crate::Arc>,
    ) -> Outcome {
        // A radius the solver moved to zero or below is refused here rather
        // than published: the residual would be satisfied by a circle of
        // negative radius on the way to one of positive radius, and nothing
        // downstream would know the difference until a kernel refused it.
        if radii.iter().any(|r| !r.is_finite() || *r <= 0.0) {
            return Outcome::DidNotConverge {
                worst_residual: None,
            };
        }
        // Measured against what the caller asked for, not against what the
        // solver says about itself. planegcs reports "minimised the error
        // function" for a sketch that has no solution, and that status alone
        // would call the 10-10-40 triangle solved.
        let worst = crate::residual::worst(&self.prepared, state, radii, &arcs);
        // Finiteness is tested by name rather than left to a negated
        // comparison: a state carrying NaN produces a NaN residual, which
        // compares false against every limit, and the reader should see that
        // case decided rather than infer it.
        if !worst.is_finite() || worst > crate::RESIDUAL_LIMIT {
            return Outcome::DidNotConverge {
                worst_residual: Some(worst),
            };
        }
        Outcome::Solved(crate::Solution::new(
            self.prepared.positions(state),
            self.prepared.solved_circles(radii),
            arcs,
            diagnosed.degrees_of_freedom,
            diagnosed.redundant.clone(),
            worst,
        ))
    }
}

/// The same type, in a build with no library behind it.
///
/// Uninhabited rather than absent, so everything above — `Drag`, its methods,
/// the public signatures — is written once and means the same thing in both
/// builds. There is no way to make one, which is exactly the fact a build
/// without planegcs has to represent.
#[cfg(not(planegcs_linked))]
#[derive(Debug)]
struct Session(std::convert::Infallible);

#[cfg(not(planegcs_linked))]
impl Session {
    fn create(prepared: Prepared, _release: bool) -> Result<Self, SolverError> {
        Self::new(prepared)
    }
    fn new(_prepared: Prepared) -> Result<Self, SolverError> {
        Err(Unavailable::NotLinked.into())
    }
    fn diagnose(&mut self) -> Result<Diagnosed, SolverError> {
        match self.0 {}
    }
    fn prepare(&mut self) -> Result<(), SolverError> {
        match self.0 {}
    }
    fn move_pin(&mut self, _stored: usize, _x: f64, _y: f64) -> Result<(), SolverError> {
        match self.0 {}
    }
    fn solve_and_judge(&mut self, _diagnosed: &Diagnosed) -> Result<Outcome, SolverError> {
        match self.0 {}
    }
}

pub(crate) fn availability() -> Result<(), Unavailable> {
    #[cfg(planegcs_linked)]
    {
        Ok(())
    }
    #[cfg(not(planegcs_linked))]
    {
        Err(Unavailable::NotLinked)
    }
}

pub(crate) fn provenance() -> Result<String, Unavailable> {
    #[cfg(planegcs_linked)]
    {
        Ok(linked::provenance())
    }
    #[cfg(not(planegcs_linked))]
    {
        Err(Unavailable::NotLinked)
    }
}

pub(crate) fn native_solves() -> u64 {
    #[cfg(planegcs_linked)]
    {
        linked::solves()
    }
    #[cfg(not(planegcs_linked))]
    {
        0
    }
}

pub(crate) fn native_sessions() -> u64 {
    #[cfg(planegcs_linked)]
    {
        linked::sessions()
    }
    #[cfg(not(planegcs_linked))]
    {
        0
    }
}

pub(crate) fn native_live_sessions() -> u64 {
    #[cfg(planegcs_linked)]
    {
        linked::live_sessions()
    }
    #[cfg(not(planegcs_linked))]
    {
        0
    }
}

pub(crate) fn diagnose(sketch: &Sketch) -> Result<Diagnosis, SolverError> {
    // Checked before anything is asked of the library, in every build.
    let prepared = Prepared::new(sketch, None)?;
    let diagnosed = Session::new(prepared)?.diagnose()?;
    Ok(Diagnosis::new(
        diagnosed.degrees_of_freedom,
        diagnosed.conflicting,
        diagnosed.redundant,
    ))
}

pub(crate) fn solve_from(
    sketch: &Sketch,
    start: Option<&[Position]>,
) -> Result<Outcome, SolverError> {
    solve_prepared(Prepared::new(sketch, start)?, false)
}

fn solve_prepared(prepared: Prepared, release: bool) -> Result<Outcome, SolverError> {
    let mut session = Session::create(prepared, release)?;
    let diagnosed = session.diagnose()?;
    // A system whose constraints cannot all hold is refused before it is
    // solved, and refused without positions.
    if !diagnosed.conflicting.is_empty() {
        return Ok(Outcome::Conflicting {
            constraints: diagnosed.conflicting,
            redundant: diagnosed.redundant,
        });
    }
    session.prepare()?;
    session.solve_and_judge(&diagnosed)
}

/// One gesture, holding one native system.
///
/// The reason this is a type and not a loop over [`crate::solve`]: a drag is a
/// sketch set up once and then nudged. Rebuilding the system for every sample
/// returns the same coordinates at a different price, so nothing about the
/// geometry would ever say it was happening.
pub struct Drag {
    session: Session,
    /// Where this gesture's own pin is stored. Not the caller's constraint,
    /// and deliberately without an identifier.
    pin: usize,
    point: PointId,
    diagnosed: Diagnosed,
    /// Withholds `Send` and `Sync`, in every configuration.
    ///
    /// The linked `Session` holds a raw pointer and would withhold them by
    /// itself; the one in a build without a library is uninhabited, and an
    /// uninhabited type is `Send` and `Sync`. Left to the fields, this type
    /// would therefore be thread-safe exactly when there is no solver — so
    /// code that compiled on a machine without planegcs would stop compiling
    /// on one with it. Which traits a public type has must not depend on
    /// whether a build found a library.
    not_thread_safe: PhantomData<*const ()>,
}

/// Names the point being dragged and what the system was diagnosed as.
///
/// Not the pin's storage position: that is where this crate put a constraint
/// inside the native system, it changes with nothing the caller did, and a
/// caller who read it out of a log would be reading an internal handle.
impl std::fmt::Debug for Drag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Drag")
            .field("point", &self.point)
            .field("diagnosed", &self.diagnosed)
            .finish_non_exhaustive()
    }
}

impl std::fmt::Debug for Diagnosed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Diagnosed")
            .field("degrees_of_freedom", &self.degrees_of_freedom)
            .field("conflicting", &self.conflicting)
            .field("redundant", &self.redundant)
            .finish()
    }
}

impl Drag {
    /// Begins a gesture with a soft target at the current position of `point`.
    ///
    /// The system is built, diagnosed and partitioned here, once. Every sample
    /// afterwards is a solve of this same system.
    pub fn begin(sketch: &Sketch, point: PointId) -> Result<Self, SolverError> {
        let mut prepared = Prepared::new(sketch, None)?;
        let pin = prepared.pin(point)?;
        let mut session = Session::new(prepared)?;
        let diagnosed = session.diagnose()?;
        session.prepare()?;
        Ok(Self {
            session,
            pin,
            point,
            diagnosed,
            not_thread_safe: PhantomData,
        })
    }

    /// Conflicting caller constraints found at the start of this gesture.
    pub fn initial_conflict(&self) -> Option<Outcome> {
        (!self.diagnosed.conflicting.is_empty()).then(|| Outcome::Conflicting {
            constraints: self.diagnosed.conflicting.clone(),
            redundant: self.diagnosed.redundant.clone(),
        })
    }

    /// Which point this gesture is moving.
    pub fn point(&self) -> PointId {
        self.point
    }

    /// The displayed solution already reaches both target coordinates.
    /// Solve its real equations in PlaneGCS without a least-squares search.
    /// A target that moved needs the ordinary soft drag instead.
    pub fn confirm(&self, shown: &Sketch, x: f64, y: f64) -> Option<Outcome> {
        let outcome = solve_prepared(Prepared::new(shown, None).ok()?, true).ok()?;
        let point = outcome.solution()?.position(self.point)?;
        ((point.x - x).hypot(point.y - y) <= crate::RESIDUAL_LIMIT).then_some(outcome)
    }

    /// Disposable preview for an independently movable handle. None means
    /// the caller must use the soft drag. The session remains at its reference.
    pub fn preview(&self, x: f64, y: f64) -> Option<Outcome> {
        #[cfg(not(planegcs_linked))]
        {
            let _ = (x, y);
            None
        }
        #[cfg(planegcs_linked)]
        {
            let session = &self.session;
            let data = &session.prepared;
            let coords = 2 * data.points();
            let circles = data.circle_count();
            let mut out = vec![0.; coords + circles + 3 * data.arcs.len()];
            // SAFETY: the live session checks this length against its entire
            // parameter block and only writes to the supplied output slice.
            let status = unsafe {
                linked::fc_gcs_session_preview(session.raw, x, y, out.as_mut_ptr(), out.len())
            };
            if status != linked::STATUS_SUCCESS {
                return None;
            }
            let (state, rest) = out.split_at(coords);
            let (radii, arcs) = rest.split_at(circles);
            let arcs = session.arc_values(arcs.as_chunks::<3>().0);
            match session.judge(&self.diagnosed, state, radii, arcs) {
                solved @ Outcome::Solved(_) => Some(solved),
                _ => None,
            }
        }
    }

    /// Moves the soft target to `(x, y)` and solves for the nearest reachable position.
    ///
    /// The same native system as every other sample of this gesture: what
    /// changes is where its pin points.
    pub fn move_to(&mut self, x: f64, y: f64) -> Result<Outcome, SolverError> {
        if !x.is_finite() || !y.is_finite() {
            return Err(NotFinite::PointCoordinate(self.point).into());
        }
        if let Some(outcome) = self.initial_conflict() {
            return Ok(outcome);
        }
        self.session.move_pin(self.pin, x, y)?;
        // The diagnosis is the one taken when the gesture began: the
        // constraints have not changed, only where the pin points.
        self.session.solve_and_judge(&self.diagnosed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Neither trait, and a compile error if somebody adds one.
    ///
    /// The thread-local crossing counters and the native system's pointers
    /// into its own parameter block are why. This is checked rather than
    /// commented because an `unsafe impl Send` is one line and reads as a fix.
    #[test]
    fn neither_send_nor_sync() {
        // A negative bound cannot be written on stable, so this is the usual
        // ambiguity trick: two impls whose type parameter is left to
        // inference. While `Drag` is neither `Send` nor `Sync` only the
        // blanket impl applies and `_` resolves; the moment somebody adds
        // either, both apply, inference has two answers and this stops
        // compiling. Verified by adding `unsafe impl Send for Drag` and
        // watching it fail, which is the only way to know a check like this
        // is not vacuous.
        trait AmbiguousIfSend<A> {
            fn check() {}
        }
        struct Yes;
        impl<T: ?Sized> AmbiguousIfSend<()> for T {}
        impl<T: ?Sized + Send> AmbiguousIfSend<Yes> for T {}
        <Drag as AmbiguousIfSend<_>>::check();

        trait AmbiguousIfSync<A> {
            fn check() {}
        }
        impl<T: ?Sized> AmbiguousIfSync<()> for T {}
        impl<T: ?Sized + Sync> AmbiguousIfSync<Yes> for T {}
        <Drag as AmbiguousIfSync<_>>::check();
    }

    /// The C boundary itself, written by hand: the shim refuses what the
    /// contract above it would never send, and the kinds are what they were.
    #[cfg(planegcs_linked)]
    #[test]
    fn the_shim_names_the_new_kind_and_refuses_what_the_header_forbids() {
        use linked::{RawCircle, RawConstraint};
        // The layout both sides assert is the one the old kinds already used.
        linked::assert_abi_layout();
        let start = [0.0, 0.0, 10.0, 0.0, 4.0, 4.0, 4.0, 9.0];
        let blank = RawConstraint {
            kind: 0,
            points: [-1; 4],
            circles: [-1; 2],
            temporary: 0,
            value: 0.0,
            value2: 0.0,
        };
        let angle = RawConstraint {
            kind: 9,
            points: [0, 1, 2, 3],
            value: 0.5,
            ..blank
        };
        let build = |constraints: &[RawConstraint], start: &[f64]| {
            // SAFETY: both slices live across the call and their lengths travel
            // with them; the shim range-checks every reference again.
            let raw = unsafe {
                linked::fc_gcs_session_create(
                    start.as_ptr(),
                    start.len() / 2,
                    std::ptr::null::<RawCircle>(),
                    0,
                    std::ptr::null(),
                    0,
                    constraints.as_ptr(),
                    constraints.len(),
                    0,
                )
            };
            if raw.is_null() {
                return false;
            }
            // SAFETY: just made, never shared, destroyed exactly once.
            unsafe { linked::fc_gcs_session_destroy(raw) };
            true
        };
        assert!(
            build(&[angle], &start),
            "the kind this slice names is built"
        );
        for pi in [std::f64::consts::PI, 0.0, -0.0, -3.0] {
            assert!(
                build(&[RawConstraint { value: pi, ..angle }], &start),
                "{pi}"
            );
        }
        // Refused: an unused field that is not empty, in either array.
        assert!(!build(
            &[RawConstraint {
                value2: 1.0,
                ..angle
            }],
            &start
        ));
        assert!(!build(
            &[RawConstraint {
                circles: [0, -1],
                ..angle
            }],
            &start
        ));
        assert!(!build(
            &[RawConstraint {
                points: [0, 1, 2, -1],
                ..angle
            }],
            &start
        ));
        // Refused: outside the canonical half-open range, or not a number.
        for bad in [-std::f64::consts::PI, 3.2, 7.0, f64::NAN, f64::INFINITY] {
            assert!(
                !build(
                    &[RawConstraint {
                        value: bad,
                        ..angle
                    }],
                    &start
                ),
                "{bad}"
            );
        }
        // Refused: a vector with no direction, by index or by position.
        assert!(!build(
            &[RawConstraint {
                points: [0, 0, 2, 3],
                ..angle
            }],
            &start
        ));
        assert!(!build(
            &[RawConstraint {
                points: [0, 1, 3, 3],
                ..angle
            }],
            &start
        ));
        let coincident = [0.0, 0.0, 0.0, 0.0, 4.0, 4.0, 4.0, 9.0];
        assert!(!build(&[angle], &coincident));
        // Refused: a point that is not there, and a kind that nobody named.
        assert!(!build(
            &[RawConstraint {
                points: [0, 1, 2, 4],
                ..angle
            }],
            &start
        ));
        for unknown in [-1, 11, 12, 255, i32::MAX] {
            assert!(
                !build(
                    &[RawConstraint {
                        kind: unknown,
                        ..angle
                    }],
                    &start
                ),
                "{unknown}"
            );
        }
        // The numbers the old kinds were stored under did not move.
        for (kind, points) in [(5, [0, 1, 2, 3]), (6, [0, 1, 2, 3]), (7, [0, 1, 2, 3])] {
            assert!(
                build(
                    &[RawConstraint {
                        kind,
                        points,
                        ..blank
                    }],
                    &start
                ),
                "kind {kind}"
            );
        }
    }

    /// §31G: the collinear kind at the C boundary, written by hand. The layout
    /// is the one every older kind uses, the new number is the next one, and
    /// the shim refuses what the header forbids rather than reading it as
    /// something else.
    #[cfg(planegcs_linked)]
    #[test]
    fn the_shim_names_the_collinear_kind_and_refuses_what_the_header_forbids() {
        use linked::{RawCircle, RawConstraint};
        linked::assert_abi_layout();
        let start = [0.0, 0.0, 10.0, 0.0, 4.0, 4.0, 4.0, 9.0];
        let collinear = RawConstraint {
            kind: 10,
            points: [0, 1, 2, 3],
            circles: [-1; 2],
            temporary: 0,
            value: 0.0,
            value2: 0.0,
        };
        let build = |constraint: RawConstraint, start: &[f64]| {
            let constraints = [constraint];
            // SAFETY: both slices live across the call and their lengths travel
            // with them; the shim range-checks every reference again.
            let raw = unsafe {
                linked::fc_gcs_session_create(
                    start.as_ptr(),
                    start.len() / 2,
                    std::ptr::null::<RawCircle>(),
                    0,
                    std::ptr::null(),
                    0,
                    constraints.as_ptr(),
                    constraints.len(),
                    0,
                )
            };
            if raw.is_null() {
                return false;
            }
            // SAFETY: just made, never shared, destroyed exactly once.
            unsafe { linked::fc_gcs_session_destroy(raw) };
            true
        };
        assert!(
            build(collinear, &start),
            "the kind this slice names is built"
        );
        // A segment may name its ends in either order, and either may lead.
        for points in [[1, 0, 2, 3], [0, 1, 3, 2], [2, 3, 0, 1]] {
            assert!(
                build(
                    RawConstraint {
                        points,
                        ..collinear
                    },
                    &start
                ),
                "{points:?}"
            );
        }
        // Refused: a number the kind does not carry, even a vanishing one, and
        // a circle or a missing/foreign point reference.
        for value in [
            1.0,
            -1.0,
            1e-300,
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
        ] {
            assert!(
                !build(RawConstraint { value, ..collinear }, &start),
                "value {value}"
            );
            assert!(
                !build(
                    RawConstraint {
                        value2: value,
                        ..collinear
                    },
                    &start
                ),
                "value2 {value}"
            );
        }
        for bad in [
            RawConstraint {
                circles: [0, -1],
                ..collinear
            },
            RawConstraint {
                circles: [-1, 0],
                ..collinear
            },
            RawConstraint {
                points: [0, 1, 2, -1],
                ..collinear
            },
            RawConstraint {
                points: [0, 1, 2, 4],
                ..collinear
            },
            RawConstraint {
                points: [0, 1, 2, i32::MAX],
                ..collinear
            },
        ] {
            assert!(!build(bad, &start), "{bad:?}");
        }
        // Refused: a segment with no direction, by index or by position, in
        // either of the two places.
        for points in [[0, 0, 2, 3], [0, 1, 3, 3], [2, 2, 0, 1], [0, 1, 1, 1]] {
            assert!(
                !build(
                    RawConstraint {
                        points,
                        ..collinear
                    },
                    &start
                ),
                "{points:?}"
            );
        }
        for coincident in [
            [0.0, 0.0, 0.0, 0.0, 4.0, 4.0, 4.0, 9.0],
            [0.0, 0.0, 10.0, 0.0, 4.0, 4.0, 4.0, 4.0],
        ] {
            assert!(!build(collinear, &coincident));
        }
        // Refused: a kind nobody named, on the same layout; the numbers up to
        // the angle's are unchanged.
        for unknown in [-1, 11, 12, 255, i32::MAX] {
            assert!(
                !build(
                    RawConstraint {
                        kind: unknown,
                        ..collinear
                    },
                    &start
                ),
                "{unknown}"
            );
        }
        for (kind, value) in [(7, 0.0), (9, 0.5)] {
            assert!(
                build(
                    RawConstraint {
                        kind,
                        value,
                        ..collinear
                    },
                    &start
                ),
                "kind {kind}"
            );
        }
    }

    #[cfg(planegcs_linked)]
    #[test]
    fn only_one_temporary_fixed_target_belongs_to_a_drag_session() {
        use linked::RawConstraint;
        let pin = RawConstraint {
            kind: 1,
            points: [0, -1, -1, -1],
            circles: [-1; 2],
            temporary: 1,
            value: 0.,
            value2: 0.,
        };
        let make = |constraints: &[RawConstraint], dragging: i32| {
            let coords = [0., 0., 1., 1.];
            // SAFETY: the arrays live across creation. Release each returned owner once.
            unsafe {
                let raw = linked::fc_gcs_session_create(
                    coords.as_ptr(),
                    2,
                    std::ptr::null(),
                    0,
                    std::ptr::null(),
                    0,
                    constraints.as_ptr(),
                    constraints.len(),
                    dragging,
                );
                if raw.is_null() {
                    return false;
                }
                linked::fc_gcs_session_destroy(raw);
                true
            }
        };
        assert!(make(&[pin], 1));
        assert!(!make(&[pin], 0), "temporary pin in an ordinary solve");
        assert!(!make(&[pin, pin], 1), "two temporary pins");
        let horizontal = RawConstraint {
            kind: 3,
            points: [0, 1, -1, -1],
            ..pin
        };
        assert!(!make(&[horizontal], 1), "temporary horizontal constraint");
        assert!(!make(&[], 1), "drag missing its pin");
    }

    #[cfg(planegcs_linked)]
    #[test]
    fn a_native_failure_is_not_reported_as_geometric_non_convergence() {
        assert_eq!(linked::solve_applied(linked::STATUS_SUCCESS), Ok(true));
        assert_eq!(linked::solve_applied(linked::STATUS_CONVERGED), Ok(true));
        assert_eq!(
            linked::solve_applied(linked::STATUS_NOT_CONVERGED),
            Ok(false)
        );
        for status in [-4, -3, -2, -1, 3, i32::MAX] {
            assert_eq!(
                linked::solve_applied(status),
                Err(SolverError::Native(crate::NativeFailure::Refused)),
                "native status {status} was mistaken for a sketch that did not converge"
            );
        }
    }

    #[test]
    fn an_out_of_range_native_tag_is_not_silently_lost() {
        let mut sketch = Sketch::new();
        sketch.add_point(PointId(7), 0.0, 0.0).add_constraint(
            ConstraintId(91),
            crate::Constraint::Fixed {
                point: PointId(7),
                x: 0.0,
                y: 0.0,
            },
        );
        let mut prepared = Prepared::new(&sketch, None).expect("the sketch is valid");

        assert_eq!(caller_ids(&prepared, &[0]), Ok(vec![ConstraintId(91)]));
        let pin = prepared.pin(PointId(7)).expect("the point can be dragged");
        assert_eq!(caller_ids(&prepared, &[pin]), Ok(Vec::new()));
        assert_eq!(
            caller_ids(&prepared, &[pin + 1]),
            Err(SolverError::Native(crate::NativeFailure::CouldNotDiagnose))
        );
    }
}
