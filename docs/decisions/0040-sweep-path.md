<!-- SPDX-License-Identifier: MIT -->
# 40. Sweep along a planar path

**Status** accepted.

## Representation

Store `feature.sweep` in the current envelope. Two distinct sketch IDs,
`profile` and `path`, are Profile dependencies. Store `reversed` (default
false), `operation` and optional `previous`. Only NewBody has no predecessor.
Use the existing boolean stage for Add, Cut and Intersect, with every
result member under [ADR 0008](0008-multibody-results.md). Keep the
existing encoding and keys for other kinds. The tool key uses version 1
of `feature.sweep`, the kernel, tolerance, solved section, resolved path
frame, directed segments in traversal order, closure and reversal.

Use one region without holes and the solved presentation of the path.
An open drawing can supply a path even when it supplies no region.
Use every non-construction line, arc and cubic. A spline keeps its fitted
poles and knots, including any [end tangents](0039-spline-tangent.md).
For a full circular path use two arcs to specify the joint.

## Transport

Check endpoint degrees, then walk the unique chain from a free end,
or a joint on a closed path. There must be no unused edge. Require a
common oriented tangent at every joint including the seam. Each start
candidate lies on the profile plane with tangent parallel to its normal.
On a periodic spline use its first interpolation point. Prefer the start
nearest the midpoint of the profile's projected width in the path plane,
breaking ties by local X then Y. Reverse chooses the other eligible end
or refuses when there is none. For a closed chain start along the section
normal, reversing at that same joint on request.

Use a pipe shell with the path plane normal as fixed binormal. Place
the original section at the first vertex without correction. With
unit tangent T, binormal B and left normal N = B × T, each section point
keeps its coordinates n and b along N and B. For arc length s the map
is C(s) + n N(s) + b B. Its Jacobian is 1 − n κ, where κ is signed
curvature. Integrating over the section and path gives

```text
V = A (L − n_centroid Δθ)
```

Use the accumulated signed turn including full turns. On a quarter
circle of radius 10 mm, a square of side 2 mm centred 2 mm inward
travels on radius 8 mm. Pappus gives 4 × 8 × π/2 = 16π mm³.
With the same outward displacement the volume is 24π mm³. Two
10 mm straight runs add 80 mm³. The latter chain with the inward
offset gave 130.26548245744 mm³, 12 planes and 2 cylinders. Each of
the three path edges generated four faces. Each section edge generated
three. Closed paths have no caps.

## Refuse overlaps before construction

Use the full interval of n over the section, including circular and
cubic extrema. Require positive Jacobian throughout the interval with
linear clearance at bends. For a cubic, bound the speed below by
projecting the derivative controls onto the chord. Bound the signed
cross product of the first two derivatives using every pair of
derivative controls. Subdivide if the bound cannot certify clearance.
Refuse a singular tangent or an unresolved bound.

The two offsets at the ends of the projection interval and, for an
open path, the two end segments bound a planar band. A regular offset
has the same tangent directions as the underlying curve. Restrict each
piece to a narrow tangent cone so it projects monotonically along its
chord. Bound its lateral deviation by the maximum tangent slope times
half the chord length, using the nearer endpoint. Separate nonadjacent
boundary pieces by projection, bisecting the longer chord until the
bounds separate or touch within tolerance. Neighbours have a common
monotone projection or meet an end segment normally. This conservative
band can reject a section whose full widths occur at different heights.

## Measurement and names

Split a private copy into smooth patches for integration at spline knots,
as in [ADR 0037](0037-sketch-splines.md). A pipe can encode the side as
a B-spline surface. The planar path leaves planar rows of control points.
A 2 mm square swept along a 10 mm line and a clamped spline gave
132.6933602450 mm³ with ordinary integration and 132.6933813863 mm³
after splitting. Integrating the speed of each cubic independently
gave 132.6933813855 mm³.

Use operation tag 14 and the set of Generated witnesses from both
wires under [ADR 0007](0007-generative-topological-naming.md). Qualify
each curve and oriented end by its own support plane. A side expression
includes one section curve and one path curve. Both cap roots use the
section plane and their respective travel end. A closed seam has neither
cap root. Keep section indices private to construction.

## Window route

Create and edit [Sweep](../sweep-path.md) through the same changes as
the CLI. Choose distinct section and path sketches by ID. Use the solved
strokes of the accepted version for projection and picking, including
while a preview covers them. Keep the saved pair and direction as the
baseline for minimal edits. Submit preview and Apply through the ordinary
tab transaction. A refused path remains editable.
