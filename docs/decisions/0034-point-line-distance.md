<!-- SPDX-License-Identifier: MIT -->
# 34. Hold a point on one side of a line at a driving distance

**Status** proposed.

## Decision

Store `point_line_distance` with a point reference, the UUID of a separate
line, a side (`left` or `right`) and a positive length expression. Use the
existing distance expression slot. The new rule kind leaves the format
version and the encoding of old rules unchanged. Older readers cannot
interpret a sketch containing the new kind.

Look from the line's start A towards its end B. For point P, the signed
distance is cross(B − A, P − A) / |B − A|. Left is positive. Use the
infinite support even if the foot lies beyond an end. Reject a collapsed
support. For zero use Point on curve or Collinear.

PlaneGCS's unsigned point-line distance admits a second solution across
the line. Supply one signed equation through its constraint interface.
The point gradient is the left unit normal. The endpoint gradients
multiply it by t − 1 and −t, where A + t(B − A) is the perpendicular foot.
The equation adds no unknowns. Check side and distance independently on
the returned coordinates, including during drag.

Follow [the edit transfer rules](0032-trim-and-extend.md) for the point.
On splitting a line keep the support's orientation and follow the piece
containing the foot, falling back to the first piece. A parallel pair
with an existing parallelism rule needs just one point-line dimension.
