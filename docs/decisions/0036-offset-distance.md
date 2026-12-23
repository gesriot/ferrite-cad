<!-- SPDX-License-Identifier: MIT -->
# 36. Drive a copied chain with one length parameter

**Status** accepted.

## Decision

Keep [Offset](0033-sketch-offset.md) free by default. With **Keep distance**,
create a named length in the same transaction as the copy. The window offers
the first available name from Offset1, Offset2 and so on. A parameter gives
the wall one visible control in Parameters even if a user later trims or
deletes the first edge.

Use the [oriented support](0034-point-line-distance.md) of the source line
and account for members stored against the direction of travel. Keep
circular centres coincident. The signed sweep determines which radius
should be larger.

## Smooth joints

Transfer explicit tangency to the copied ends. At a point of tangency,
sliding the endpoint along the tangent has zero first derivative in the
normal direction. Coincidence and a normal distance at that joint can
therefore produce a singular solve. If the source looks smooth at an arc
but lacks a Tangent rule, ask the user to add it first. Leave the source
unchanged.

- With no tangent ends, give the copied line Parallel and a perpendicular
  distance from its start to the original support.
- With one tangent end, keep Parallel. The arc determines the gap.
- With two tangent ends, the arcs determine both direction and gap.
- Give each circle or run of mutually tangent arcs one radius difference.
  At an arc joint, the fixed relation between centres and tangency
  propagates the signed change to the next radius, including when the
  sweep reverses.

On a slot with fixed arc centres and one radius dimension, changing that
radius from 10 to 12 mm preserves a 3 mm wall. With the dimension removed,
the two radii remain free to change when dragging the source.

## Radius difference

The new `radius_difference` rule names two distinct arcs or circles by
`source` and `copy`, a `side` of `smaller` or `larger` and a strictly positive
length expression `distance`. Both endpoints of the relationship are whole
curves. Centre coincidence remains a separate rule. The distance uses the
ordinary distance expression slot. Keep distance writes the same parameter
name into each dimension, with no extension to the expression grammar.

PlaneGCS receives the linear equation
`r(copy) - r(source) = signed_distance`. The target is negative for
`smaller` and positive for `larger`. Both radii remain solver variables.
The independent residual checks magnitude and sign. With a 2 mm inward
offset, changing a 10 mm source to 12 mm takes its copy from 8 to 10 mm.

## Solving a change

On a free sketch both sides of a distance equation can move. A sketch edit
compares the old and new dimension values. The parallel and point-line
pair identifies a copied line. The radius difference identifies a copied
round curve. Follow tangent joints to find the other members of the copy.
Shift each connected copy by the common change before solving, using the
same corner construction as Offset. The seed depends on the rules and
values, so a literal and an equivalent formula behave alike.

If construction fails, solve with the existing coordinates. For example,
a ring of radius 10 mm and thickness 8 mm can change to radius 20 mm and
thickness 15 mm in one edit. Applying the thickness change alone would
collapse the inner circle. The simultaneous solve gives a 5 mm radius.

For a 40 × 30 mm rectangle extruded 5 mm, changing the inward offset from
5 to 3 mm leaves the original contour in place and changes the wall volume
from 3000 to 1920 mm³.

## Consequences

Existing records keep their encoding. A document containing the new rule
requires a reader that understands it. As with Radius, a cut keeps the
relation on the first surviving round piece. Removing either curve removes
the relation. Deleting all consumers of a saved parameter leaves an ordinary
unused parameter that can be removed.

The sketch editor draws a ΔR label and allows numeric edits of literal
dimensions. To drag a linked circle rim, request the pointer radius with a
temporary radius rule. Only the solved drawing enters history. A directly
dimensioned radius stays fixed as in [ADR 0017](0017-sketch-drag.md).
