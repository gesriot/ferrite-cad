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

Use one region and the solved presentation of the path.
An open drawing can supply a path even when it supplies no region.
Use every non-construction line, arc and cubic. A spline keeps its fitted
poles and knots, including any [end tangents](0039-spline-tangent.md).
For a full circular path use two arcs to specify the joint.

## Transport

Check endpoint degrees, then walk the unique chain from a free end,
or a joint on a closed path. There must be no unused edge. Two lines
may turn at their joint, including the seam. Require a common oriented
tangent wherever either neighbour is curved. The sketch solver leaves
about 1e-11 radian at such a joint, so accept a turn that moves no wall
by more than the linear tolerance. Extending an arc or a spline to a
cutting plane changes its transport and can introduce a second
intersection. Use a tangent bend for a rounded joint.

Each start candidate lies on the profile plane with tangent parallel to
its normal. On a periodic spline use its first interpolation point.
Prefer the start nearest the midpoint of the profile's projected width
in the path plane, breaking ties by local X then Y. Reverse chooses the
other eligible end or refuses when there is none. For a closed chain
start along the section normal when possible. Reverse requires the
other direction to be perpendicular to the profile at that same joint.

On a closed path also consider perpendicular crossings inside lines and
arcs. Intersect each line with the section plane. For an arc that plane
must contain its centre within linear tolerance. Test both radial
directions in the plane against the stored angular interval. Rank joints
and crossings by the same projected midpoint, then local X and Y and
curve ID. A joint wins a tie within linear tolerance, which preserves the
traversal, key and archive of a sweep that starts at one. Without a
nearer crossing a joint anywhere on the profile plane would take over: a
profile halfway up one side of a stepped outline would start at the step
on the opposite side.

Reverse uses the same crossing, with the opposite travel direction.
Within linear tolerance of a joint a section can qualify on just one
side. If Reverse would otherwise fail there, look for a strictly interior
crossing of that same curve only.

Start construction at the endpoint from which travel reaches that
crossing. Translate a working copy of the section back along a line,
or rotate it about the arc centre by the change in tangent. This carries
the offset and orientation together. Keep the sketch and path curves
intact. Splitting the path at the crossing would divide the sides and
give the pieces indistinguishable names.

Use a pipe shell with the path plane normal as fixed binormal. Place
the section at the first vertex without correction. With
unit tangent T, binormal B and left normal N = B × T, each section point
keeps its coordinates n and b along N and B. For arc length s the map
is C(s) + n N(s) + b B. Its Jacobian is 1 − n κ, where κ is signed
curvature. Integrating over the section and path gives

```text
V = A (L − n_centroid (Δθ + 2 Σ tan(θᵢ/2)))
```

Δθ counts continuous signed turn including full turns. At a sharp
turn θᵢ the plane through the joint normal to the sum of the unit
tangents cuts both straight runs. Each loses n tan(θᵢ/2) in length,
negative on the outside. Integrate this length over a section edge
to get its wall area, using edge length and its line centroid in
place of area and area centroid. For a 60 by 40 mm frame a centred
2 mm square gives 800 mm³. Moving it 2 mm inward gives 736 mm³.

Build a smooth path with one pipe shell, so its archives stay
identical. At a corner extend both straight runs past the bisector plane
by the size of the section, cut them against it and sew the walls with
just the two external caps for an open path. Follow generated faces and
edges through clipping and sewing. The cut factors derive from the
directed segments and tolerance already in the key. There is no new
field in the file or cache key.

OCCT has a corner mode of its own, RightCorner. In 8.0.2 it smooths turns
below 0.01 radian, refuses turns within 0.025 radian of a reversal and
fits the intersection of two spline walls within 5e-6 mm. On a stepped
path the upper bound along the binormal then varied by 5.64e-7 mm between
platforms, although every turn preserves height. It also splits the rim
of a round or spline wall into edges with the same history, which cannot
be named apart. Cutting against the plane leaves one edge with a
tolerance of 1e-7 mm. A square section on a path of 400 lines takes
1.6 s instead of 0.7 s.

A round wall cut at a turn near 1e-7 radian comes out with a circle for
its rim, up to 6e-7 mm from the other side. Sew within 1e-6 mm.

On a quarter circle of radius 10 mm, a square of side 2 mm centred
2 mm inward travels on radius 8 mm. Pappus gives 4 × 8 × π/2 = 16π mm³.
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

Refuse a 180° reversal. For a line between turns α and β require
its length to exceed n (tan(α/2) + tan(β/2)) by the linear tolerance
at both extremes of n. Use zero for an open end or a smooth joint.
Opposite turns can cancel. Trim or extend the offset lines to their
bisectors before checking distance, so a projecting tip can hit a
distant wall even when the original path clears it.

The two offsets at the ends of the projection interval and, for an
open path, the two end segments bound a planar band. A regular offset
has the same tangent directions as the underlying curve. Restrict each
piece to a narrow tangent cone so it projects monotonically along its
chord. Bound its lateral deviation by the maximum tangent slope times
half the chord length, using the nearer endpoint. Separate nonadjacent
boundary pieces by projection, bisecting the longer chord until the
bounds separate or touch within tolerance. Smooth neighbours have a common
monotone projection. Straight neighbours at a turn meet only at their
mitre. End segments are normal to the path. This conservative band can
reject a section whose full widths occur at different heights.

## Hollow sections

Carry all loops of the region through the same placement, including a
start inside a path edge. Project every loop into the clearance interval.
The extreme coordinates bound the section once. A hole inside the outer
contour cannot increase the required corner length.

Sweep, Helix and Loft build each boundary with the original solid
builder. Keep the outer sides and reverse the inner sides. On an open
run, reuse each outer cap and add the reversed boundary wires of the
corresponding inner caps. On a closed path, each reversed shell encloses
a cavity. Validate the assembled solid before publication. A single
contour goes through the original builder without assembly.

Transfer each wall's history by shape identity with the curve indices
of its own contour. Keep just one pair of cap roots on open runs.
Subtracting solids would introduce a second history operation and
could replace the original wall edges. The solved region already feeds
the cache key, including every inner contour.

Only a Loft can bring two walls together between its sections, so only
there are the walls intersected with each other. On a spring of 30 turns
that search took 1.1 s of 1.8 s.

## Measurement and names

Split a private copy into smooth patches for integration at spline knots,
as in [ADR 0037](0037-sketch-splines.md). A pipe can encode the side as
a B-spline surface. The planar path leaves planar rows of control points.
A 2 mm square swept along a 10 mm line and a clamped spline gave
132.6933602450 mm³ with ordinary integration and 132.6933813863 mm³
after splitting. Integrating the speed of each cubic independently
gave 132.6933813855 mm³.

A circular section on a periodic spline can have two seams on one
surface. Open them on the measurement copy before dividing at knots.
On a four-span loop through (0, 0), (−10, 10), (−20, 0) and (−10, −10),
splitting directly gave a negative signed volume for a valid solid.
Opening the seams gave 145.977368776 mm³ for radii 1 and 0.5 mm, matching
the integrated path length times the annular area. Each wall's two seam
edges have the same incident face and no distinct stored endpoints.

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
