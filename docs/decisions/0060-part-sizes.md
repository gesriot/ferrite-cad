<!-- SPDX-License-Identifier: MIT -->
# 60. Part sizes

**Status** proposed.

A size table is local to one document. Store one checksummed CBOR payload
in an optional strict SQLite table `part_sizes`, created on first use like
the [drawing sheet](0057-drawing-dimensions.md). Opening an older part
does no migration. Model versions, snapshots, Undo and checkpoints include
the extension automatically. No geometry or kernel handle enters the table.

Column identities are stable object IDs. Capture the original expression
or feature enabled state when adding the column. Each named row holds
ordered input strings. Empty means the original input, even after moving
through a row with an override. Dropping a column restores the original.
One row is active. Its effective inputs are materialised in the ordinary
objects so every consumer sees one model. Removing the whole table drops
only the extension and keeps these inputs. Refuse an inconsistent reading.

A table change participates in the existing edit transaction. Use
[parameter expressions](0009-expressions-and-parameters.md) and
[feature suppression](0011-tree-operations.md) with the same object IDs,
units, validation and rebuild rules. Parameter and suppression edits to
a column write its active cell. Other edits stay shared. Rename identifier
tokens in all expressions, including inactive cells and defaults.
Reject removal of an object still required by the table.

Validate tabular input together, including parameter references and units.
A syntactically valid row may still fail when built. Run each check or
export against a private copy of the same version. A failed rebuild cannot
replace the accepted picture or consume an undo step. Measure solid volume
and projected bounds before releasing the shapes. Draw the active name
beside the title without rewriting the sheet or its dimension supports.

[CSV and batch commands](../cli.md#part-sizes) use parameter names and
unique tree names for enabled columns, with object identifiers as a fallback.
Preflight all sanitised output names, including case collisions, then use the
ordinary atomic file publishers. Report failed rows independently. Stop on
cancellation and retain earlier complete files.
