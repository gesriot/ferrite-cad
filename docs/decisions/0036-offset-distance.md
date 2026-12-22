<!-- SPDX-License-Identifier: MIT -->
# 36. Drive a copied chain with one length parameter

**Status** proposed.

## Decision

Keep [Offset](0033-sketch-offset.md) free by default. With **Keep distance**,
create a named length in the same transaction as the copy. The window offers
the first available name from Offset1, Offset2 and so on. A parameter gives
the wall one visible control in Parameters even if a user later trims or
deletes the first edge.

For each parallel pair, dimension the start of the copy against the
[oriented support](0034-point-line-distance.md) of the original line.
Account for a member stored against the direction of travel. For a round
member keep the common centre and dimension only the copied radius. Add or
subtract the thickness from the source radius at the time of copying,
using the direction of the sweep. A line and a tangent arc then reach the
same joint for each thickness.

Use the expression operand `offset(Wall)` for the distance and, for example,
`10 mm - offset(Wall)` for a radius. It reads one strictly positive length
parameter. Checking only the resulting radius would accept zero or negative
thickness on a chain made entirely of arcs. Rename and dependency checks
use the identifier token as for any other parameter.

## Solving a change

On a free sketch, both sides of a distance equation can move. Before solving
a changed thickness, group the copied dimensions by parameter. Use the
signed change of distance or radius to offset that chain again, including
the corner intersections. Seed only the copied curves. If later edits have
broken the chain, solve the remaining rules normally. Reject a collapse
before publishing the transaction.

For a 40 × 30 mm rectangle extruded 5 mm, changing the inward offset from
5 to 3 mm leaves the original contour in place and changes the wall volume
from 3000 to 1920 mm³.

## Consequences

Existing records keep their encoding. Documents using the new expression
operand require a reader that understands it. No rule owns another rule,
and there is no stored chain object. A later independent change to the
original radius does not rewrite the constant in the radius expression.
Deleting all consumers of a saved parameter leaves an ordinary unused
parameter that can be removed.
