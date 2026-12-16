<!-- SPDX-License-Identifier: MIT -->
# 25. Draft named faces about a datum plane

**Status:** accepted.

## Problem

A part needs clearance in the direction it leaves a mould. Its walls
should move while the section at a chosen height stays the same. A datum
can follow a face or place this neutral section at a signed offset.

## Decisions

1. Store one `feature.draft` with a predecessor, 1 to 1000 distinct face
   references, a datum plane, a reversal flag and an angle expression in
   radians. Resolve the references in the predecessor as for
   [Shell](0022-shell.md). Use the existing envelope and unknown-kind
   refusal. Key version 1 of `feature.draft` by document tolerance,
   predecessor key, evaluated neutral frame, canonical reference meanings,
   reversal and evaluated angle. The bridge fingerprint is part of kernel
   identity. Existing operations keep their key algorithms.
2. Pull along the datum normal, or against it when reversed. Use the
   positive angle directly in one `BRepOffsetAPI_DraftAngle` operation.
   A wall initially parallel to the pull moves inward by d times the
   tangent of the angle at distance d along the pull. Leave the neutral section
   fixed. Retain every valid solid under
   [ADR 0008](0008-multibody-results.md).
3. Use the common cancellation, preparation and publication path. Follow
   [ADR 0007](0007-generative-topological-naming.md). Draft produces the
   generated faces. A single modification preserves the input name.
   Name new boundaries by incidence and available history. Indistinguishable
   descendants of one source keep a shared name.
4. Reject a wrong datum kind or invalid face list as input. Require a
   finite angle strictly between 0 and 90 degrees. A
   missing evaluated plane or unresolved face is a topology failure.
   Report builder and validity failures as kernel errors. Identify a
   problematic face by its name. A newly broken dependent refuses the
   transaction. A saved failure opens for repair.
5. Create with `add_feature`. Use `set_faces`, `set_draft_plane`,
   `set_draft_direction` and the `draft_angle` expression slot to edit.
   Inspect and rebuild report the faces, datum, angle and direction.
   Use the ordinary topology report for references.
6. Offer **Draft…** on a Body with a built solid and **Edit Draft…** on
   a saved Draft, including a failed one. Pick faces in the viewport as
   for Shell, choose a datum from the plane list, enter the angle and
   offer **Reversed**. Preserve text under
   [ADR 0020](0020-edit-saved-sweeps.md). Apply one transaction through
   the owning session. Show the exact library reason inside “Could not
   apply the change: …”. Compare the saved model with the CLI after cold
   opening under [ADR 0021](0021-window-and-cli-parity.md).

## Native history

On OCCT 8.0.2, a 60 × 40 × 10 mm plate pulled along +Z at 5 degrees
narrowed above the neutral plane. Reversing the pull with the neutral
at the base gave 24885.092324 mm³, the same as negating the native angle.
All successful single-solid cases below gave one valid solid.

| Faces | Neutral z (mm) | Volume (mm³) | Generated faces | Modified faces |
| --- | ---: | ---: | ---: | ---: |
| Four sides | 0 | 23135.319053 | 4 | 2 |
| Four sides | 5 | 24002.551422 | 4 | 2 |
| Wall of a 20 mm diameter cylinder, 10 mm high | 0 | 2874.754440 | 1 | 2 |
| Two opposite sides normal to X | 0 | 23650.045346 | 2 | 4 |
| Four sides after rounding the vertical edges to R3 | 0 | 23078.402506 | 8 | 2 |
| Four sides and all four rounds | 0 | 23078.402506 | 8 | 2 |

Each output face had exactly one source. Tangency propagated the draft
to the rounds. On the changed solids no edge or vertex had a Generated,
Modified or IsSame match. The top face alone failed at Add with
`Draft_FaceRecomputation`. ProblematicShape was that face. A compound
of two plates accepted one operation on either one or both members.
All faces and edges of the untouched member survived by IsSame.

For a 200 × 200 × 10 mm plate drilled with 100 through holes of diameter
3 mm in one Cut, seven native runs at 1 degree on macOS arm64 gave a
median of 1.201 ms for the four outer walls and 8.520 ms for the 100
hole walls.
