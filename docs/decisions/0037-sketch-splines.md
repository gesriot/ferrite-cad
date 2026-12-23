<!-- SPDX-License-Identifier: MIT -->
# 37. Interpolate sketch points as one cubic spline

**Status** accepted.

## Identity

Keep the ordered interpolation points and the closed flag on one sketch
curve. Each point has a stable ID and a position in sketch coordinates.
A rule names the curve and the point ID, including at either end. Inserting
a neighbour or reversing the profile walk preserves those references.
The curve ID names the swept side. Individual spans do not name faces.

## Storage contract

The geometry map contains exactly `kind: "spline"`, a required boolean
`closed` (including `false`) and an ordered array `points`. Each entry
contains a permanent `id` and an `at` map with `x` and `y` in millimetres.
A point reference keeps the curve ID and uses
`at: {"spline_point": "<point UUID>"}`. There are no positional aliases
for the first and last points. Removing a referenced point requires
removing its rule in the same edit.

The kind `spline` permanently specifies the construction below. There
is no `interpolation` field. The open and closed reference cases pin the
binary64 bits of every pole and knot. A future change such as prescribed
end tangents must introduce a new field or kind. Reject unknown fields
on a spline, its points and their positions so older readers cannot
silently construct a different curve. Legacy geometry readers and the
four existing selector strings retain their CBOR representation.

## Construction

Solve the points as ordinary planar coordinates. Construct the spline
from their solved positions. Use a parameter interval equal to the square
root of each chord length. Reject coincident neighbours, including across
the closing seam. An open spline needs at least two points. A closed
two-point interpolant retraces its only chord and cannot bound a region.

Use the unique piecewise cubic interpolant with continuous first and
second derivatives. Write P for a point, h for an interval, D for its
chord divided by h and M for the second derivative at a point. At each
interior point solve

```text
h[i-1] M[i-1] + 2 (h[i-1] + h[i]) M[i] + h[i] M[i+1]
    = 6 (D[i] - D[i-1])
```

Use zero endpoint M values for open curves. For closed curves wrap all
indices, including the last interval back to the first point. Repeat that
first point only in the derived representation. Use simple interior knots
and clamp both ends with multiplicity four. Pass the degree, poles and
knots to the kernel as one edge. The kernel never selects an interpolation
method or parameter values.

## Profiles and edits

For intersections, subdivide the cubic Bernstein spans. A monotone
projection certifies that a span cannot cross itself. Disjoint bounds
separate two spans. Check adjacent spans as well, allowing only their
shared joint, including the closing seam. Use ray parity on the same
cubics for nested loops. The samples used to draw the curve play no
part in either decision.

Extrude, Cut and Revolve consume the same one-edge representation.
Loft needs a section centre and Helix needs bounds relative to its
axis. Both refuse spline profiles until those calculations support
cubics. A spline cannot serve as an axis, a target for Point on curve,
a tangency operand or an Offset chain member. Trim and Extend refuse a
spline subject or a spline boundary that could change the affected
interval. An unrelated spline does not disable either edit.

## Measurement

An extrusion of a closed cubic can have one side and still give an
inaccurate volume with fixed quadrature. For the points (0, 0), (6, -1),
(10, 3), (8, 7), (4, 9), (0, 8) and (-3, 3) mm, integrating each cubic
span independently gives 100.068464528168 mm². At 5 mm height, fixed
quadrature gave 500.121234449374 mm³, a relative error of 0.000442.
Split a private copy at C2 knots by requesting C3 continuity of
surfaces, boundaries and parameter curves. Apply fixed quadrature to
these smooth patches, including after archive reload. This gives
500.342322640841 mm³ and avoids expensive adaptive integration on
trimmed sides. For a 12 mm prism drilled along Y with a 2 mm radius
at (x, z) = (4, 6), the volume is 1074.607778879715 mm³. Independent
integration over the drill disk gives 1074.607778891577 mm³.

Open the seams of a revolution before dividing at knots. On a full
turn of a closed four-point meridian, splitting directly gave only
3662.14 mm³ against 7665.49 mm³ from the centroid theorem. Keep a
shape that needs no division and fail measurement on a split error.
The archived solid and all face names belong to the original shape.

Choose the integration method from the basis of a swept surface. A
prism clipped between z = 3 + x/10 and z = 8 + x/10 still has a constant
vertical thickness of 5 mm. Both original edges have disappeared. An
edge-only check gave 500.136244827047 mm³ for that solid. The side
retains the cubic even after both oblique cuts.

## Consequences

The stored points remain editable without a geometry kernel. Changes to
solved positions enter the profile cache key. Knot values, poles and
display samples are derived and never written to the sketch.
