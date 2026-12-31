<!-- SPDX-License-Identifier: MIT -->
# 63. Details for printed parts

**Status** proposed.

## Decision

Use ordinary named inputs and expression slots for dimensions, as in
[reinforcements](0054-ribs-and-bosses.md). Keep the two histories of a
mating pair independent up to the joint. Append one feature per body in
one edit. Only the driving feature stores the dimensions. The receiver
depends on that feature and its own previous solid. Both solids remain
visible and separately exportable. Existing payloads, operation tags
and the file schema stay unchanged.

## Lip and groove

Use one planar end face of a constant-width wall. Traverse the outside
and the hole with material to the left. At a connector cut, follow the
single remaining wire, including its two returns. For perimeter P and
area A, a closed band has width 2A/P. For a strip with two square ends,
use the smaller root of A = w(P/2 − w). Recompute the width and all
offsets from the current face on each build.

Inset the boundary by (wall width − lip thickness)/2. Translate a line
along its inward normal and change a circular radius with the sign of
the local curvature. Intersect adjacent lines at their mitre. Tangent
arcs keep their centres. Draft adds z tan(angle) to each inset at
height z. Build planes, cylinders and cones explicitly, close the ends,
then round the top edges if requested.

Use that same wall as the source of the lid cutter, even when the lid
is a solid plate. Subtract the clearance from each inset at every
height and add it to the depth. The specified clearance is measured in
the mating plane. The normal gap on drafted sides is clearance ×
cos(angle). Round only the lip. Check the cut and fuse against the
complete tool volumes and require the same solid count. Reject faces
that do not meet, collapsed offsets and partial contact.

The top face derives from the rim, each side from its boundary edge and
each blend from both. Groove history also accounts for the source wall
without transferring its material to the lid. The groove cache includes
the evaluated lip key so a wall edit, including a new connector cut,
invalidates both results. See [Lip and groove](../lip-and-groove.md)
for a complete example.
