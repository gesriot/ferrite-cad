<!-- SPDX-License-Identifier: MIT -->
# 38. Rename a model object by identity

**Status** accepted.

## Decision

Use `rename_object` with an object UUID and a nonblank, single-line name in the
existing versioned edit transaction. Only the stored display name changes for
an ordinary object. Preserve its UUID, position, ownership and dependencies.
For a parameter, use the existing parameter rename so expression references and
the parameter name change together under the parameter naming rules. A failed
request leaves the previous version intact. One Undo restores the old names.

The tree, operation forms and rebuild summaries use the same short labels.
Count each stored object once, in document order. If several objects have the
same label, append #1, #2 and so on to all of them. A history row or a profile
reference reuses the label of its object. These numbers can change on a later
edit and never form part of a stored name or an edit address.

## Alternatives and consequences

A window-only alias would disappear on reopening the file and could disagree
with the CLI. Replacing an object to give it a new name would break references.
The existing name column and transaction suffice. Neither the file format nor
the requests that create geometry change.
