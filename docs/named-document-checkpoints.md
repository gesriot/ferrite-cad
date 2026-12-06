# Keep named versions of a model

## Keep a checkpoint

Expand **Checkpoints** in the Actions panel. Each row shows a name and its UTC
creation time. The marker *on screen* identifies a checkpoint holding the current
model. Enter a name and choose **Create checkpoint**. It keeps the accepted
model, including an unsaved or empty document. Creating a checkpoint leaves
the picture in place and adds one Undo step. **Save** writes the changed list
into the document. Checkpoints then travel with the file.

Names are trimmed and must contain 1–80 characters without control characters.
Two checkpoints can have the same name. Their UUIDs distinguish them. A
document can hold 32 checkpoints and 16 MiB of checkpoint images in total.
If either limit would be exceeded, delete an unwanted checkpoint first.
An open form, a foreground operation or an unreadable list disables the relevant
controls and shows why.

## Restore or delete

Choose **Restore** beside a checkpoint to make its model current. The window
first prepares its picture. On success the working model changes in one step.
The current list of checkpoints stays exactly as it was, even if you added or
deleted entries since making the checkpoint. Restoring the model already shown
makes no step. **Undo** returns to the previous model. **Redo** reapplies the restore.

**Delete…** asks for confirmation using the checkpoint's name and time. Deleting
a checkpoint leaves the displayed model alone. Undo restores the entry. Save
makes the deletion part of the file. None of these operations applies an open
form, opens another tab or writes the document before Save.

Each image holds the accepted document with its identities, references and
imported source bytes. Its own checkpoint list is empty, so images never nest.
A restore or extraction verifies the image length, hash, document identity and
recorded model. A damaged image refuses that operation. If the catalogue itself
cannot be read, its controls explain the problem and the model can still open.
Crash copies include the current list as part of the accepted document.

## Checkpoints on the command line

```text
ferritecad list-checkpoints SOURCE [--json]
ferritecad create-checkpoint SOURCE --name NAME --expect-version V --output COPY [--json]
ferritecad delete-checkpoint SOURCE --checkpoint UUID --expect-version V --output COPY [--json]
ferritecad extract-checkpoint SOURCE --checkpoint UUID --output MODEL [--expect-version V] [--json]
```

Use the complete content version from `list-checkpoints` or `inspect --json`.
Create and delete write a new document with the changed list. Extract writes
just the chosen model with an empty list. Each command keeps the source intact,
refuses an occupied output and needs no geometry kernel. For example, in a fresh directory:

```sh
ferritecad create plate.fcad --sample --size 80 40 12
V=$(ferritecad list-checkpoints plate.fcad --json | jq -r .result.content_version)
ferritecad create-checkpoint plate.fcad --name "12 mm" --expect-version "$V" -o with-a.fcad --json
A=$(ferritecad list-checkpoints with-a.fcad --json | jq -r '.result.checkpoints[0].checkpoint_id')
ferritecad extract-checkpoint with-a.fcad --checkpoint "$A" -o a.fcad
W=$(ferritecad list-checkpoints with-a.fcad --json | jq -r .result.content_version)
ferritecad delete-checkpoint with-a.fcad --checkpoint "$A" --expect-version "$W" -o without.fcad
```

In JSON, the listing gives the document ID, content version and checkpoint rows with
`checkpoint_id`, `name`, `created_at`, `bytes` and `holds_current_model`. Commands
that publish a file return the destination, its document ID and content version,
and the chosen checkpoint’s ID, name, time and size.

[Named checkpoints](decisions/0005-document-session.md#30n-named-checkpoints-inside-the-document)
explains why the list belongs to the working document. [Crash recovery](document-crash-recovery.md#recover-a-document)
keeps the latest unsaved version independently.
