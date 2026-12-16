<!-- SPDX-License-Identifier: MIT -->
# 24. Cut holes at sketch points

**Status:** accepted.

## Problem

A circular Cut describes a straight bore. Drilling a set of holes with a
common counterbore, countersink or drill point should require one feature
and preserve references to each hole when the sketch changes.

## Decisions

1. Store `feature.hole` with a predecessor, sketch, direction, diameter,
   extent and head. Each non-construction Point supplies one centre. Use the
   solved coordinates, even in an open drawing. Ignore all other curves.
   Require 1 to 1000 centres. Retain the existing envelope and unknown-kind
   refusal. Store lengths and angles as expressions in mm and radians.
2. Cut against the sketch normal unless reversed. Measure blind depth from
   the sketch plane to the end of the cylindrical wall. A flat bottom ends
   there. A drill point extends below it by radius divided by the tangent
   of half the included angle. Through all covers the predecessor in the
   chosen direction. A counterbore or countersink starts on the sketch plane.
   Revolve one meridian, translate the resulting tool to each centre and
   submit all copies to one non-destructive Cut. Keep every valid solid of
   this Body under [ADR 0008](0008-multibody-results.md).
3. Use the common geometry operation, cancellation, result preparation and
   publication paths. Identify a tool surface by the Hole producer, stable
   point ID and meridian section. Distinguish wall, drill tip, flat bottom,
   counterbore wall and floor, and countersink. Dimensions, other points and
   traversal order do not identify a surface. Keep the wall and drill tip
   when a head is added. Resolve edges by incident faces and history. For
   indistinguishable splits of one section at one point, `one` refuses and
   `all_descendants` resolves the complete family under
   [ADR 0007](0007-generative-topological-naming.md#2-boundaries-use-named-faces-and-history-witnesses).
4. Key version 1 of `feature.hole` by document tolerance, predecessor key,
   evaluated plane frame, centres sorted by ID with their coordinates,
   direction, extent, tip, head and evaluated dimensions. A bridge build
   changes kernel identity. Existing features retain their key algorithms.
5. Reject wrong sketch kinds, bad point counts, nonpositive or nonfinite
   lengths and angles outside the open interval from 0 to 180 degrees as
   input. The head must be wider than the bore and end before the blind
   depth. An unbuilt sketch or plane is a topology failure. A builder
   failure, invalid solid set or point leaving no result face is a kernel
   failure. Identify the missing point. Refuse newly broken dependents
   atomically and allow a saved failure to open for repair.
6. Create through `add_feature`. Change extent and tip, head or direction
   through `set_hole_extent`, `set_hole_head` and `set_hole_direction`.
   Preserve retained expression text. Use `set_expression` for the diameter,
   depth, tip angle and head dimensions. Report the sketch, count, choices,
   expressions and display values. Expose the point ID in topology names.
   A whole Body pattern includes holes. Feature sources remain sweeps.

## Native history

On OCCT 8.0.2 each result face had exactly one source face through
Modified, Generated and IsSame membership. Each case left one valid solid
in a 60 × 40 × 10 mm plate. The sketch plane was at z = 10 mm. Single
holes were centred at (10, 20) with a diameter of 6 mm.

| Profile | Faces | Volume (mm³) |
| --- | ---: | ---: |
| Blind 8 mm with 118° point | 8 | 23756.816395 |
| Through all | 7 | 23717.256661 |
| Through with 11 mm counterbore 4 mm deep | 9 | 23450.221286 |
| Through with 12 mm countersink at 90° | 8 | 23604.159326 |
| Blind 8 mm with flat bottom | 8 | 23773.805329 |
| Ten through holes in two rows | 16 | 21172.566612 |

The wall was Modified. The tip, flat bottom and counterbore floor survived
by IsSame. The counterbore wall and countersink were Modified. The entry
face disappeared. An extra tool at (80, 20) left the volume unchanged and
all three faces deleted, without a Generated or Modified successor.

For 100 through holes of diameter 3 mm in a 200 × 200 × 10 mm plate,
five native runs on macOS arm64 gave a median of 48.8 ms for one Cut and
519.3 ms for 100 separate circular Cuts. Both left 392931.416529 mm³.

## Window route

Offer **Hole…** on a sketch with a point in a Body with a built solid.
Offer **Edit Hole…** on a saved Hole, including one that failed. Show
diameter, Blind or Through all, depth, Flat or Drill with its angle,
Simple, Counterbore or Countersink with its dimensions, and Reversed.
Follow [ADR 0020](0020-edit-saved-sweeps.md) for field text. Submit one
transaction and show the library refusal inside “Could not apply the
change: …”. Compare a cold reopen with the CLI under
[ADR 0021](0021-window-and-cli-parity.md).
