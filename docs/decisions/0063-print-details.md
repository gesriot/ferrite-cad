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

## Snap fit

Place a constant rectangular cantilever on the base, along its outward
normal. Project the origin and X axis into the plane (use Y if
|normal · X| ≥ 0.99). The two point coordinates locate the inner wall.
Rotate the in-plane direction toward the wall, then place a linear row
perpendicular to it. The same indices and section numbers name the two
profile ends and each swept side independently of the boolean traversal.

A tooth of reach p adds p cot(release) + p cot(entry) to the arm.
Clearance c leaves the arm c short of the wall. Cut a window through
the first parallel wall, extending the opening c past each side and
both ends of the tooth. For a ledge, move the arm another p back,
project a stop of height equal to arm thickness by p and leave c
above it. Require full support, unchanged solid count and a signed
volume change above 10⁻⁷ of stock volume. Include the evaluated hook
key in the catch key, even when the receiving body did not change.

For one assembly the undercut is δ = p − c. Estimate outer fibre
root strain ε = 3tδ/(2L²), with straight arm length L and thickness t.
This is the small-deflection cantilever relation in
[Covestro, Snap-Fit Joints for Plastics, tables 1 and 2](https://solutions.covestro.com/-/media/covestro/solution-center/brands/downloads/imported/1556891135.pdf),
using 2/3 for the rounded coefficient 0.67. At 23 °C use the
single-assembly guide values 4% for unfilled PC, 2.5% for PC/ABS
and 3.5% for Makroblend. Read the hook body's material name at display
time. Density alone cannot supply a limit. Print anisotropy, stress
concentrations, temperature and fatigue require separate checks.
Warn on excess strain without blocking [Apply](../snap-fit.md).

## Grids and finger joints

Use a face frame anchored to the projected world origin. Index a grid
wall by signed row, column, triangle orientation and profile side. An
outline edit leaves surviving addresses intact. Build one cut with all
accepted tools. Test the centre against the trimmed face and measure the
filled opening against every boundary. Reject tangent cells even at zero
margin. The first parallel exit limits a through cut. A blind cut must
leave a floor. Compare the swept area and volume to the resulting solid
and require a change above 10⁻⁷ of the stock volume.

Suppress hidden lines and centre marks from named cell faces in a
drawing. Keep visible boundaries and unrelated axes. Blind floors and
through holes share the same profile addresses.

Fingers drive sockets across coincident rectangular plate ends. Use the
longer side for the row and the shorter for insertion depth. For n fingers
on a span L use width w = L/(2n). For a specified width use the integer
part of L/(2w) and centre the row at pitch 2w. Offset both socket walls
and the bottom by the same clearance. Replace each inside corner by a
semicircle through the corner with endpoints √2 times the cutter radius r
along each edge. Each socket gains (π − 2)r² in section. Reject overlapping
reliefs. Name the remaining lands along the oriented long axis.

Store only the new feature payloads and dependencies. Earlier documents
and naming tags stay unchanged. See [the examples](../grids-and-joints.md).
