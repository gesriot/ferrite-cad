<!-- SPDX-License-Identifier: MIT -->
# 48. A STEP occurrence as a Body root

**Status** accepted.

## Decision

Start the history with a reference to the import object and a saved occurrence.
The document owns the source bytes once. Read that definition in its local
coordinates and apply the occurrence's entire placement chain. Require only valid
solids with positive volume and positive face areas. Keep the reader's findings.
A failed conversion leaves the imported scene available for inspection.

Only a built root takes its occurrence out of the presentation and exports of the
source. Its siblings still share their original definition. An untouched import
keeps the assembly export of [ADR 0042](0042-step-export.md). Undo restores the
previous document, including the source and the ownership of each occurrence.

## Identity

Use the transfer process while it is alive. A face starts with the source digest
and the file's ADVANCED_FACE number, scoped to this feature. A file number
survives a change of traversal order. A different file can reuse every number,
so a number alone cannot carry a reference across revisions. Refuse missing or
non-unique correspondences. Use the incident face names for edges and vertices,
including the ambiguity rules of [ADR 0007](0007-generative-topological-naming.md).

In the seven canonical files all 48 faces had unique file numbers. Of 622 faces
in the large assembly, three lacked a number, all in the invalid part #2583.
Direct correspondence was also missing for 242 of 1,335 edges and five of 775
vertices, including on valid parts. A traversal index would silently change the
selected edge after a different transfer.

On explicit replacement, match faces once in definition coordinates. Record the
surviving roots in the new revision. Give unmatched faces fresh roots. Normal
rebuild reads the recorded mapping and does no geometric search. A downstream
feature that loses its selection follows the ordinary edit refusal and repair
path. Do not use nearest neighbours or break ties by order.
