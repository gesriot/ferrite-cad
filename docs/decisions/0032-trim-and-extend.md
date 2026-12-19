<!-- SPDX-License-Identifier: MIT -->
# 32. Preserve the visible drawing through trim and extend

**Status** accepted.

## Decision

Read the solved sketch at the point of each edit in a transaction. Locate
the pick, intersections and retained pieces in that drawing. Include
construction curves. Measure distance along each curve in its original
direction. For extension only the selected curve continues past its end.
Use the [supporting curve rule](0031-point-on-curve.md) for contacts in
the interior and coincidence for a shared endpoint.

A surviving original endpoint keeps its references, even when the point
now belongs to another piece. Remove a rule if it needs a lost endpoint.
Store the new pieces and the pre-edit solved coordinates of every other
curve named by a removed rule. A transferred rule alone never causes its
other curves to be rewritten. Preserve the stored geometry of every
remaining curve and all unrelated rules.

Solve again and check the resulting drawing against the intended geometry
within the linear tolerance. Refuse the transaction if a solve fails or a
curve would move. Publish the removed rules, the curves written from the
drawing and both sketch freedom counts with each accepted edit. The
history entry covers the complete transaction.

## Example

A point stored at (16, 1) mm coincides with a fixed line end at (12, 0) mm.
Trimming away that end removes the coincidence. Reusing the original
coordinates would move the point by √17 mm, about 4.123 mm. Store (12, 0)
as the new starting position. The point is free to move along both axes.
When the new line end coincides with a guide endpoint, the sketch gains
two degrees of freedom overall.
