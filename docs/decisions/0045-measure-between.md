<!-- SPDX-License-Identifier: MIT -->
# 45. Measuring between two elements

**Status** accepted.

## Decision

Always report the shortest Euclidean distance between the bounded elements
in world space. A point inside solid material has zero distance to the
solid. A point in a closed cavity can have positive clearance. A trimmed
face excludes its holes. Report a closest point on each element in input
order and the second point minus the first along the document axes.
Ties can give different valid pairs. No measurement is saved.

The primary reading answers a separate question about the underlying
geometry. Two through holes 6 mm in diameter with axes 25 mm apart
can have a clearance of 19 mm.

| Supports | Primary reading |
| --- | --- |
| Parallel planes or parallel straight lines | Perpendicular separation of the infinite supports |
| Two circular arcs, circles or cylinders, in any combination | Shortest distance between the infinite axes |
| Axis of a cylinder, circle or arc and a parallel plane or straight line | Perpendicular distance from the axis to the infinite plane or line in the window |
| Nonparallel planes or straight lines | Smaller angle between normals or directions |
| Line and plane | Inclination of the line to the plane |
| Other combinations | Use the minimum alone |

Angles range from 0 to 90 degrees. Reversing either curve or either
outward normal leaves the angle unchanged. Skew lines still have an
angle. A line in a plane has zero inclination and a normal has 90 degrees.
Intersecting axes have zero separation even if the finite parts are disjoint.

Directions count as parallel when their tilt moves nothing by more than
1e-7 mm across both elements. The sketch solver and chained placements
leave smaller residues. Compared exactly, a wall would read as an angle
of zero and two parallel axes would seem to meet far away. A flat side
of a loft is a plane and its straight edge a line, although the kernel
stores both as splines.

## Consequences

The kernel returns millimetres and radians. Clients convert once to the
document units. Display clipping and tessellation never enter the distance
search. Native names resolve on the current body. A STEP occurrence
identifies a placement, including all parent transforms. A temporary
partition number selects an element within the current reading of
the stored source. It cannot be used as a feature reference.

A measurement runs on the kernel owner with cooperative cancellation.
No shape handle leaves that thread. A change of revision invalidates
both a pending answer and the previous pair of points.
