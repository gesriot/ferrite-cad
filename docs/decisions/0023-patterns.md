<!-- SPDX-License-Identifier: MIT -->
# 23. Repeat feature tools or a whole Body

**Status:** accepted.

## Problem

A row of holes, a bolt circle and a mirrored housing should follow the source
when it changes. Repeating a Cut requires the tool that made it. Copying the
solid after that Cut would copy the rest of the part as well.

## Decisions

1. Store one history feature, `feature.pattern`, with `previous`, a source and a
   transform. A source is either the whole result of `previous` or an ordered,
   nonempty list of distinct earlier Extrudes or Revolves in that Body. Allow
   Add, Cut and Intersect. A NewBody sweep has no such operation on a predecessor.
   Keep the document envelope and unknown-kind refusal.
2. Count the original as instance zero. A linear pattern translates copy k by
   k times the positive pitch along a unit direction. Use a nonzero document
   vector or a straight edge of `previous`. A circular pattern rotates about an
   explicit axis, a straight edge or the axis of a circular edge of `previous`.
   Divide a full turn by count. Divide a smaller positive span by count minus
   one to include both ends. Reversing changes the sign of the increment.
   Count is an integral scalar expression from 2 to 1000. Pitch and span are
   length and angle expressions. A mirror reflects once in a datum plane.
3. Reuse each source tool as built against its own predecessor, then transform
   it. Through all may stop inside a thicker section at the destination.
   Up to next likewise uses the original limit. For each source in list order
   apply its operation once with all its copies against the running result.
   For a whole Body fuse transformed copies of `previous` with the original.
   Retain all valid solids under [ADR 0008](0008-multibody-results.md).
4. Use the common kernel operation result, cancellation, history and publication
   paths. A missing implementation reports Unsupported. Qualify each copied
   source meaning by the pattern producer, source and index k. Distinct copies
   never share a name with one another or the original. Count, placement and
   unrelated copies do not identify a copy. Kept and singly modified original
   entities retain their names. A deleted entity has no surviving binding.
   Preserve [ADR 0007, section 2](0007-generative-topological-naming.md#2-boundaries-use-named-faces-and-history-witnesses)
   for indistinguishable parts of one source entity within one instance.
   Exact selection refuses an ambiguous name and `all_descendants` selects
   the complete set. Overlapping drillings can form a slot.
5. Key the result in domain `feature.pattern`, algorithm version 1, by document
   tolerance, predecessor key, ordered source tool keys, transform kind and
   resolved geometry, evaluated count and pitch or span, and direction sense
   where applicable. A mirror uses its evaluated plane frame. Existing source
   results, names and keys stay unchanged.
6. Reject malformed sources, invalid dimensions, wrong reference kinds and
   unsuitable geometry as input. Missing or ambiguous topology and an unbuilt
   source are topology failures. A failed builder, invalid solid set or copy
   leaving no face is a kernel failure. Identify the missing indices. Newly
   broken dependents refuse the transaction. A saved failed feature opens
   for repair.
7. Use `add_feature`, `set_pattern_source`, `set_pattern_geometry` within the
   saved transform kind and the expression slots `pattern_count`,
   `pattern_spacing` and `pattern_angle`. Changing kind means replacing the
   feature. Inspect shows the source, geometry, expressions and display values.
   Rebuild reports instance count and result. Print topology exposes copy names.

## Native history

On OCCT 8.0.1, copying with BRepBuilderAPI_Transform retained a one-to-one
mapping to the input subshapes. A non-destructive boolean with all transformed
tools in SetTools gave each output face one input face through Modified,
Generated and IsSame membership. Each example produced one valid solid.
Replaying the history with distinct input names gave the following counts.

| Case | Volume (mm³) | Entities | Names |
| --- | ---: | ---: | ---: |
| Five R3 holes at pitch 10 in a 60 × 40 × 10 plate | 22586.283306 | 56 | 56 |
| Six R2 holes in a disk of radius 30 and thickness 5 | 13760.175823 | 44 | 44 |
| L boss of area 64 and height 5 mirrored about x = 30 | 24640 | 100 | 100 |
| Drilled half plate fused with its reflection | 23434.513322 | 54 | 54 |
| Eight positions before checking contribution | 22444.911636 | 68 | 68 |
| Five R3 holes at pitch 4 | 22834.081872 | 80 | 56 |

The disk edge supplied the rotation axis. The L corner at (9, 9, 15) appeared
at (51, 9, 15). Both touching faces of the two halves disappeared. Each top
face had one Modified successor. Position 5 at x = 60 cut half a hole. For
positions 6 and 7 no tool face survived or produced a result face.

In case 6 each copy left two wall faces. The two parts of the wall at x = 18
shared all eight historical boundary witnesses. Under
[ADR 0007, section 2](0007-generative-topological-naming.md#2-boundaries-use-named-faces-and-history-witnesses)
four face pairs, twelve edge pairs and eight vertex pairs shared names.
Reversing tool order left the counts unchanged. Coordinates, traversal order
and the periodic seam cannot supply a durable tie-breaker.

## Window route

Offer **Pattern…** and **Mirror…** on a Body with a built result. Offer
**Edit Pattern…** and **Edit Mirror…** on saved features, including failed
ones. Select features in Model with **Add selected feature** and
**Remove feature**, or choose **Whole body**. Choose **X**, **Y** or **Z** for the
linear direction or the circular axis. The axis passes through a point in
millimetres that defaults to the origin. Show any other saved direction as
**Saved: …** and retain it until another direction is chosen. Use the shared
reference picker for **Use selected edge** and list datum planes, including
face datums, for a mirror.

Show count, spacing or angle and **Reversed** where applicable. Preserve
expression text under [ADR 0020](0020-edit-saved-sweeps.md), submit one
transaction and compare cold results with the CLI under
[ADR 0021](0021-window-and-cli-parity.md).
