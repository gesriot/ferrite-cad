<!-- SPDX-License-Identifier: MIT -->
# 31. Keep a sketch point on a supporting curve

**Status:** accepted.

## Decision

Store one point reference and one curve UUID in `point_on_curve`. The point
can slide along the infinite line through the two line ends or along the
full circle carrying a circle or arc. Construction geometry participates.
Use [coincidence](../sketch-constraints.md) for a joint at a specific end.

Use PlaneGCS PointOnLine for a line and PointOnCircle for either circular
target. Both circular targets expose their own centre and radius. No new
unknown, projection parameter or limit on an arc angle is needed. Check
the answer independently in sketch units using perpendicular distance
to the line or radial distance minus the solved radius. A collapsed line
has no direction and cannot satisfy the rule.

## Evidence

In the pinned solver both PointOnArc and PointOnCircle call the same
point-to-centre distance equation with the curve's radius. Neither reads
the start or end angle. For a quarter arc centred at (1, 2) starting at
angle zero, a horizontal alignment with the centre and a seed at (−3, 2)
gave (−4, 2) at radius 5 and (−6, 2) at radius 7. Both sweep directions
kept the point outside the drawn quarter. A point on a fixed construction
line beyond its end retained one degree of freedom.
