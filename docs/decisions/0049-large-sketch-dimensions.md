<!-- SPDX-License-Identifier: MIT -->
# 49. Large sketch dimension changes

**Status** proposed.

## Context

A dimension edit changes the equations while leaving the stored drawing
in place. A large jump can carry the solver past the intended solution.
For instance, change a 60 × 40 plate with four 5 mm fillets to
387.55 × 234.7 with a radius of 54.229 mm. A 270° arc at one corner
satisfies the radius, coincidence and tangency equations. Its sign also
passes the [arc traversal checks](0030-sketch-arc-constraints.md). Yet the
outline doubles back at contact. Even area can miss a reversal. A quarter
circle placed outside both sides can have the expected signed area.

## Decision

Try the original system first and accept its exact numbers if valid.
Keep the arc tests on continuous angles. At each **Tangent** between two
ends, also preserve the sign of the dot product of tangent vectors leaving
the joint. Opposite directions give a smooth join, matching directions a
cusp. If a joint flips, name both ends in the refusal.

The translated equation already gives two vectors from the joint. A line
supplies its direction to the other end. An arc supplies its direction
to the centre. Replacing one tangent by its normal turns the dot product
into a cross product. Two normals use a dot product again. The signs
introduced by the choice of arc end and sweep direction are the same
before and after solving. A perpendicular initial pair of tangents does
not establish either branch. A [clamped spline](0037-sketch-splines.md)
takes its direction from its neighbour when interpolated.

Only after non-convergence or a rejected solution, try intermediate sizes.

1. Measure the stored point distances, radii, signed offsets, radius
   differences and fixed coordinates. Interpolate them all with a single
   fraction. This keeps linear relationships, including remaining straight
   lengths and wall thicknesses, consistent. Keep angles, projection pins
   and all other equations in place.
2. Try halfway first. Halve the increment on failure and double it after
   success, stopping at the target. Check every solution against the
   original joint senses and arc directions.
3. Predict the next point positions from the last accepted displacement
   scaled by the ratio of the increments. Reuse the last valid radii and
   continuous angles. For tangencies between supporting circles reuse
   the complete accepted geometry. The input centre separation relative
   to the radii determines internal or external contact.
4. At the target use the original equations verbatim. Publish only that
   solution and its report. Limit the search to 48 attempts and stop at
   the tenth failure, because a failed solve takes several times as long
   as a good one. The longest path over 4800 edits of eight drawings had
   seven. Keep the direct refusal if the search fails. A diagnosed conflict returns immediately
   with the original list of constraints.

## Consequences

Intermediate positions live only during evaluation. No previous document,
cached result or gesture history is an input. The window, CLI and cold
rebuild use the same path. Nothing is written to the sketch and the file
format is unchanged. Drag samples check the joint and arc directions
using their existing solver session without starting a sequence of solves.

A continuous path through feasible dimensions is not guaranteed. The
bounded search may still refuse an edit. It never publishes a partial
move or substitutes a complementary arc to make the profile close.
