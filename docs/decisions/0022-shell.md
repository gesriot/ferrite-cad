<!-- SPDX-License-Identifier: MIT -->
# 22. Hollow a Body through named faces

**Status:** accepted.

## Problem

A housing needs a wall of controlled thickness and one or more openings. Later
features must be able to refer to its inner walls. Existing support and
end-condition references must resolve when their named entities survive.

## Decisions

1. Store a history feature of kind `feature.shell` with its `previous` feature,
   a nonempty `faces` list of semantic references and a length expression
   `thickness_mm`. The predecessor supplies the solid set in which each face
   resolves. The reference contains its producer, face kind, digest and
   selection (`one` or `all_descendants`); its diagnostic UUID identifies this
   use. The key follows Fillet: domain `feature.shell`, algorithm version 1,
   document tolerance, predecessor key, sorted face meanings and evaluated
   thickness. Reordering the list or changing a diagnostic UUID preserves the
   key. Use the existing document envelope and unknown-kind refusal.
2. Grow the wall inward from the retained faces. Use
   `MakeThickSolidByJoin` with a negative offset, `Precision::Confusion()`,
   skin mode, arc joins and intersection disabled. Arc joins fill gaps between
   offset surfaces; the inward offsets of adjacent faces of a rectangular box
   meet in sharp interior corners. Resolve each opening to exactly one solid
   member under [ADR 0008](0008-multibody-results.md). Hollow each selected
   member once with all its openings and carry the other members unchanged.
   Each changed member must yield one valid solid of smaller positive volume.
3. Expose `GeometryKernel::shell_faces(&ShellRequest, &OperationContext)`
   returning an `OperationResult`. Unavailable implementations report
   Unsupported. Use the common cancellation and publication path. While the
   native builder is alive, collect Generated and Modified lists and test
   membership by `IsSame` in the complete result. Apply the existing
   [naming rules](0007-generative-topological-naming.md) directly. On a box
   or cylinder opened at the top in OCCT 8.0.1, the outer faces are kept and
   each generates an inner face. The opening face is modified into one rim
   and its name survives. Each opening edge is kept and generates one inner
   edge. No edge generates a face in those examples. Apply the same rules to
   adjacent openings: a face trimmed to one rim keeps its name, while a face
   or shared edge deleted without descendants no longer resolves. Edges and
   vertices use the ordinary incidence and history rules.
4. Refuse an empty selection, a non-face, a repeated meaning or a nonpositive
   or nonfinite thickness as input. Unresolved or ambiguous references and
   nonunique solid ownership are topology failures. If the builder fails, a
   member splits, a result is invalid, an opening face is still present by
   `IsSame`, or the hollowed member loses no volume, report a kernel failure
   naming the feature and thickness in the document's display unit. A newly
   failed dependent refuses the whole edit. A saved failed Shell can open
   for repair.
5. The CLI adds a feature of kind `shell` through the versioned `add_feature`,
   with a `faces` list and a `thickness` such as `{"value":2,"unit":"mm"}`.
   Replace the face set with
   `set_faces` and change thickness through `set_expression` on
   `shell_thickness`. Inspect exposes stored references, diagnostic UUIDs and
   thickness in display units. Rebuild reports thickness and the counts of
   references and resolved faces. Print topology exposes the result names.
6. In the window, **Shell…** on a Body row opens a draft with
   **Add selected face**, **Remove face**, a thickness field and **Add shell**.
   The accepted viewport selection must have one usable meaning for the
   current version. Share the selection-list widget with the edge forms.
   **Edit Shell…** on a saved Shell, including a failed one, opens its face
   list and thickness. Following [ADR 0020](0020-edit-saved-sweeps.md),
   untouched text retains the stored expression; a formula shows its source
   and directs the user to change it in Parameters. Apply sends only changed
   fields, in one transaction on the owning session. Compare CLI and window
   payloads, volume, area and names after a cold reopen, as well as a too-thick
   wall refusal, cancellation and Undo, under [ADR 0021](0021-window-and-cli-parity.md).

## Native history on an opening

On OCCT 8.0.1, a 40 × 30 × 20 mm box with a 2 mm inward wall and the top
opened yields one valid solid of 7,152 mm³. Its eleven faces are planar.
The five retained faces each generate one inner face. The top has no
`IsSame` member in the result. Yet `Modified(top)` contains the planar rim,
with two boundary wires and area 264 mm², and `IsDeleted(top)` returns false.
Each of the four opening edges generates an inner edge. None generates the
rim face. Extruding a rectangle instead of using a box primitive gives the
same relations.

A cylinder of radius 10 mm and height 20 mm opened at the top has just one
opening edge. With a 1 mm wall, the valid solid has volume 461π mm³. The
top's only modification is the annular rim of area 19π mm². The opening
circle generates an edge. Because the modified rim
belongs to the result, the membership filter accepts it. Under ADR 0007 a
single modification retains the original face name. This gives the rim the
same identity as trimming the top face with an equivalent blind Cut.

Opening both the top and the cylindrical side of the same cylinder leaves a
solid disk of height 1 mm and volume 100π mm³. OCCT reports the original top
and its circular edge as deleted, with empty Modified and Generated lists.
The new upper face is generated by the bottom face. On a box opened at the
top and on one adjacent side, each opening face has a single modification,
but their shared edge is deleted with no output.

## Alternatives considered

- Refusing Shell whenever an opening disappears would reject valid parts
  even when no later feature uses the deleted entity.
- Redirecting a reference from the cylinder lid to the disk generated by
  its base would move a supported sketch by 19 mm and change its parent.
- Reinterpreting the opening as deleted and the rim as generated would give
  Shell and the equivalent Cut different names for the trimmed face.
- Requiring opening edges to generate the rim would require inventing
  history, since OCCT reports only edge outputs for them. Matching the rim
  by geometry cannot establish its provenance.
- Picking a replacement by position, area or traversal order could silently
  move a downstream feature to a different face.
- Treating all members as one offset input could alter a solid on which the
  user selected no opening.
- Overloading the edge replacement request would let a face edit change the
  meaning of an existing CLI request.

## Consequences

A reference to an opening face trimmed into one planar rim resolves to that
rim. Fillet and Chamfer edges and Shell opening faces resolve in `previous`.
A [face datum](../datum-planes.md) and the
[sweep ends `up_to_face` and `up_to_vertex`](../extrude-and-revolve.md#referenced-end-conditions)
resolve in their stored `result`. Shell can affect those references when the
support is Shell or a feature downstream of it.

References to a completely removed opening or shared edge fail to resolve in
the Shell result. If this introduces a new dependent failure, the transaction
refuses the edit and preserves the accepted version. Without that dependency,
the valid Shell builds. The generated inner faces have Shell as their producer
and can be selected for later operations. A closed void, an outward wall and
thickening a surface require separate modelling decisions.

[ADR 0029](0029-shell-outward.md) adds outward walls and closed cavities.
