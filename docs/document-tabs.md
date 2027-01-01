# Work with several documents

## Switching and closing

The tab strip shows the open documents in order. An asterisk marks unsaved work and
the selected tab owns the picture. Each tab has its own accepted model, evaluator,
Undo/Redo, saved path, checkpoints, camera, tree selection and unfinished form.
Two copies of a file can have the same document UUID and name and still have
independent histories.

**Open…**, successful creation and **Recover** add a tab after the one shown. Opening
the same file through another spelling, symbolic link or hard link selects the tab
that already owns it. A window holds eight documents. At the limit you can still show
an existing tab. Close one to open a different file. Save As refuses a destination
owned by another tab.

Click a tab to show its current version. The previous tab stays on screen until the
target's picture can be shown. Cancel, an obsolete answer or a refused picture keeps
both tabs and their drafts. The returning tab uses its camera in the current viewport;
geometry selection and visibility reset. Model-tree selection and expansion are separate
and follow the tab. Hidden tabs do not rebuild in the background. Only the shown tab
uses the viewport.

Choose **×** on a clean tab without a form to close it. A hidden tab needing a
decision is shown first. Closing the displayed tab shows a neighbour if one remains;
closing the last leaves an empty window. [Unfinished work](unfinished-work.md#close-a-tab)
describes the separate questions about form input and saving. Each tab releases its
own private versions and recovery record on close.

Closing the whole window gives you [one review](unfinished-work.md#quit).
Hidden tabs save in place without changing the picture or the selected tab.
If a save fails, the remaining documents stay open and unsaved. Cancelling
the review preserves tab order, each tab’s draft and any open New form.

## Reopen saved files

After an orderly Quit, the next launch offers **Reopen saved files**. It lists saved
paths in tab order and marks the file that was on screen, if it had a name. Choose
**Not now** to dismiss the offer for this launch. The separate [crash recovery
offer](document-crash-recovery.md#recover-a-document) can still be used.

Reopening reads each file as it exists **on disk now**. A named tab discarded at Quit
reopens at its saved model. A tab first saved during Quit is listed under that path;
a never-saved tab is omitted. The list contains paths and a shown index. It stores
no models, cameras, drafts or Undo history.

Files open one at a time. A tab already open counts as a success. An unreadable or
missing file, a refused picture or the tab limit is reported beside that file and
the queue continues. Cancel stops the remaining opens; successful ones stay.
When the queue finishes, the old shown file is selected if available, otherwise
the first listed file that is open. If none opened, the displayed tab stays.
A later attempt skips files already open.

## Where the list is kept

The viewer writes `last-window` only when Quit reaches its final decision. The
folder is `~/Library/Application Support/FerriteCAD/Tabs` on macOS,
`%LOCALAPPDATA%\FerriteCAD\Tabs` on Windows, or `$XDG_STATE_HOME/ferritecad/tabs`
on Linux (default `~/.local/state/ferritecad/tabs`). Set `FERRITECAD_TABS_DIR`
to choose another folder. Reading the offer creates nothing.

A complete list replaces the previous list by rename. An interrupted or cancelled
Quit preserves the previous one. When two processes quit, the last publication
wins. Paths retain their native bytes or UTF-16 units. Damaged, oversized,
foreign-version or symlinked descriptors are reported and left alone. If the list
cannot be published, Quit stops once. Quit again to retry and allow the window to
close even if the retry fails. If no state folder can be determined at startup,
reopening is unavailable and Quit remains available.

See [document sessions and saved tabs](decisions/0005-document-session.md#30r-reopen-the-saved-files-of-the-last-window)
for the choice of a saved-path list and [live tab evaluation](decisions/0010-live-evaluated-model.md)
for ownership of the current model.
