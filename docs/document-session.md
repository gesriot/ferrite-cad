# Work with a document

## Open or create

Choose **Open…** to work on an existing `.fcad`. The tab and the window title show its
file name. To start a model, choose **New…**, select **Empty document** or
**Sample plate (a template with a fixed shape)**, then choose **Create document**. A new tab appears
only after its model can be shown. It starts with a numbered name such as
*Untitled 1* and an asterisk. Its first save asks for a destination. The
sample takes width, depth and height in millimetres. Empty starts without
the sample geometry.

A new or opened tab does not replace the document you were working on. Opening a second
file, cancelling a file chooser or failing to load a candidate leaves the first model
intact. See [document tabs](document-tabs.md#switching-and-closing) for duplicate paths
and [unfinished work](unfinished-work.md#open-new-and-recover) for open forms.
A structurally readable model can open with failed features so you can repair it.
Inspect their notes in the [model tree](window.md#model-tree).

## Apply and undo

Use a modelling form to change the working document. **Apply**, or **Finish** in sketch
mode, submits the form's edit. The tab's evaluator builds the candidate and prepares
its picture. An edit introducing a new failure is refused with the affected objects and
reasons. A cancelled operation, a late worker reply or a picture the device cannot
accept leaves the current model, picture and history together. Successful publication
advances the accepted model and its picture together. The file on disk changes on Save.

**Undo** and **Redo** visit accepted versions in this tab. Use Cmd+Z and Cmd+Shift+Z on
macOS, Ctrl+Z and Ctrl+Shift+Z or Ctrl+Y elsewhere. A focused text field or an active
sketch draft can own Undo. A new accepted step after Undo removes the redo branch.
Submitting the same model adds no step and preserves Redo. The session keeps up to 64
versions and 512 MiB of private history, retaining the current version even when a
single version exceeds the byte budget. Older versions are pruned first. A reader or
export already holding a snapshot can finish with it.

The asterisk compares the working model with the last saved model, ignoring only its
modification timestamp. Undo back to that model clears the asterisk. The first save of
an untitled document establishes the comparison. Use [named checkpoints](named-document-checkpoints.md#keep-a-checkpoint)
to keep a version for another day; session Undo history lasts for this opening.

## Save and Save As

| Action | Destination | What happens |
| --- | --- | --- |
| **Save** (Cmd/Ctrl+S) | Named file | Replaces the opened or last saved file if its complete content version still matches. |
| **Save** on Untitled | A new path you choose | Publishes the accepted version, gives this tab its name, and retains its history and object identities. |
| **Save As…** (Cmd/Ctrl+Shift+S) | A path you choose | Replaces an existing file only after you confirm it in the system dialog. After success, future saves use the new path. |

The session works in a private folder. Choose a destination of your own: outputs
inside the private folder would disappear when the tab closes. Save As also refuses
a path belonging to another open tab, and an occupied path that you typed. If the original file was changed elsewhere,
removed or made read-only, Save explains the refusal. On Unix, Save also refuses to
replace a file with other hard links. Save As lets you keep your working model under
another name. Saving through a symbolic link
checks and replaces its resolved target. Cancelling the chooser or failing before
publication leaves the working version, history and saved path as they were.

Save checks the disk version again before replacing the file. Cooperating saves use an
advisory lock where supported. An outside writer that ignores it can still write between
the final check and rename. Once a file is published a late cancellation leaves it saved.
For what closing a dirty document asks, see [close a tab](unfinished-work.md#close-a-tab).

## Export or edit a copy

STEP, STL and FBX use the accepted working snapshot, including unsaved edits.
Camera position, visibility and unfinished form fields do not change the output.
[STEP](import-export.md#export-step) writes shown Bodies and imported assemblies as
exact geometry. FBX includes definitions and placements. In **File** → **Export STL…**,
select one or more native Bodies. For several Bodies, choose separate files
or a single combined mesh.
STL reports the Body, triangle count and byte size. Its default deflections are
0.01 mm and 0.5 radians. FBX reports nodes, geometries, materials and bytes. If
a definition has no exportable geometry, the FBX report identifies the omitted
definition, its source and the affected placements.
An existing destination prompts **Replace existing file?**. The open document and its
aliases cannot be export destinations. A refusal or cancellation before publication
leaves existing output intact. To keep an edited copy, choose **Apply** in the
form, then **Save As…** and enter a fresh path. The original file stays unchanged.
Use CLI `edit` to write a separate file without changing the active tab.

On the command line, `ferritecad create` writes a new document to a fresh path. Use `ferritecad create plate.fcad --sample --size 60 40 10`
for the sample plate. A failed creation leaves no partial destination.
`ferritecad edit SOURCE --expect-version VERSION --request REQUEST --output COPY`
writes an edited copy. `ferritecad export-stl` and `ferritecad export-fbx` read the
file named on the command line. Save first to export the window's current changes
from the CLI. See [edit transactions](edit-transactions.md#request-and-publication)
for a request example and [CLI exchange commands](cli.md#exchange) for export options.

[Document sessions](decisions/0005-document-session.md) defines Save and history.
[Live evaluation](decisions/0010-live-evaluated-model.md) explains how a tab reuses
accepted geometry and publishes a revision. If its evaluation thread stops, the
accepted document remains available to save; reopening starts a new evaluator.
