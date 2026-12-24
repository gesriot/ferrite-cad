<!-- SPDX-License-Identifier: MIT -->
# 41. Combine bodies

**Status** accepted.

## Decision

Add a Boolean to an existing target history. A punch or insert can be a
complete part, can change after use and can serve several targets. The
scope extends the result sets in [ADR 0008](0008-multibody-results.md).

Store `feature.combine` with a required target `previous`, a nonempty
list of distinct native Body IDs in `tools`, a solid `operation` (Add,
Cut or Intersect) and a Boolean `keep_tools`. The CLI defaults this last
field to false. No fields change on existing objects. An imported STEP
object lacks a native feature history and cannot be used directly.

### Dependencies and ownership

The target keeps the single predecessor chain of
[ADR 0004](0004-feature-predecessor.md). Its tip can reach Combine.
An edge back to the target Body would create a cycle. Each foreign
Body gets a separate `tool_body` dependency from Combine. That Body
already depends on its tip. Extending its history therefore schedules
the tool before its consumers. A support reference would lose the
distinction between a named face and an entire result set.

Resolve each tool at its shown feature, including a saved rollback.
Check cycles on the complete graph before accepting edits, including
face supports and rolled back suffixes. Ownership still forbids forks
and shared tips. The deletion closure follows tool references under
[ADR 0011](0011-tree-operations.md). A failed tool blocks its consumers.
The normal degraded Body path retains the last good result and the
original cause.

### Geometry and names

Pass the target and a single list of tools to one Boolean. Add unites
the inputs, Cut removes the union of tools and Intersect retains the
part common to the target and that union. Every solid participates.
Reject empty results and cuts removing no material. Unify same-domain
faces for Combine and collect history after unification.

Sort the tools by Body ID for evaluation. Preserve their stored order
for editing. Version 1 of `eval.combine.named` covers kernel identity,
tolerance, operation, predecessor ID and key, then each tool ID, shown
feature ID and key. Wrap with the usual feature naming key. Visibility
does not affect geometry. Existing Boolean callers retain their keys,
seams and archives.

Extend name resolution into the shown prefixes of the tool histories
recursively. Apply [ADR 0007](0007-generative-topological-naming.md)
to all input histories. A surviving face retains its producer. A merged
plane derives from the set of contributing names and its Combine.
For four overlapping blocks the two end faces have the same producers
as in three successive operations. The four merged sides encode the
different histories. One operation also avoids building two intermediate
results.

### Visibility

Derive consumed Bodies from unsuppressed Combine features in the shown
prefix of each history. Any active use with `keep_tools` false hides
the independent tool instance. This rule also applies within a consumed
Body. Undo, suppression and rollback need no extra visibility writes.

Keep the original objects, feature results and their names available to
consumers. Expose only visible Body shapes to scene, export and measurement
readers. Apply the same selection to Body inventories, including STL and
inspect. A future native STEP writer can use that selection. There is no
separate visibility state in a session.

## Consequences

The [Combine recipe](../combine-bodies.md) uses the existing atomic edit
request in the window and CLI. Editing a tool can change more than one
target. To keep the original tool visible, enable the option on all
consuming operations.

### Window route

A new Combine appends to the selected target. Editing an existing one
preserves its history and sends only changed tools, operation and keep
flag. Both paths use the same transaction and refusal as the CLI.

The tree links tools to all consuming operations in the displayed
histories. Edit Combine borrows the model at its predecessor for picking.
Rolling back that target alone releases a tool only if no other active
operation consumes it. The private evaluation also enables Keep tools
on any remaining consumers of the inputs. It hides every body built
from them, following a target that is itself a tool, because the last
one would cover the inputs. Editing an earlier feature on a
consumed body uses the same rule. The preview shows the changed feature
while picking still uses the original inputs. Apply always uses the
accepted document and excludes the temporary changes.
