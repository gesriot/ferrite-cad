# Viewer memory stress measurements

## Run the measurements on Apple Silicon

Install pinned static OCCT and PlaneGCS in the vendor directories. Use a fresh output directory,
start at memory pressure 1 and close other viewers. Each case runs in release on Metal under the
1536 MiB watchdog.

```sh
tools/measure-viewer-memory.sh /private/tmp/viewer-measure-1 \
  open-close tabs history step viewport sketch exports corpus
```

Each process keeps one device and one egui renderer. The window owners publish real scenes
and upload keyed meshes and drawings. The model pass precedes tessellation and the shared
egui upload, render, submit and free sequence. An autorelease pool drains after each
iteration, as it would in the native event loop. Each sample follows GPU completion.

Each JSONL row includes physical footprint, Metal graphics (including compressed pages),
internal, compressed, reusable and nonvolatile purgeable bytes, and malloc statistics
summed over all zones. The driver also counts OCCT shapes, egui textures, renderer buffers
and textures, document sessions, private files and private bytes. The guard independently
samples footprint and system pressure. Summarize a case with:

```sh
python3 tools/summarize-viewer-memory.py /private/tmp/viewer-measure-1/step.jsonl
```

Fit ordinary least squares to the second half of the iterations, excluding setup, closure,
Undo and Redo. Growth means any owner count differs between empty and closed, live malloc
bytes grow faster than 0.01 MiB/iteration, or footprint slope minus twice its standard error
exceeds 0.05 MiB/iteration. Otherwise a complete run is a plateau. An abort is incomplete.

## Apple M4, 16 GiB, macOS 27.2.1

Measured on `31279b09` using one release binary. Slopes and SE are in MiB/iteration. E = 0 shapes / 1 egui texture / 4 buffers / 1 target texture / 0 sessions / 0 files / 0 private bytes.

| Case | Iterations | Peak MiB | Footprint slope ± SE | Lower bound | Live heap slope | Empty → closed | Guard peak MiB / pressure / exit | Result |
| --- | ---: | ---: | ---: | ---: | ---: | --- | --- | --- |
| open-close | 2000 | 180.31 | +0.00510 ± 8.632e-05 | +0.00493 | +0.00428 | E → E | 161.58 / 1 / 0 | plateau |
| tabs | 2000 | 168.42 | +9.18e-06 ± 5.849e-05 | -0.00011 | -2.36e-06 | E → E | 140.53 / 1 / 0 | plateau |
| history | 2000 | 272.30 | +0.00062 ± 0.001241 | -0.00187 | -9.96e-06 | E → E | 271.94 / 1 / 0 | plateau |
| step | 200 | 691.94 | -0.24079 ± 0.04102 | -0.32282 | +0.00306 | E → E | 691.97 / 1 / 0 | plateau |
| viewport | 200 | 202.84 | +0.00017 ± 0.002742 | -0.00531 | +4.72e-07 | E → E | 240.59 / 1 / 0 | plateau |
| sketch | 2000 | 141.36 | +0.00047 ± 1.558e-06 | +0.00047 | +0.00037 | E → E | 138.03 / 1 / 0 | plateau |
| exports | 2000 | 145.74 | +0.00047 ± 3.512e-05 | +0.00040 | +0 | E → E | 136.09 / 1 / 0 | plateau |
| corpus | 2000 | 543.63 | -0.00423 ± 0.0004989 | -0.00523 | +0.00106 | E → E | 529.20 / 1 / 0 | plateau |

## STEP reader lifetime and earlier 50-import series

| Protocol | Peak MiB | Footprint slope ± SE (MiB/iteration) |
| --- | ---: | ---: |
| Before the reader fix | 1555.95 | +18.290 ± 0.178 |
| After the fix, ordinary driver | 655.95 | +0.662 ± 1.012 |
| After the fix, additional task ledgers | 644.47 | −0.174 ± 0.344 |
| After the fix, pauses for heap and VM snapshots | 677.25 | +3.056 ± 0.404 |

The STEP reader opened an XDE document on both sizing and filling passes. The application
directory and document retained each other after tab closure. The bridge now closes each
document on success and refusal. Three headless imports left six documents before the fix
and zero afterwards. The pre-fix peak occurred between watchdog samples (guard peak 1470.58 MiB).

During the paused run, live malloc occupied 7.19–7.26 MiB. Four heap inspections found zero
leaks and zero XDE documents. Dirty regions stayed around 593–597 MiB while footprint rose
from 533 to 596 MiB. In the ledger run graphics stayed within 183–194 MiB and internal
varied between 416 and 441 MiB. In a separate control, repeated uploads of one fixed snapshot
released 158.33 MiB of graphics charges within 1.5 seconds of idling. This control did not
measure the cause of the import slopes.

## The September incident

The original macOS out-of-memory incident has no measured peak or recorded sequence
that identifies its cause. Two guarded runs of the application bundle alternated small plates
and cancelled native file panels. Their peak physical footprints were 281.7 and
213.2 MiB. Both ended normally at memory pressure 1. A separate run injected the
two known macOS panel-construction failures and kept the same viewer usable.
These runs distinguish [dialog failure handling](window.md#system-file-dialogs)
from memory growth. Neither reproduced the incident or established a cause.

The watchdog samples physical footprint; a short peak can fall between samples.
RSS, compression and footprint overlap and must not be added together. An abort
leaves an incomplete measurement.

## Reproduce native window and dialog checks

Build the ordinary release viewer with the native paths above, source
`tools/occt/test-env.sh` and run `cargo build --release -p ferritecad-app --all-features`.
Start each case separately with a fresh log and an isolated folder for tabs and window settings.

```sh
run=$(mktemp -d /private/tmp/native-case.XXXXXXXX) || exit 1
FERRITECAD_TABS_DIR="$run/tabs" python3 tools/watch-viewer-memory.py --log "$run/native-case.jsonl" \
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
recorded input or allocation trace that connects it to the STEP reader. Below the threshold,
live malloc still rose linearly by about 4.4 KiB per open-close cycle (3.89 MiB empty, 12.72 MiB
closed after 2000) and 0.4 KiB per sketch drag; the owners of both have not been identified.
