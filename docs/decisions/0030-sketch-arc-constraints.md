<!-- SPDX-License-Identifier: MIT -->
# 30. Constrain circular arcs without changing their direction

**Status:** accepted.

## Decisions

[ADR 0013](0013-sketch-drawing-and-profile.md) gives an arc the signed sweep
`end_angle - start_angle`. Its centre, radius and angles remain the only
stored geometry. Start and End identify the stored ends even when a profile
walks backwards. A sketch without constraints still bypasses the solver.

Give each arc its own identifier in the solver. Derive two addressable points
from the saved angles. PlaneGCS sees the centre, both points, the radius and
two continuous angles. For a negative sweep, exchange both points and both
angles at this boundary so that the native arc starts counterclockwise.
References keep their original point identities. Exchange the angles back
when reading the solution. Apply the document's finite-number and zero
normalisation to the start and add the signed solved sweep to get the end.
Reconstructing the sweep from endpoint directions would lose whole turns.

Check both coordinates of both ends independently against the solved
centre, radius and angles. Refuse a changed sign, a radius or arc length at
or below the document's linear tolerance, or a sweep reaching a full turn.
Identify the arc in the constraint error. Only the temporary drawing gets
solved coordinates. Storage and cache encoding stay unchanged.

## Evidence

The pinned PlaneGCS left five degrees of freedom for a free arc (nine
unknowns and four internal equations). Fixing the radius left four.
At a line and arc joint, coincidence and perpendicularity to the radius
left six degrees of freedom. Coincidence and curve tangency left seven
at exact contact and reported redundancy.

A successful solve could still cross zero or a full turn. In the clockwise
probe the recovered sweeps included +0.1001674, approximately zero and
-6.3833527 radians. A valid edit across the angle seam retained a start
of 6.3831853 and sweep of -0.1800856 radians.
