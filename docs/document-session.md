# §30A — a working document session: Apply, Undo/Redo, Save, Save As

The decision and its reasons are in
[ADR 5](decisions/0005-document-session.md); the record of what was run is in
[document-session-verification.md](document-session-verification.md). This page is
the contract: what a person sees, what the library guarantees, what is refused, and
what is deliberately not here.

## What a person can do

One route is complete end to end: the **Blind height of an Extrude**, on an ordinary
plate and on a plate under one §29A Chamfer with §29D constraints (the same plates
`edit-extrude` already accepts).

1. **Open** a `.fcad`. The title is the file's name followed by ` — FerriteCAD`.
2. Type a new height and press **Apply**. No file dialog appears. The window rebuilds
   the model with the existing copy operation, shows the new picture, and the title
   becomes `*name — FerriteCAD`. The panel says in words that the file on disk is
   unchanged until Save.
3. **Undo** (`Cmd/Ctrl+Z`) and **Redo** (`Cmd+Shift+Z`, `Ctrl+Shift+Z` or `Ctrl+Y`
   off macOS) move through the accepted versions. Returning to the saved version
   removes the marker; moving away restores it. A focused text field keeps its own
   Undo.
4. **Save** (`Cmd/Ctrl+S`) writes the accepted model to the file it was opened from.
   **Save As** (`Cmd/Ctrl+Shift+S`, toolbar *Save As…*) writes it to a new path,
   refuses an occupied one, and from then on names that path.
5. **Open**, **New** and **closing the window** with unsaved changes ask *Save /
   Discard / Cancel*. Cancel, a closed dialog, and a Save that fails or is cancelled
   all keep the document as it was.
6. **Export STL/FBX** always writes the accepted working model, saved or not, never
   a stale read of the file on disk, and still refuses to write over the document the
   user has open.
7. While the document has unsaved changes the remaining copy workflows (Cut copy, Fillet copy, Chamfer copy, Chamfer distance copy
   and the *copy* workflow of the height form; since §30L creating a new document, Revolve included, is guarded by the unsaved-changes question instead) are
   shown disabled with the reason in words. They read a file and write a new file,
   so using them on an unsaved document would silently discard the change. When the
   document is clean they work exactly as before.

The title shows the logical name and the marker and nothing else. The private files
of the session are never named in the title, a dialog, a status line or a log.

## Model commands

Select a Model row to edit, delete or suppress that stored object. The buttons below
it, its context menu, the context menu of a picked 3D entity and keyboard shortcuts
use one command catalogue. Disabled commands explain their reason. An open form,
pending operation, New, dialog, gesture, tab closure or deletion confirmation must
finish before another model command can start. The Parameters form permits Delete
and Delete with dependents on a parameter row through every catalogue surface,
while retaining the operation and confirmation guards. Existing editor forms keep their
supported inputs and apply through the same session as before.

| Command | Availability and result |
| --- | --- |
| Edit… | The selected object has a supported editor and editable stored inputs. |
| Delete | Removes that object; retained dependents cause a full transaction refusal. |
| Delete with dependents… | Lists every object to remove by name and kind before confirmation. |
| Suppress | An unsuppressed feature belonging to a Body history. |
| Unsuppress | A suppressed feature belonging to a Body history. |
| Roll back to here | A history feature before the tip and different from the shown feature; stores the Body marker. |
| Roll to end | A rolled-back Body or any of its history features; clears the marker. |

Delete also uses Delete and Backspace when a text field does not own keyboard input.
The menu of a picked 3D entity closes on a command, a click elsewhere or Escape.
Confirming a dependent deletion sends one batch and creates one Undo step. Cancel
sends nothing. Suppression uses the same transactional `SetSuppressed` operation as
the CLI; it does not suppress dependents. A refusal preserves the accepted file,
version and scene, and the status shows the full reason. Successful changes become
dirty and support Undo, Redo and Save after their new picture has been accepted.

`Document::dependent_closure` supplies the deterministic deletion list. It follows
profile, plane, support and parameter dependencies, saved entity-reference producers,
and presentation children. History predecessor and Body-tip links are spliced instead
of followed. Removing a root includes its entire successor chain and leaves its Body
empty; removing a Body includes its complete history.

Picking a face, edge or vertex with one meaning selects its original producer in
Model and expands the ancestor rows. Missing or multiple meanings leave Model
selection unchanged and explain why. Imported STEP entities select their import
object. A 3D context menu offers the same row commands; selecting a tree row does
not highlight its geometry in reverse.

A failed sketch's note and Sketch solves panel name conflicting constraints by
rule, curves and UUID, using the facts already produced by evaluation. The document
still opens, and dependent features retain their not-built status. On a built datum plane,
**Edit sketch…** opens the stored drawing so its constraints can be repaired. Rollback and
insertion use [ADR 0012](decisions/0012-history-rollback.md). Moving the marker
retains the full evaluated history and changes the shown result. Cut, Fillet,
Chamfer and KeepSolids insert after the marker, advancing it. The two rollback
commands have no shortcuts and retain the catalogue's form and operation guards.

## Parameters

Open **Parameters…** in Actions, including in an empty document, or **Edit…** on a
parameter row. The table reads the accepted document on every frame: name, expression,
value and consumer count. Names sort bytewise. Lengths display millimetres, angles
degrees and scalars no unit. A parameter that the accepted rebuild did not build shows
the Model tree's status sentence in place of its value. Consumers come from saved
parameter dependencies and name their object, kind and slot.

The table and Model share one selection. Selecting a parameter shows its consumers,
its name and expression fields and the catalogue's two deletion commands. Selecting
another object shows **Values** instead: its stored expression slots, with the same
status sentence in place of their numbers when that object was not built. Changing the
selection discards the previous selection's unsubmitted fields; the Add fields remain
independent.

Add, Rename, Apply parameter and Apply value each send one existing edit through the
session owner. The library validates names, syntax, dimensions and dependencies. A
refusal leaves the accepted version and picture unchanged and shows the complete
reason at the field and in the status, retaining the submitted text. Deletion refusals
use the ordinary status route. Delete with dependents uses the same confirmation as
Model; Cancel sends nothing and preserves the form, while Delete creates one Undo step.

An accepted version of the same document keeps Parameters open. Only the submitted
field is refreshed from that version; other unsubmitted fields survive while their
object or slot exists. A successful Add clears its input fields. Close discards the
form's unsubmitted text. Undo, Redo and checkpoints wait for the form to close. Tab
closure and Quit ask the ordinary unfinished-form question; tab switching and New park
and restore the draft under the existing stale-version rule. Another document ends it.

## What the library owns

`ferritecad_jobs::DocumentSession` (`crates/ferritecad-jobs/src/session.rs`, save in
`save.rs`) is the only owner of the logical path, the saved checkpoint, the accepted
history and the private directory. The window is a client; it keeps a picture and
the typed draft, never a second copy of those facts.

* **History.** Accepted versions are immutable files in a private `0700` directory
  under the system temporary directory. Bounded at 64 versions and 512 MiB, oldest
  first; the current version is never dropped; a reader holding a version keeps it.
  Removed when the last holder lets go.
* **A step** is two-phase: `begin_step` hands a worker a ticket, `commit_step`
  makes the produced version current only if the session has not moved
  (`STALE_STEP` otherwise). The window commits at the moment the picture has been
  prepared, in one statement with the scene replacement.
* **Dirty** is the comparison `model_version(current) ≠ model_version(saved)`.
  `Document::model_version` is the logical content with only `meta.modified_at` set
  aside; `content_version` is unchanged and is what Save's disk guard uses.
* **Apply** runs the shared copy transaction against a private version. The tab's evaluation
  thread prepares the candidate and its scene. The window accepts the version after GPU upload.
  [ADR 0010](decisions/0010-live-evaluated-model.md) describes incremental evaluation.
* **Save** replaces the logical path only if it still holds the version the session
  last read or wrote. A typed `SaveFailure` says why not:
  `Conflict(Modified | Replaced | Missing)`, `Busy`, `Occupied` (Save As),
  `Unwritable` (read-only, or other hard links), `Cancelled`, `Failed`. The checkpoint
  moves only on `Saved`. Symlinks are saved through. Publication is a rename
  (`Existing::Replace`) or a no-clobber hard link (Save As, `Existing::Keep`).
  Cancellation is honoured until the rename; after it the save is a success and says
  so.
* **Exit codes.** The CLI's contract is unchanged: `edit-extrude` and every other
  command keep their arguments, output, refusals and exit status (7 still means the
  report was lost, never "retry"). A saved window document and the peer CLI result
  are the same model: every SQL cell equal except `meta.modified_at`.

## Honest limits

* An external writer that ignores the sidecar advisory lock can change the file in
  the interval between Save's last compare and the rename. Cooperating
  FerriteCAD savers are serialised and the second gets `Busy`/`Conflict`. The window
  is tested (`a_writer_that_ignores_the_lock_can_win_the_instant_before_the_rename`)
  and is not claimed closed.
* A crashed process leaves its private directory in the system temporary directory;
  nothing recovers it. No autosave, no persistent revisions, no tabs.
* On macOS, AppKit Quit (including `Cmd+Q` and the Quit menu) queues the same
  Save/Discard/Cancel decision as closing the window. The native callback declines
  immediate termination; the event loop owns the guarded exit and worker cleanup.
  It adds only the previously absent delegate decision method and refuses startup
  if a future winit already supplies one, rather than overriding it.
* Saved vertices (§30B), constraints (§30C), Circle/annulus geometry (§30D) and
  partial Revolve angle (§30E) also Apply through this session. Other editors join later.
* This does not complete Milestone 5C or the general beta.

## Checks

Headless state-machine and Save/race tests run on every OS in `ci.yml` (step *Open,
edit, Undo, Redo and Save one document without native geometry*). The window's
workers against the peer CLI, with Open CASCADE and PlaneGCS, run in
`runtime-layout.yml` (*Edit, Undo, Redo, export and Save one open document through
the native window state*), and the Open CASCADE-without-solver refusal runs in the
no-solver step of the same workflow.

## Review fixes (PR #81)

* **Save lock.** The sidecar is named after the *resolved* file, so every name
  that reaches it (a symlink, a second window) meets one lock. It is created
  exclusively and starts with `FERRITECAD-SAVE-LOCK 1`; a file of that name that
  does not (user data, an empty file, a link) is never written, locked for good,
  followed or removed, and Save is refused (`Failed`, "Move it away, or use Save
  As"). A header-bearing sidecar left by a dead saver is taken over. The name is
  removed only while it still names the very file held. The read-only, link-count
  and resolution checks are repeated under the lock (after the copy), so a file
  made read-only, hard-linked or re-pointed in between is refused. A writer that
  ignores the lock, or one that swaps the file after the last check and before
  the rename, can still win; that stays documented, not closed.
* **Cancel.** A picture built before Cancel is not accepted, for Apply, Undo and
  Redo alike.
* **Working folder.** Old editors are handed the accepted snapshot as input but the
  user's folder and file name for dialogs and form text. Any destination inside
  the session's private folder (Save As, exports, New, every copy editor) is
  refused before anything is written: that folder is deleted with the session.
* **Overlap.** Quit/Open/New with unsaved changes wait while an Open, New or
  export is in flight (the user can cancel it) instead of starting a Save beside
  it. An operation that belonged to a replaced document is cancelled when the
  next one is adopted, and its answer never moves the new document's checkpoint.
* **Exports.** An export (and a waiting replace-question) holds the working
  snapshot alive until it is done; nothing blocks the window to wait for it.
* **Height form.** The open form no longer switches off its own *Save new file…*
  on a clean document; the reason shown is "unsaved changes" only when that is
  the reason.
* **macOS review.** The AppKit `Cmd+Q` hook is included; the real-window result is
  recorded in the verification document.
* **Next (§30B).** The vertices of a saved Line Sketch are applied inside the open document: [sketch mode](sketch-mode.md).
* **Next (§30C).** The existing constraints of a saved Sketch are applied inside the open document: [Viewport sketch constraints](sketch-constraints.md#rules-and-cli-fields).
* **Next (§30D).** The geometry of a saved Circle or annulus is applied inside the open document: [sketch mode](sketch-mode.md).

* **Next (§30E).** The angle of a saved partial Revolve is applied inside the open document: [contract](extrude-and-revolve.md#revolve).

§30F now applies parameters of an existing supported circular Cut through this
same session. Add Cut remains copy-only; existing-Cut copy still requires a clean
document. See [Cut session contract](extrude-and-revolve.md#operation-and-body).

§30G applies an existing Fillet radius through this session, including while dirty.
Add Fillet and radius copy remain clean-only. See [Fillet session contract](fillets-and-chamfers.md).

§30H applies an existing Chamfer distance through this session, including while dirty.
Add Chamfer and distance copy remain clean-only. See [Chamfer session contract](fillets-and-chamfers.md).

§30I adds a new circular Cut through this same session, including while dirty
(**Add cut**). Save cut copy, Add Fillet, Add Chamfer and the other copies remain
clean-only. See [Add Cut session contract](extrude-and-revolve.md#operation-and-body).

§30L: a new document is an untitled session before it is a file: New and the
drawing forms create without a dialog, the first Save asks where, and Open, Quit and
another creation are guarded at the moment of replacement. See
[unnamed document contract](unnamed-document-session.md).

§30M: while the session is dirty its current accepted version is also kept, by one
recorder worker, as the last published crash copy in a per-user recovery folder; the
next start offers it, and a recovered copy is a new untitled session. See
[crash recovery contract](document-crash-recovery.md).

§30N: named checkpoints of the model are kept inside the document; Create and Delete are
session steps that keep the picture, Restore is one model step with its picture, and all
three reach the file only through Save. See [checkpoints contract](named-document-checkpoints.md).

§30O: several documents in tabs of one window, each tab one session with its own path,
history, checkpoints, Save and crash copy. Open, New and Recover add a tab and ask
nothing; closing a tab and Quit ask about each unsaved tab. One picture at a time. See
[tabs contract](document-tabs.md).

§30J adds a new Fillet through this same session, including while dirty (**Add
fillet**). Save fillet copy, Add Chamfer and the other copies remain clean-only. See
[Add Fillet session contract](fillets-and-chamfers.md).

§30K adds the plate's one Chamfer through this same session, including while dirty
(**Add chamfer**), on a free or closure-only plate only. Save chamfer copy and the
other copies remain clean-only. See [Add Chamfer session contract](fillets-and-chamfers.md).

## Exporting the accepted model

The window's STL and FBX exports hold the accepted working version, including
unsaved edits. An unsuccessful or cancelled Open never replaces that source.
Camera, selection and visibility do not change export contents or get changed by
export. The result matches the CLI exporting the same accepted document version;
it is not a screenshot or a fresh read of an externally changed logical file.

FBX exports every definition and placement. STL exports one native Body, selected
by UUID when more than one exists; its default deflections are 0.01 mm and 0.5
radians. Duplicate or absent names do not prevent explicit UUID selection.
Imported-only documents have no native Body to select, and one STL does not
combine several Bodies or selected faces.

An occupied destination prompts `Replace existing file?`; Cancel leaves it
unchanged. The source document and its aliases are never valid destinations.
The worker has its own kernel session. Cancel export, leaving its document, or
closing the window requests cancellation; closing waits for workers. Cancellation
observed before publication leaves the destination untouched. Once publication
succeeds, a late cancellation does not remove the file.

The Export section reports its outcome separately from Open. STL reports the
Body, triangles and bytes. FBX reports bytes, nodes, geometries and materials;
`Exported with missing geometry` lists every omitted definition, source, stored
finding, refusal and affected placement while retaining the published file.
