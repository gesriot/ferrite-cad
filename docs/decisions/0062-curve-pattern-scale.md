<!-- SPDX-License-Identifier: MIT -->
# 62. Curve patterns, scaling and construction geometry

**Status** proposed.

## Stored references

Keep the document envelope and all previous payloads. Add two object types for
construction axes and points. A saved definition contains references and scalar
expressions. Computed coordinates, directions and placement matrices belong
to the rebuild result. The object graph tracks each input at its saved history
position, so a changed support invalidates its users. Removal reports those
users by name.

Reuse the references from [datum planes](0044-geometric-datum-planes.md).
An axis supplies a line and a point supplies a vertex. The smaller persistent
point key determines the origin and positive direction of a two-point axis.
Swapping the fields leaves all turns unchanged. A revolve still requires a line
in the profile plane. An intersection needs a unique solution.

## Curve patterns

Add an along-curve placement to [patterns](../patterns.md). The seed stays
in place. Its reference frame is the start of the oriented guide. Measure
distances along the curve in millimetres, before any projection into the view.

For guide length L, offset a and pitch p, station i greater than zero lies at
a + i p. With only a count n, use (L – a) / (n – 1) for an open guide and
(L – a) / n for a closed guide. With only a pitch, stop at the last admissible
station. Exclude the closing seam within linear tolerance.

Integrate speed on each conic or cubic span and invert cumulative length by
bisection. A model edge uses the ordered, tangent-connected runs of
[Pipe](0061-space-path.md). Carry the frame through successive bends. The
fixed option uses just the displacement. Both options keep the initial
displacement between the seed and the path in the chosen frame.

Key the history of each copy by the original station index, including gaps.
Record the active indices separately from the compact sequence of native
operations. The preview uses the same station calculation. Skipping a station
does not change any pitch, count or later index.

## Scale

Add a scale variant to the placement of a [body](../move-bodies.md). Store
three positive scalar expressions and a centre choice. Evaluate the centre of
mass on the preceding shape. For each coordinate x use c + k(x – c), with
c the corresponding coordinate of the centre.

Uniform scaling uses a similarity and retains analytic planes and cylinders.
Unequal factors use a general affine transformation. Circles may become
ellipses, so a downstream circular reference can require repair. Keep the
rigid transform contract separate. A percentage in a factor describes final
size, while shrinkage s is the fraction lost and gives a factor of 1 / (1 – s).
