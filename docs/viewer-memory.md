# Viewer memory stress measurements

## Run the measurements on Apple Silicon

Install the pinned static Open CASCADE and PlaneGCS in the usual vendor directories.
In a fresh directory per run, measure any subset of the cases below. The script builds the
ignored release test with process-wide counters and runs each case on Metal under the
1536 MiB watchdog. Start at memory pressure 1 and close other viewer processes first.

```sh
tools/measure-viewer-memory.sh /private/tmp/viewer-measure-1 \
  open-close tabs history step viewport sketch exports corpus
```

Each process keeps one device and one egui renderer. The window owners publish real scenes
and upload keyed meshes and drawings. The model pass precedes tessellation and the shared
egui upload, render, submit and free sequence. An autorelease pool drains after each
iteration, as it would in the native event loop. Each sample follows GPU completion.

Read `CASE.jsonl` for the process footprint in bytes, OCCT shape records, egui textures,
renderer-owned buffers and textures, document sessions and their private file counts and
bytes. The empty and closed samples include the offscreen target and the font atlas.
`CASE-guard.jsonl` samples the running process independently, including transient peaks.
Use least squares on the second half of the iteration samples, excluding setup, close and
the separate Undo and Redo phases. Growth means a slope above 0.05 MiB/iteration or an
owner count that fails to return to the empty baseline. A watchdog abort is a partial run.
Run `python3 tools/summarize-viewer-memory.py /private/tmp/viewer-measure-1/step.jsonl`
for a machine-readable summary, including the separate Undo and Redo counts.

## STEP reader lifetime

A repeated complex assembly import retained temporary XDE documents after the tab closed.
The bridge called `TDocStd_Application::NewDocument` on each sizing and filling pass.
An open document retains its application, whose directory in turn retains the document.
The bridge now closes that document after reading it, including STEP refusals. Import
results retain their session-owned shapes. In a headless probe, three size/fill pairs left six XDE documents before closing was added
and zero afterwards. The headless native test inspects the actual
application directory after the size and fill calls on both valid and rejected input.

## Reproduce native window and dialog checks

Build the ordinary release viewer with the native paths above, source
`tools/occt/test-env.sh` and run `cargo build --release -p ferritecad-app --all-features`.
Start each case separately, with a fresh log path:

```sh
python3 tools/watch-viewer-memory.py --log /private/tmp/native-case.jsonl \
  --limit-mib 1536 --seconds 3600 -- /bin/bash -c \
  'source tools/occt/test-env.sh && exec target/release/ferritecad-viewer'
```

Use the PID in `native-case.pid`. Before the first interaction and after the last, while
the window is still open, capture `vmmap --summary PID`, `heap PID` and `leaks PID` to
separate files. Note the iteration and time, then quit normally. For allocation stacks,
repeat with `MallocStackLogging=1` on the viewer and run `malloc_history PID ADDRESS`.

- **Native viewport.** Open a plate, resize the actual window back and forth, zoom, pan,
  orbit and hover over a face. Repeat 200 times over several minutes.
- **Cancel.** At a fixed window size, click **Open…**, verify the system panel appeared
  and press Escape. Verify that it closed and that the active tab stayed the same.
  Repeat 200 times.
- **Open and close.** Click **Open…**, use Cmd+Shift+G to enter the absolute path to a plate,
  press Return to confirm the path and open the file. Verify its tab appeared, then click
  the close button on that tab. Verify the empty window. Repeat 100 times.

System Events denied access to the live window on the measurement machine (error -1719).
The three native interaction series remain open. The September memory incident has no
recorded input or allocation trace that connects it to the STEP reader.
