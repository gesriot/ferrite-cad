# Recover unsaved work

## Recover a document

At startup, **Recover unsaved work** lists the last published copies left by
windows that ended unexpectedly. Each recoverable entry shows the name and time
of its copy. **Recover** opens that model as a separate unsaved tab, with
`(recovered)` in its name. Check the model and use **Save As…** to keep it.
It retains its document and object identities but has no path back to the
original file. The original stays untouched.

**Later** hides the offer for this run. **Delete…** names the selected copy and
asks you to confirm its removal. Cancelling removes nothing. A failed recovery, an unavailable
tab slot or a refused picture leaves the record available. When a recovered tab
is accepted, it takes ownership of the existing record. Each tab has its own
record. A published Save or Undo back to the saved model clears its copy.
Closing a tab after a decision retires its record. **Discard all** retires the
records when the window accepts the decision. Cancelling Quit or failing to
save leaves recovery available for the documents that remain unsaved.

**Close without waiting** leaves the last published recovery copies in place.
On the next launch check which files finished saving before you recover a copy.
The separate [reopen offer](document-tabs.md#reopen-saved-files) reads saved
files from their paths.

## Publication and integrity

While a tab is dirty, a background worker writes its accepted snapshot after the
model and picture have become current. This includes an untitled empty document.
Form text, a sketch still being drawn and an unaccepted candidate are outside
the snapshot. The status distinguishes a copy being written, its confirmed UTC
time, and a writing failure. Save remains usable if recovery fails.

A record contains a lease, a manifest and the numbered document selected by the
manifest. Before publishing a new manifest the worker makes a SQLite backup,
syncs it, checks its identity and versions, and records its byte length and
BLAKE3 digest. A process interrupted during publication leaves the previous
complete copy or the newly published one. Partial or unselected files are not
offered as newer work. Changes accepted since that publication can be lost.
Survival of a power cut depends on the filesystem and device.

## Readers and owners

The recovery folder holds up to 32 records; a new record cannot evict someone
else's recoverable model. The viewer and CLI recognise their own record layout
and reject symlinked records. Each live owner holds an exclusive lease.
Inspection takes a shared lock only while verifying each copy. Multiple listings
can run together. Claiming or deleting a copy waits up to five seconds for
readers; a caller can cancel. An exclusive holder gives an `active` refusal
immediately. Readers still present at the deadline give `busy`.
Neither a timestamp nor a PID is proof that a copy can be claimed.

A claim rechecks the manifest, file length, digest, document identity and both
versions under the lock. An unknown manifest version, damage or a mismatch is
reported against that record. Other valid records can still be recovered.

| Platform | Default recovery folder |
| --- | --- |
| macOS | `~/Library/Application Support/FerriteCAD/Recovery` |
| Windows | `%LOCALAPPDATA%\FerriteCAD\Recovery` |
| Linux | `$XDG_STATE_HOME/ferritecad/recovery`, default `~/.local/state/ferritecad/recovery` |

## Inspect or extract on the command line

```text
ferritecad list-recovery [--recovery-dir DIR] [--json]
ferritecad extract-recovery RECORD --output PATH [--recovery-dir DIR] [--json]
```

List reads without changing records. It reports recoverable and refused entries
and counts active records. Extract writes one verified document to a fresh path
and releases its claim; the record stays. An existing destination or one inside
the recovery folder is refused. Neither command requires a geometry kernel.
`FERRITECAD_RECOVERY_DIR` overrides the default for both clients. The CLI option
takes precedence. JSON execution refusals are structured; a report lost after
publication leaves the output on disk. See the [CLI JSON contract](cli-json-v1.md)
for the envelope. A listed row has a record UUID and a state. A recoverable row
gives the name, time in Unix milliseconds, document ID, content version and bytes.
A refused row gives its reason and message. An extraction failure can report
`error.recovery_refusal`; exit 7 after publication means the report was lost.

See the [recovery decision](decisions/0005-document-session.md#30m-the-last-published-crash-copy-of-the-accepted-model).
