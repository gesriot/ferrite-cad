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

## Results on Apple M4, 16 GiB, macOS 27.2.1

| Case | Iterations | Peak footprint (MiB) | Second-half slope (MiB/iteration) |
| --- | ---: | ---: | ---: |
| step (before fix) | 50 | 1555.95 | +18.28984 |
| open-close | 200 | 153.41 | +0.00371 |
| tabs | 200 | 157.53 | +0.00076 |
| history | 200 | 271.09 | -0.03140 |
| step | 50 | 655.95 | +0.66190 |
| viewport | 200 | 202.67 | -0.12047 |
| sketch | 200 | 150.28 | +0.00076 |
| exports | 200 | 140.13 | +0.00062 |
| corpus | 200 | 515.56 | -0.00854 |

Peak is the largest in-process sample. Before the fix the watchdog sampled 1470.58 MiB
and exited normally. The in-process peak between its samples exceeded 1536 MiB.
All corrected cases returned to the empty window baseline. A short case can finish between
two watchdog samples. History retained 64 private versions and completed 63 Undo and 63 Redo.
The corrected STEP series still exceeded the footprint growth threshold. The other seven
offscreen scenarios met the plateau criteria.


## STEP reader lifetime

A repeated complex assembly import retained temporary XDE documents after the tab closed.
The bridge called `TDocStd_Application::NewDocument` on each sizing and filling pass.
An open document retains its application, whose directory in turn retains the document.
The bridge now closes that document after reading it, including STEP refusals. Import
results retain their session-owned shapes. In a headless probe, three size/fill pairs left
six XDE documents before the fix and zero afterwards. The native regression checks the
application directory after both calls on valid and rejected input.

In a separate run paused after each of imports 26–50, the live malloc heap occupied
7.19–7.26 MiB. Empty large malloc regions accounted for about 307 MiB of dirty or
swapped pages. Four heap inspections after completed imports found zero leaks and zero
XDE documents. In a control that uploaded and released one assembly snapshot 200 times, the
Metal graphics charge fell from 170.91 to 12.58 MiB within 1.5 seconds of idling.
The total footprint fell by the same 158.33 MiB, with no change in live heap size.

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
