<!-- SPDX-License-Identifier: MIT -->
# 35. Preview a pending edit in the active tab

**Status** accepted. Supersedes the preview decision in [ADR 15](0015-sweep-commands.md).

## Decision

Use the form's ordinary edit changes and expected version, including the
same object identities, for preview and Apply. After 200 ms of stable input,
let the tab's evaluation thread prepare one private candidate. This keeps
the [window and CLI contract](0021-window-and-cli-parity.md) and avoids a
second implementation of a feature.

Keep the accepted scene, history, save source and recovery record intact.
Draw the candidate separately, mark the form and suspend viewport picking
while it is shown. Turn off Preview to pick from the accepted model.
Keep only the last uploaded picture while a new valid request waits or
runs. Label it **Calculating preview…** and discard the old evaluator
candidate immediately. Invalid input, evaluation failure or upload failure
restores the accepted scene. A refused edit shares the Apply message and
its expandable details.

Replace a request by cancelling its token and queuing discard before
the next edit. Check both tab and generation before uploading a reply.
Cancel, changing tabs and competing document operations release the trial.
Apply alone may promote a ready, identical request through the normal
publication checks. Otherwise it starts a fresh edit.

## Consequences

One additional scene can be resident. A long kernel call may delay the
next result until a cancellation point. Typing and cancelling do not wait
for that call or for destruction of the rejected revision.
