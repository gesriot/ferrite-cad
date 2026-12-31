// SPDX-License-Identifier: MIT
pub(crate) use geometry::{axis, cutting_plane, motion, path_point, position};
mod geometry;

use ferritecad_document::{DatumPlane, EntityKind};
use ferritecad_kernel::{GeometryKernel, OperationContext, SketchPlane};
use ferritecad_types::{CadError, ObjectId, Result};

pub(crate) fn evaluate(
    object: ObjectId,
    datum: &DatumPlane,
    state: &crate::RebuildResult,
    kernel: &mut (impl GeometryKernel + ?Sized),
    context: &OperationContext,
) -> Result<SketchPlane> {
    let (plane, offset) = match datum {
        DatumPlane::Tangent { .. }
        | DatumPlane::Angle { .. }
        | DatumPlane::Points { .. }
        | DatumPlane::Midplane { .. }
        | DatumPlane::Normal { .. } => {
            return geometry::evaluate(state, object, datum, kernel, context);
        }
        DatumPlane::Fixed { .. } => return crate::plane_from_datum(datum),
        DatumPlane::Offset { from, distance_mm } => {
            let plane = state.plane(*from).ok_or_else(|| {
                CadError::input(format!(
                    "datum plane {object} has no built source plane {from}"
                ))
            })?;
            (plane, distance_mm.value())
        }
        DatumPlane::Face {
            result,
            face,
            offset_mm,
        } => {
            let faces = state
                .topology()
                .resolve(EntityKind::Face, object, *result, &[*face])?;
            let plane =
                kernel
                    .support_plane(&faces, context)
                    .map_err(|source| CadError::Context {
                        kind: source.kind(),
                        message: ferritecad_types::Refusal::new("datum plane ")
                            .object(object, None)
                            .then(", face reference ")
                            .face(face.id)
                            .then(" cannot support a sketch plane: ")
                            .followed_by(&source),
                        source: Box::new(source),
                    })?;
            (plane.sketch_plane(context.tolerance())?, offset_mm.value())
        }
    };
    plane.offset_by(offset)
}
