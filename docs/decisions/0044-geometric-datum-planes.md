<!-- SPDX-License-Identifier: MIT -->
# 44. Datum planes from geometry

**Status** accepted.

## Decision

A construction plane stores a recipe in the existing DatumPlane object.
Resolve the inputs during rebuild, before any sketch on that plane. A
fixed placement or a snapshot of the current coordinates would leave the
drawing behind when a dimension changes.

### Inputs and history

A plane input names a datum or a planar model face. A line or curve
names a solved sketch curve or an analytic model edge. A point names
a sketch point (including arc ends, centres and interpolation points)
or a model vertex. Construction curves work too. Keep the sketch's
stored start and end identities, including on a clockwise arc.

For a model input use [the projection convention](0043-projected-edges.md).
Keep both the result feature and a single persistent entity reference.
Resolve the name at that result, even after a Combine or a Body rollback.
Suppression, disappearance, a split or indistinguishable endpoints must
never pick an arbitrary survivor. Order an open edge from the smaller
published vertex name to the larger. If this reverses a circular edge,
reverse the tangent as well. A mesh or the order returned by the kernel
would make a positive angle depend on the last rebuild.

Each distinct datum, sketch and feature input contributes a plane, profile
or support dependency respectively. The angle uses the usual parameter
dependencies. Replacing the definition retains the object's identity.
A cycle or an invalid input refuses the transaction under the existing
edit rules. A failed plane in a document opened for repair has no frame.

### Frames

All frames are right-handed. Normalize the normal, project X into the
plane and normalize it. Y is the normal crossed with X.

* **Angle.** Use the first endpoint as origin and the directed straight
  line as X. Require both ends to lie on the base within linear
  tolerance. An angular limit alone would refuse a short edge: at 900 mm
  from the origin rounding turns an edge of 0.02 mm by 5e-12 radian.
  Rotate the base normal about X by the signed angle, using the right-hand
  rule. Do not choose a new axis at 90° or at 180°.
* **Points.** Use the first point as origin and aim X at the second.
  The normal is the cross product of X with the vector to the third
  point, so the third lies on the positive Y side. Refuse a baseline
  or a distance to that line at or below linear tolerance.
* **Midplane.** Keep the first normal and reverse the second if their
  dot product is negative. Their sum gives the normal of the acute
  bisector. For planes perpendicular within angular tolerance use the
  supplied senses, so that rounding cannot turn the result by 90°. Take the
  plane where the two signed distances sum to zero and project the
  first origin onto it. Project the first X axis into that plane.
  Opposite parallel faces therefore give the plane halfway between them.
* **Normal.** Use the selected end as origin. The normal is the tangent
  in curve direction at either end. Use the signed sweep for a sketch
  arc and the end poles of the fitted curve for an open sketch spline.
  A curve with no distinct ends or no tangent cannot supply this frame.
  X is the sketch normal crossed with the tangent, or the oriented
  circle axis crossed with the tangent for a model arc. For a straight
  model edge project model X, falling back to model Y as for a face.

### Consequences

A sketch on one of these planes stores the same local coordinates after
an edit of its support. A further offset is an ordinary Offset datum.
No extra offset fields, cached plane records or changes to existing
definitions, archive keys or naming rules are required.

### Tangent to a cylinder or cone

Resolve one analytic face at its saved result, including a face made by
Revolve. Use the middle of its trimmed axial span as the sketch station.
Project the base plane normal perpendicular to the surface axis, then
rotate this radial direction about that axis by the signed angle. Refuse
a parallel base normal. Put the origin one local radius from the axis in
the resulting direction. X is the axis crossed with that direction. Y
follows the generator and N points away from the axis. For a cone, tilt
N by the signed semi-angle towards decreasing radius.

Classify a cut at its own history position. Exclude all descendants of
the target faces and check the remaining faces against the outer shells
of the result. Compare with the accepted revision. A transition from
exposed to entirely internal merits a warning until reopened. A cold
open establishes a baseline, so a deliberately enclosed pocket starts
without a warning. This information belongs to the revision in memory.
No shape archive or document payload stores it.
