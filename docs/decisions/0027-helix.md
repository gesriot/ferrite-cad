<!-- SPDX-License-Identifier: MIT -->
# 27. Sweep a section along a cylindrical helix

**Status:** accepted.

## Problem

A thread or coil advances along an axis while turning. Extrude and
Revolve each supply only one of these motions.

## Decisions

1. Store `feature.helix` in the existing envelope. Keep one Profile
   dependency, a Revolve axis, pitch (length), turns (scalar), handedness,
   direction, operation and predecessor. Require positive pitch and
   0 < turns ≤ 100. Allow fractional turns. Default to right-handed and
   forward. Only NewBody has no predecessor. Key version 1 by kernel
   identity, document tolerance, evaluated profile and axis, pitch and
   turn values, handedness and direction. Use the shared boolean key for
   operation and predecessor. Leave existing key algorithms unchanged.
2. Require one region. Carry every contour on the same helix starting
   at the first spine vertex without correcting its orientation. Use
   the [common wall assembly](0040-sweep-path.md#hollow-sections).
   Check the span of the complete section against the pitch.
   Sweep with a fixed binormal along the axis. Use a line in cylindrical
   parameters and split it into the fewest equal 3D edges of at most
   one turn. A count one ULP above a whole number, as from `0.9 / 0.3`,
   failed to build a remaining sliver edge.
   A positive right-handed turn rotates +X toward +Y about +Z. Reverse
   negates both rotation and travel. Left-handed negates rotation alone.
   Use the common Add, Cut and Intersect path with all valid solids
   under [ADR 0008](0008-multibody-results.md).
3. Use common cancellation, preparation and publication. Apply
   [ADR 0007](0007-generative-topological-naming.md) with operation tag
   13. Derive sides from the profile curves on their sketch plane,
   helical edges from stored curve ends where available and caps from
   the start and end roots. Use incidence for boundaries. Indistinguishable
   spans retain a shared name. Exact selection refuses ambiguity.
4. Refuse a profile that reaches across or touches its axis or spans
   at least one pitch along it before sweeping. Within the document's
   linear tolerance a profile touches the axis or the next turn. Classify these and bad
   profiles, values, axes or predecessor choices as input errors.
   Report unavailable upstream results as topology failures and builder
   or validity errors as kernel failures. Reject new failures atomically.
   Open a saved failed Helix for repair.
5. Use `add_body` or `add_feature`. Edit with `set_helix_axis`,
   `set_helix_handedness`, `set_reversed`, `set_operation` and the
   `helix_pitch` and `helix_turns` expression slots. Report `helices` in
   inspection and rebuild. Allow whole Body patterns. Keep feature
   patterns restricted to Extrude and Revolve.
6. Offer **Helix…** in Model on a sketch with a profile for a new Body
   or an operation on a built Body. Offer **Edit Helix…** on saved
   features including failed ones. Show the Revolve axis choices, pitch,
   turns, **Left-handed**, **Reverse** and operation. Follow
   [ADR 0020](0020-edit-saved-sweeps.md) for text. Apply one transaction
   through the owning session and show the exact library refusal inside
   “Could not apply the change: …”. Compare cold reopens with the CLI
   under [ADR 0021](0021-window-and-cli-parity.md).

## Native history

Five OCCT 8.0.2 runs on macOS arm64 gave identical histories. Each
profile edge generated one side per spine edge. Each profile vertex
generated one helical edge per span. No input edge survived directly
or through Modified. FirstShape and LastShape identified both caps.
A square at one and ten turns gave 6 and 42 faces respectively.
The five-turn triangle gave 17. In the two-turn Cut, the cylinder wall
split into three, both cylinder ends survived, and each of the eight
other faces had one tool source.

For a 2 mm square at radius 10 mm with pitch 5 mm, Pappus gives
80π mm³ per turn. At 100 turns the ordinary volume integral on a single
spine edge missed by 0.227% with either Frenet or fixed binormal.
Adaptive integration on the same fixed-binormal shape reduced the
relative error to 1.03 × 10⁻⁹. One edge per turn gave 8.1 × 10⁻¹¹ with
ordinary integration and a median build time of 116 ms over seven
runs. Use 100 turns as the tested limit, bounding the number of spans.
The auxiliary helix missed by 0.044% at one turn and took 47 seconds
for ten separate turns.

At pitch 1.5 mm the analyzer accepted three overlapping turns and
counted 240π mm³ instead of the union's 200π. Equal pitch and height
also passed on a single edge. The analyzer accepted a section touching
the axis on one edge and a crossing section with almost zero signed
volume on both spine layouts. Native validity alone cannot guard these
inputs.

## Consequences

Compare all sweep corpora across platforms and solver modes by quantity.
Require exact topology counts, ambiguity counts and name bindings. Allow
at most 10⁻⁷ mm for lengths and bounds, the default linear tolerance of
the document. This keeps the limit independent of the coordinate origin.
Allow a relative difference of at most 10⁻⁷ for volume and area, with no
absolute floor. Keep the analytical checks on each host.

For the two-turn Cut in a cylinder of radius 12 mm, the untouched wall
still reaches Y = ±12 mm. OCCT bounds include a small margin around faces
trimmed by approximated intersection curves. Both solver modes gave the
same measurements on each host.

| Platform | Volume (mm³) | Y min (mm) | Y max (mm) |
| --- | ---: | ---: | ---: |
| Linux | 8758.760360977860 | −12.000000139636 | 12.000000120450 |
| macOS | 8758.760103788991 | −12.000000103402 | 12.000000102618 |
| Windows | 8758.760261691474 | −12.000000102181 | 12.000000102618 |

On macOS, increasing the path radius by one unit in the last place (ULP)
while keeping the section fixed changed the ordinary volume integral
by 4.11 × 10⁻⁴ mm³. Decreasing it by one ULP changed the integral by
3.75 × 10⁻⁴ mm³. Both exceed the cross-platform spread of 2.57 × 10⁻⁴ mm³.
Adaptive integration moved by less than 10⁻⁹ mm³ in the same probe.

Of the other 59 rows, 51 agreed within one binary64 ULP after reading
the tables. Two Loft rows and six Helix rows differed by more. The
largest relative volume difference among these 59 rows was 6.88 × 10⁻¹⁵.
The spring's minimum Y differed by one unit in the last printed decimal
place (10⁻¹² mm, or 563 binary64 ULPs).
