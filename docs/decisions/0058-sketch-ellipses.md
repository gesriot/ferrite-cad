<!-- SPDX-License-Identifier: MIT -->
# 58. Ellipses in sketches

**Status** proposed.

## Decision

Store the centre, two positive semi-axis lengths and the counterclockwise
angle of the first axis in the sketch plane. A full ellipse has no trim.
An arc adds a pair of parameters in traversal order. Each parameter is
measured on the unit circle before scaling, so a point in the local frame
is `(semi_a cos t, semi_b sin t)`. Use millimetres and radians internally.
Reject zero sweeps and sweeps of a full turn or more.

Keep the axes in input order. For example, increasing the second radius
through the first must preserve both handles, the curve ID and the side
face derived from it. Only the kernel adapter and DXF writer put the longer
axis first. Both adjust the parameter origin with it. A closed ellipse has
no sketch vertices. The seam belongs to the kernel.

The existing tagged geometry encoding accepts one more kind. There is no
migration, schema change or rewriting of old records. Earlier readers
reject the unknown kind when reading a sketch that uses it.

## Rules and operations

Use a distance from `center` to `axis_a` or `axis_b` for a driving or
reference dimension. The opposite tips are `opposite_a` and `opposite_b`.
An arc also exposes `start` and `end`. Coincident centres make a circle
and an ellipse concentric. The solver keeps the positive axes a quarter
turn apart, including at equal radii. For a line with unit normal n and
radius vectors u and v, the signed support distance is the original side
times `hypot(n.u, n.v)`. This representation avoids singular foci at equal
radii. Arc tangency is to the supporting ellipse.

Use analytic edges for profiles, paths and projections. Display chords
are transient. Trim uses intersections with the parameterised ellipse.
A constant normal offset generally leaves the family of ellipses, so the
sketch offset command refuses it. An elliptical edge seen edge-on also
requires another sketch plane. DXF exports ELLIPSE entities with a major
axis vector, radius ratio and counterclockwise limits.

## CLI example

Supply this geometry to `add_curve`, `add_sketch` or `set_curve_geometry`.
Omit `trim` for the whole ellipse. Here the arc crosses parameter zero.

```json
{
  "kind": "ellipse",
  "center": {"x": {"value": 0, "unit": "mm"}, "y": {"value": 0, "unit": "mm"}},
  "semi_a": {"value": 1, "unit": "in"},
  "semi_b": {"value": 8, "unit": "mm"},
  "angle": {"value": 30, "unit": "deg"},
  "trim": [{"value": -1, "unit": "rad"}, {"value": 1, "unit": "rad"}]
}
```
