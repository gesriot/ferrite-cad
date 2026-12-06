# Leave a form unfinished

## Switch tabs

You can leave an invalid number half typed in a form, click another tab, then come
back to finish it. The tab keeps the literal text, selections, pending edits and
draft Undo/Redo. Sketch mode also keeps its drawing and tools. Transient hover and snap indications
clear when you leave the picture. A switch does not
parse the fields or apply them. Forms belong to the tab that opened them, even when
two tabs hold copies of the same document.

The other tab appears only when its picture is ready. If the switch is cancelled
or the picture is refused, the original form stays where you left it. A restored
form is tied to the accepted snapshot on which you opened it. If that snapshot has
changed, its fields remain readable; close the stale form and reopen it to apply
changes to the current version.

Release a captured sketch handle or camera drag before changing tabs. An operation
in progress, a modal dialog, STL options or a pending export decision can also hold
a transition. A camera drag ends on release anywhere or on focus loss; leaving the
window alone does not end it. See [window navigation](window.md#viewing-a-document).

## Open, New and Recover

| Action while a tab has an idle draft | Where the draft goes |
| --- | --- |
| **Open…** or **Recover** | It stays with the current tab while loading. A successful new tab leaves it parked with the previous tab. A refusal, cancelled chooser or late load preserves it. An already-open file selects its own tab. |
| **New…** | The window sets the tab's draft aside before showing the new-document form. Cancelling New brings it back. Successful creation leaves the original tab with its draft. A refused creation keeps the inputs for correction. |
| Save, export or crash recovery | These use only the accepted version. Unsubmitted text and a sketch awaiting Finish have no file representation and do not survive a restart. |

New belongs to the window. While it is open, tab changes and Recover wait. An idle
New form and an active creation worker have different exit rules.

## Open a file while New is open

**Open…** can still choose a file while New is open or creating a document. Cancelling
the system chooser leaves New alone. Choosing a file brings up **New is not finished**.
It names the file and what would be lost. **Back to New** withdraws the question and
keeps the inputs. **Discard New and open** checks whether opening can proceed, gives
up New and then opens the chosen file. A later failure to load that file does not
restore a New draft you explicitly discarded. If creation succeeds before you answer,
the created document stays in its own tab and the pending open proceeds normally.
An obsolete creation reply cannot replace a later document.

## Close a tab

An idle form is unfinished work even on a clean document. The window shows the tab in
question before asking. **This tab has an unfinished form** offers **Back to form**
or **Discard form and continue Close**. The first keeps the tab and its draft.
The second permits continuing with this close attempt. The entered fields stay
held until the tab actually closes.

If the accepted model is dirty, the next question is about **that model**. On macOS,
choose **Save**, **Discard** or **Cancel**. Elsewhere the native dialog explains
that Yes saves and No discards. Save on Untitled asks for a new path. Cancel, a
cancelled Save As, an external change or a refused close returns the original form
and its draft. After a successful close only that tab's form and session are released.

## Quit

Closing the window or quitting from the system starts one pass. It visits the shown
tab first and then follows tab order, showing each tab that needs an answer. For an
unfinished form, **Back to form** stops the whole Quit. **Discard form and continue
Quit** permits continuing to the separate unsaved-model question. Clean tabs with a
draft still need the form decision.

Earlier answers do not discard drafts or crash copies until the whole Quit succeeds.
If a later tab cannot be shown or saved, or you press Cancel, every held form comes
back to its own tab. Saves already published stay saved. Successful Quit writes
the [last window's saved paths](document-tabs.md#reopen-saved-files) and retires
the recovery records. A crash never supplies this consent.

## Quit with New open

Quit asks about an idle New form first. **Back to New** cancels the entire pass.
**Discard New and continue Quit** lets the pass visit the tabs. Answering that
question creates no document. If a later step is cancelled or refused, New and all
tab drafts return. New reappears above the tab then on screen. That tab’s own form
is set aside while New is shown; the other tabs retain theirs. A running
creation or held gesture must finish or be cancelled before Quit can proceed.

[Document sessions](decisions/0005-document-session.md) defines the order of these
decisions and who owns unfinished work. [Sketch mode](sketch-mode.md#finish-cancel-and-undo)
describes the boundary between a sketch draft and an accepted version.
