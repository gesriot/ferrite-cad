<!-- SPDX-License-Identifier: MIT -->
# 47. Edit sketch corners and reflect geometry with existing rules

**Status** proposed.

## Context

A length on a rectangle usually measures the distance between its vertices.
After rounding a corner, the end of a straight edge is a contact point. Moving
the dimension to that contact changes the size of the part. A third curve or
a projected reference can also locate the original vertex.

## Decision

Follow the [curve edit contract](0032-trim-and-extend.md). Work on the solved
drawing in sketch coordinates. Keep the IDs and directions of surviving sides.
Validate and solve the candidate before accepting one undoable step. Compare
the result with the intended drawing at linear tolerance, including the far
ends of shortened curves. Include removed rules and written curves in the
ordinary edit report. Never shorten a projected edge.

### Corners

Use two named ends of lines or circular arcs meeting at the same point.
A vertex click supplies the pair in drawing order. At a branch ask for two
side picks. Traverse both sides outwards and offset each support towards the
other by the radius. At the sharp vertex the two outgoing tangents have a
signed turn. Keep the intersection where the offset tangents retain this
sign. This follows the local solution even on arcs with two possible roots.
Use the original supports to recover the contacts and retain each far end.
Refuse a radius that exhausts a side, collapses a support or merges the
roots. On refusal, bracket the limiting radius and bisect without a solve.

Keep a construction point at the sharp vertex. Transfer the old end
references there, keeping dimension IDs, expressions and directed segments.
Drop the joint that would now join the point to itself. Put the point on
both infinite supports. A fillet adds a circular arc, two end tangencies
and a radius dimension. The draft gives equal radii one length parameter
per value, following the [shared length precedent](0036-offset-distance.md).
In an edit request the caller can name this parameter or use an independent
numeric radius.

A chamfer adds a segment and two coincident joints. Measure each setback
from the virtual vertex to its new end. On an arc the shorter chord gives
a point distance the solver already understands. A single input initializes
both dimensions to the same value.

### Persistence

Only the edit request gains operations. The saved geometry, parameters,
constraints and expressions use existing records. Without PlaneGCS, accept
an unconstrained drawing by coordinates and omit auxiliary geometry, rules
and parameters. A constrained drawing still requires a successful solve.
