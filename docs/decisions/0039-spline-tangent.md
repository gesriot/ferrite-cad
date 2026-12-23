<!-- SPDX-License-Identifier: MIT -->
# 39. Join an open spline to a line or arc

**Status** accepted.

## Storage

Extend the strict, untagged operands of the `tangent` rule. A new pair
`spline` and `neighbour` names two points. The first uses the permanent
point ID from [ADR 0037](0037-sketch-splines.md). It must be the first
or last point of an open spline. The second names the start or end of
a line or arc. Each spline end accepts at most one such rule.

The old operand pairs and spline geometry keep their exact encoding.
An older reader rejects the new pair because neither of its two known
forms matches. A different boundary condition can add its own operand
pair later. Removing this rule restores a natural end. The window
removes the rule with either curve and restores both on Undo. A CLI
edit must remove the rule along with a referenced curve or point.

## Construction

Solve the two points as coincident. A joint replaces a snap on the
same pair. PlaneGCS needs only the point coordinates. Fit the cubic
after solving, using the same drawing for both points and directions.
At the first point travel along the neighbour into the joint. At the
last point travel away from it. For an arc, rotate the radius by a
quarter turn in the direction of its signed sweep and reverse when
traversing the arc backwards.

Let T be this unit direction times the length of the adjacent spline
chord divided by its parameter interval h. Keep the interior equations
from ADR 0037 and the natural condition at each free end. With D the
chord slope and M the second derivative, the clamped rows are

```text
2 h[0] M[0] + h[0] M[1] = 6 (D[0] - T[0])
h[n-1] M[n-1] + 2 h[n-1] M[n] = 6 (T[n] - D[n-1])
```

This speed gives a handle one third of the local chord, independent
of the length of the neighbouring line. Two aligned ends on one
straight span reproduce the linear parameter exactly. For a unit
quarter circle with just the two ends, the largest sampled radial
errors at half, full and one and a half times this speed were 0.168,
0.043 and 0.082 respectively (4,096 intervals). Use the full speed.
The joint guarantees a common tangent direction. Curvature can change.

## Consequences

The same solved tangent controls sweep poles, the scene, mouse picking,
point insertion and checks for crossings. The profile keeps one edge
and one side name per spline. The solver corpus includes a prism with
both ends clamped, one to a line and one to a clockwise arc. Moving
the neighbours from their saved positions makes both tangents
horizontal. Independent integration gives 323.71820417 mm³.
