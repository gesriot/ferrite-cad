<!-- SPDX-License-Identifier: MIT -->
# The runtime closure of a FerriteCAD release

**Status:** Open CASCADE now links statically into the product executables;
PlaneGCS remains a separate shared library. The dynamic-link measurements
below are historical. The historical baseline was measured by the
[combined runtime layout](../.github/workflows/runtime-layout.yml) workflow in
[run 32666664382](https://github.com/gesriot/ferrite-cad/actions/runs/32666664382).
The table under [the historical closure](#what-the-closure-actually-holds)
describes that run. Packaging and desktop launch have
since been implemented. Packaging adds `Info.plist` and `CodeResources` to the macOS
layout. For the current build and launch instructions, see
[the local application recipe below](#build-a-local-application-package).
Current macOS delivery policy is [Apple Silicon only](platform-support.md):
staging and native bundle checks require exactly arm64 in every Mach-O image.
This does not change the historical measurements.

## Current static OCCT layout

On an Apple silicon release build with pinned OCCT 8.0.2,
[`tools/runtime-closure.sh`](../tools/runtime-closure.sh) found one shipped
library per executable, the same `libplanegcs.dylib` (612 800 bytes before
staging). The CLI was 48 574 224 bytes and the viewer 62 165 872 bytes.
The staged application and OCCT licence texts contained eight files
totalling 110 818 457 bytes, including the application icon.

The macOS linker drops unused dynamic libraries from each image. This reduced
direct imports from seven to three for the CLI and from 17 to 13 for the
viewer. The native checks of both the staged and extracted bundle inspect
`otool -L` after rewriting the load commands. Both binaries must import
`@rpath/libplanegcs.dylib`. The CLI's only other imports are `libSystem` and
`libc++`. The viewer retains AppKit and Metal and drops the direct imports of
IOKit, QuartzCore, ApplicationServices and libiconv. Frameworks can still
load their own dependencies.

On an M4, `DYLD_PRINT_INITIALIZERS=1` reported 471 initializers for
`ferritecad --help` before this change and 67 after. The table gives elapsed
milliseconds from process creation through exit (median and 10th–90th
percentiles) and median peak RSS in MiB. Each command ran 30 times per
release build in interleaved random order after three warm-ups. Both
rebuilds used `--cold`. The one-minute load average was 9.54 on ten cores.

| Command | Before (ms) | After (ms) | Peak RSS before | Peak RSS after |
| --- | ---: | ---: | ---: | ---: |
| `--help` | 8.40 (8.20–8.60) | 4.97 (4.82–5.18) | 10.69 | 6.00 |
| Rebuild a 40 × 30 × 20 mm box | 9.74 (9.53–9.92) | 6.25 (6.10–6.39) | 17.88 | 13.23 |
| Rebuild a 240 × 40 × 10 mm plate with 20 through holes | 22.56 (22.18–22.81) | 19.06 (18.54–19.32) | 26.37 | 21.81 |

The [three-platform runtime layout run](https://github.com/gesriot/ferrite-cad/actions/runs/46437413302)
measured the release binaries and packages at commit `b881582d`:

| Static OCCT closure and package | Linux | macOS | Windows |
| --- | ---: | ---: | ---: |
| Separate OCCT files in each closure | 0 | 0 | 0 |
| PlaneGCS bytes in each closure | 913 032 | 636 080 | 503 296 |
| Packaged runtime files | 5 | 7 | 5 |
| Packaged runtime bytes | 129 848 676 | 79 293 798 | 67 619 801 |

Each executable now carries its own copy of the toolkits. Compared with the
historical dynamic layout below, the package is smaller on macOS and Windows and
larger on Linux.

The release carries `licenses/occt/LICENSE_LGPL_21.txt` and
`licenses/occt/OCCT_LGPL_EXCEPTION.txt`. OCCT is a statically linked SBOM
component; PlaneGCS is still a replaceable runtime component. The
LGPL-2.1 section 6 relink materials are not yet included, as
[ADR 0019](decisions/0019-static-occt.md) records.

## Historical explicit dynamic link set

On an Apple silicon Mac with pinned OCCT 8.0.1 and PlaneGCS, release binaries
from the same source before and after the explicit bridge link set were walked
with [`tools/runtime-closure.sh`](../tools/runtime-closure.sh). The bridge names
15 toolkits directly; the loader brings in 11 more through their shared-library
dependencies. Both product binaries have the same OCCT and PlaneGCS closure.

| macOS release measurement | Before | Explicit link set |
| --- | ---: | ---: |
| Direct OCCT imports in each executable | 50 | 15 |
| OCCT toolkit files in each closure | 50 | 26 |
| OCCT bytes in each closure | 70 597 936 | 57 372 832 |
| PlaneGCS files and bytes in each closure | 1, 612 800 | 1, 612 800 |
| Non-system libraries each executable must ship | 51, 71 210 736 bytes | 27, 57 985 632 bytes |
| Unaccounted-for files | 0 | 0 |

The explicit-set macOS stage contains 31 files, including both executables,
`Info.plist` and `CodeResources`, totalling 86 376 867 bytes in this build.
The native inventory and product SBOM list those 26 OCCT libraries. The older
three-platform table below remains the record of its own run.

The [three-platform runtime layout run](https://github.com/gesriot/ferrite-cad/actions/runs/46268752093)
measured the release binaries and started each extracted archive at commit
`4ad664ab`. Its OCCT pin is the same, but runner compilers and installed
library bytes differ from the local Mac measurement above. Each product binary
had the following closure; `shipped` included OCCT and PlaneGCS:

| Current CI closure, each binary | Linux | macOS | Windows |
| --- | ---: | ---: | ---: |
| Direct OCCT imports | 15 | 15 | 14 |
| OCCT toolkit files | 26 | 26 | 25 |
| OCCT bytes | 66 178 968 | 58 399 136 | 41 539 584 |
| PlaneGCS files and bytes | 1, 913 032 | 1, 636 080 | 1, 503 296 |
| Shipped dependency files and bytes | 27, 67 092 000 | 27, 59 035 216 | 26, 42 042 880 |
| Unaccounted-for files | 0 | 0 | 0 |
| Whole staged layout, files and bytes | 29, 113 804 869 | 31, 87 941 267 | 28, 70 908 928 |

In that shared-library build, Windows dropped the unused shell probe and its
`TKOffset` import. Linux and macOS imported the toolkit. The current Shell
operation reaches `TKOffset` through the statically linked bridge. The same 15-toolkit source list built and passed native tests
and archive checks on all three platforms. The extracted CLI rebuilt a
document with OCCT, and the extracted viewer found PlaneGCS on each platform.

## Why this needed its own slice

Two proofs about running FerriteCAD already existed, and neither of them was
this one.

The [OCCT pin](build-occt.md) builds pinned Open CASCADE and exercises it.
When this layout was first measured, downstream executables found the dynamic
kernel through a build tree loader environment.

The [planegcs pin](build-planegcs.md) builds the real `ferritecad-viewer`
against planegcs and shows that the application imports it, finds it through the
loader and is stopped by the loader when it is taken away. That workflow links
no Open CASCADE at all.

So no run had ever produced a product executable carrying both pinned
components and then tried to move it out of both build trees. Until one did,
the layout of a release was not a thing anybody knew, and writing a packager
would have meant guessing at it.

## The failure this started from

On `64b7d95`, with the viewer built against pinned Open CASCADE and pinned
planegcs at the same time, copying the executable alone into an empty directory
and clearing the loader environment gives a real process failure and not a
missing build script:

```
$ ferritecad-viewer --solver-info
dyld[43782]: Library not loaded: @rpath/libplanegcs.dylib
  Referenced from: .../staging/ferritecad-viewer
  Reason: no LC_RPATH's found
exit 134
```

The reason is in the two build scripts. Both `ferritecad-occt` and
`ferritecad-sketch-solver` emit `cargo::rustc-link-arg=-Wl,-rpath,...`, and
cargo applies a link argument to the emitting package's own targets and does
not propagate it to a dependent. `ferritecad-viewer` lives in
`ferritecad-app`, so it carries **no run path at all**.

The command line tool is the more interesting half. Copied the same way, it
runs. Not because it is relocatable, but because the Open CASCADE this machine
had installed records absolute install names, so the copy still resolves to the
directory it was built against. A staged binary that works only on the machine
that built it and one that is genuinely relocatable are indistinguishable until
that directory is taken away, which is why the workflow renames it rather than
trusting the exit code.

## What the closure actually holds

Measured by [`tools/runtime-closure.sh`](../tools/runtime-closure.sh), which
walks the graph with the platform's own inspector, resolves each edge the way
the loader would, and classifies every member.

Against pinned Open CASCADE 8.0.1 and pinned planegcs, on all three platforms:

| | Linux | macOS | Windows |
| --- | --- | --- | --- |
| Open CASCADE toolkits | 26 (66 178 968 bytes) | 50 (71 888 848 bytes) | 23 (36 045 312 bytes) |
| planegcs | 1 (813 848 bytes) | 1 (636 384 bytes) | 1 (495 616 bytes) |
| Unaccounted for | 0 | 0 | 0 |
| Viewer must ship | 27 files, 66 992 816 bytes | 51 files, 72 525 232 bytes | 24 files, 36 540 928 bytes |
| Command line tool must ship | 26 files, 66 178 968 bytes | 50 files, 71 888 848 bytes | 23 files, 36 045 312 bytes |
| Whole staged layout | 29 files, 101 537 685 bytes | 53 files, 92 084 448 bytes | 26 files, 56 749 568 bytes |

The executables are 21 678 408 and 5 277 312 bytes on Linux, 14 668 192 and
4 465 088 on macOS, 16 098 304 and 4 110 336 on Windows. Neither carries a run
path on any platform, which is the finding the whole slice started from.

The spread between the platforms is not noise. macOS has to ship every one of
the fifty toolkits and the other two ship roughly half, for the reason given
below, and that alone is thirty-five megabytes of difference.

Three findings are worth stating separately.

**Nothing unaccounted for, and that is a property of the pin rather than of
luck.** The same measurement against the Homebrew Open CASCADE 7.9.3 on the same
machine reports four unaccounted-for libraries: `libfreetype`, `libpng16`,
`libtbb` and `libtbbmalloc`, 1 270 112 bytes in total. The pin configures
`USE_FREETYPE=OFF`, `USE_TCL=OFF`, `USE_TK=OFF` and `USE_VTK=OFF`, and that is
why the product closure has none of them. No Qt and no FreeCAD runtime appears
in either closure.

**Whether the closure has a transitive half at all is a platform difference,
and it was measured rather than assumed.** On macOS every shipped library is
named directly by both executables: the transitive half holds only two system
frameworks, `IOKit` and `OpenGL`, reached through other system frameworks. That
is a consequence of `ferritecad-occt`'s build script handing the linker every
toolkit the bridge reports, and of Mach-O recording all of them whether or not a
symbol is used from each. Linux splits the same closure thirteen direct and
thirteen transitive, and Windows eleven and twelve, because `--as-needed` and the
import table drop what is not used. That is also why those two ship about half as
many toolkits.

The clean environment check therefore hides a transitive toolkit where one
exists and a directly named one where none does, and records which it was:
`reach=transitive` on Linux and Windows, `reach=direct-only` on macOS. A platform
that quietly lost its transitive half would show up in the comparison rather than
passing as equivalent.

**The versioned name is the one that has to be carried.** Pinned Open CASCADE
installs a chain, `libTKernel.dylib` to `libTKernel.8.0.dylib` to
`libTKernel.8.0.1.dylib`, and every install name in the closure points at the
middle one. A package therefore has to hold `libTKernel.8.0.dylib` as a real
file. The stager copies each closure member under the name that was referenced
and follows symlinks while doing it, so the layout carries no link chain for an
archiver to lose.

## Absolute paths present today

The pinned Open CASCADE install already gives every `libTK*.dylib` an
`@rpath` install name, and the planegcs delivery does the same, so on macOS
neither component carries an absolute path of its own. Neither carries an
`LC_RPATH` either. What is absent is the run path on the product executables,
and supplying it is the whole of the macOS rewriting.

The Homebrew build named above is the counterexample: it records absolute
install names under `/opt/homebrew`, and a staged copy against it resolves back
into the build machine.

## System libraries, which must not be copied

Classified by where they resolve rather than by a list of names, because a name
list is a list somebody has to remember to extend. On macOS that means the
frameworks and dylibs under `/usr/lib` and `/System/Library`, which have no file
on disk at all: they live in the dyld shared cache, so asking whether the file
exists would report the entire operating system as missing, and why the macOS
system total below is seventeen files of zero bytes. On Linux it means
what resolves under `/lib`, `/lib64`, `/usr/lib` or `/usr/lib64`, plus the
virtual DSO and the program interpreter. On Windows it means System32, SysWOW64,
WinSxS and the API set names the loader redirects, for which no file exists
anywhere.

Open CASCADE and planegcs are matched by name **before** location, so a
distribution that installed a toolkit into a system directory is still reported
as Open CASCADE and still counted against the licence obligations.

## Licence obligations the closure carries

This section records the historical dynamic delivery. The current OCCT
toolkits are static inside both executables. Their LGPL-2.1 section 6 relink materials
are still outstanding, as [ADR 0019](decisions/0019-static-occt.md) records.
PlaneGCS remains a replaceable shared library.

Open CASCADE is LGPL 2.1 with the Open CASCADE exception, and
`THIRD_PARTY_LICENSES.md` already makes shipping `LICENSE_LGPL_21.txt` and
`OCCT_LGPL_EXCEPTION.txt` a release gate. planegcs is LGPL 2.0 or later, and the
delivery beside it already carries the licence text, the complete corresponding
source and the replacement instructions. A package built from this closure
therefore inherits obligations that are already recorded and adds none: the
measurement found no third library to account for.

## The candidate layout

On macOS, the full `check-staged-layout.sh` and executable
`check-release-package.sh` gates deliberately remove libraries and launch the
binaries. These dyld failures can trigger system crash dialogs even though the
tests open no viewer window. Both gates now refuse before running or changing
files unless `FCAD_ALLOW_LOADER_FAILURE_PROBES=1` is explicitly set. The runtime
workflow sets it on its disposable runners; all negative checks remain mandatory.
For ordinary local GUI work, stage the intact bundle with
`stage-runtime-layout.sh`. Archive verification can use `--no-execute`, whose
facts explicitly omit runtime proof. Neither route claims the negative checks
passed, and neither disables macOS crash reporting.

Built by [`tools/stage-runtime-layout.sh`](../tools/stage-runtime-layout.sh)
into the runner's temporary directory and started by
[`tools/check-staged-layout.sh`](../tools/check-staged-layout.sh). It is a
measurement staging directory. It carries no version, no archive, no signature
anyone should rely on and no installer, and it is deleted with the runner.

**Linux.** `bin/` for the executables and `lib/` for PlaneGCS. The
executables look through `$ORIGIN/../lib` and the shipped library looks through
`$ORIGIN`. `patchelf --set-rpath` replaces rather than
appends, so an absolute `RUNPATH` left by the build tree is gone rather than
merely outvoted.

**macOS.** `FerriteCAD.app/Contents/MacOS` and
`FerriteCAD.app/Contents/Frameworks`. The executables get
`LC_RPATH=@executable_path/../Frameworks` and the libraries get
`@loader_path`; every shipped library's install name is rewritten to
`@rpath/<file>`, and any run path the build tree left is deleted first.

Editing load commands invalidates a Mach-O signature, and arm64 refuses to start
an image whose signature does not match, so each staged file is re-signed ad hoc
afterwards. That is measured and recorded here because it is a fact about
running the layout at all. It is not a notarisation claim and not a distribution
signature, and this slice makes neither.

The candidate bundle had no `Info.plist` while this was only a measurement: it
is started by path, which is all a measurement needs. Desktop packaging answered the
packaging question the paragraph above deferred, and the answer was that a
directory shaped like a bundle is not one. With two executables beside each
other in `Contents/MacOS` and nothing saying which is the application,
LaunchServices starts neither – `open` returns success, no process appears and
nothing is logged. The stager now writes `Contents/Info.plist` naming
`ferritecad-viewer`, and then signs the bundle ad hoc, because once that file
exists `codesign` reads the directory as a bundle and a signature sealing no
resources stops verifying. Both files are delivered files with an owner, a
digest in the package manifest and a place in the extracted archive.

**Windows.** `bin/`, with the executables, the PlaneGCS DLL and the Visual C++ runtime
beside them, which is the only layout the loader resolves without an environment
variable. There is no run path on this platform. `planegcs.lib` is linker metadata and is not part of the
runtime layout: it holds no planegcs implementation and must not be shipped as
if it were one.

The Windows SDK resource compiler embeds the same application artwork at
16, 24, 32, 48, 64, 128 and 256 pixels in each staged executable. Both use
the workspace version from `Cargo.toml` through the native inventory. The
archive check reads the icon group, PNG dimensions and version information
back from both extracted executables. The viewer also supplies its window
and taskbar icons directly to Windows.

A new Windows 11 has no Visual C++ runtime, so the package carries the four
DLLs its programs import: `msvcp140.dll`, `msvcp140_2.dll`, `vcruntime140.dll`
and `vcruntime140_1.dll`, 1.2 MB in all. They come unmodified from Microsoft's
package pinned in `tools/msvc-runtime/pin.env`. The fetch refuses a runtime
older than the toolset that links the product. Linking the runtime statically
would avoid the files and would mean building Open CASCADE and PlaneGCS again
for that model, with a separate heap in each module.

The archive check reads the import table of every extracted program and
library. Each name has to be in the package or in
`tools/native/windows-system.txt`, the libraries of a new Windows 11. The
check does not ask the runner, which has the runtime installed.

## How the check refuses to pass for the wrong reason

The clean environment smoke asserts rather than arranges. It refuses to run when
`LD_LIBRARY_PATH`, `DYLD_LIBRARY_PATH` or `DYLD_FALLBACK_LIBRARY_PATH` is set,
because emptying them itself would make the check pass for a caller that had
left them pointing at the build tree. It refuses when a directory it was told is
gone still exists. It greps every staged file for the names of those
directories. On Windows it refuses when any `PATH` entry holds product runtime
libraries.

Then it runs both halves of the product, because each says nothing about the
other. `--solver-info` says a great deal about planegcs and nothing whatever
about Open CASCADE, so the command line tool rebuilds a copy of the committed
plate fixture and the report has to name `occt` as the kernel and to have built
a shape. No new viewer command was added to measure Open CASCADE; the existing
`rebuild --cold` already crosses that boundary, and it writes nothing, which is
checked.

Finally it hides the staged planegcs and requires the viewer to fail to start.
With PlaneGCS restored, both product binaries must pass again. The CLI also
rebuilds a document while the OCCT build tree is absent; no separate OCCT
toolkit exists in the layout to hide.

## What this does not give

The staging directory alone is not a release. The packager now archives and
checks it, but there is no installer, distribution signing, notarisation or
automatic update. Nothing about constraints, schema, payload, evaluation,
rebuild or sketch UI changed, and no fallback solver exists.

## Build a local application package

On macOS open `FerriteCAD.app` or double-click a `.fcad` document in Finder.
Opening several files adds tabs to the same window. Opening the same file
again selects its tab. Drop a `.fcad` onto the window to open it, or a
`.step` or `.stp` to review the import before applying it.

On Windows, choose `bin/ferritecad-viewer.exe` in **Open with**. The portable
archive makes no registry changes. The release window opens without a console,
so pipe the output of `ferritecad-viewer --solver-info` to read it, for example
with `| more`. On Linux, install the `share` files under
one desktop prefix and make `bin/ferritecad-viewer` available on the desktop
session's path. The launcher passes the selected document as the first argument.

Everything below was run on an Apple silicon machine with the pinned
Open CASCADE installed under `vendor/install` and the pinned planegcs built
into `vendor/planegcs`, which are what [`build-occt.md`](build-occt.md)
and [`build-planegcs.md`](build-planegcs.md) produce.

The packaging checks use Python 3, jq and GNU tar (`gtar` on macOS). These are
build tools; the finished application needs none of them to start.

```sh
# The two product binaries, against the pinned kernel and the pinned solver.
FERRITECAD_REQUIRE_OCCT=1 FERRITECAD_REQUIRE_PLANEGCS=1 \
FCAD_PLANEGCS_DIR="$PWD/vendor/planegcs" \
OpenCASCADE_DIR="$PWD/vendor/install/lib/cmake/opencascade" \
cargo build --release --features planegcs \
  -p ferritecad-app --bin ferritecad-viewer \
  -p ferritecad-cli --bin ferritecad

# What each of them loads.
staging="${TMPDIR:-/tmp}/ferritecad-layout"
for half in viewer:ferritecad-viewer cli:ferritecad; do
  tools/runtime-closure.sh --platform macos --label "${half%%:*}" \
    --binary "$PWD/target/release/${half#*:}" \
    --search "$PWD/vendor/install/lib" --search "$PWD/vendor/planegcs" \
    --output "closure-${half%%:*}.txt"
done

# Stage the executables, libraries, application icon and document registration
# together, then sign the complete bundle ad hoc.
tools/stage-runtime-layout.sh --platform macos --staging "$staging" \
  --occt-licence-dir "$PWD/vendor/install/share/ferritecad/licenses" \
  --planegcs-dir "$PWD/vendor/planegcs" \
  --product-version "$(jq -r .productVersion sbom/native/native-assets-inventory.json)" \
  --gui-executable ferritecad-viewer \
  --closure closure-viewer.txt --closure closure-cli.txt \
  --executable "$PWD/target/release/ferritecad-viewer" \
  --executable "$PWD/target/release/ferritecad"

# One versioned archive, and then the archive checked where it landed: the
# staging directory has to be gone first, or a package that cannot stand on
# its own passes.
out="$HOME/Desktop/FerriteCAD Local Build"
tools/package-release.sh --platform macos --staging "$staging" \
  --output-dir "$out" --source-revision "$(git rev-parse HEAD)"
rm -rf "$staging"
tools/check-release-package.sh --platform macos --no-execute \
  --archive "$out/ferritecad-0.0.1-aarch64-apple-darwin.tar.gz" \
  --extract-to "$out/extracted" \
  --document crates/ferritecad-fixtures/plate/plate.fcad \
  --forbidden "$staging" --output "$out/package-facts.txt"
```

This local check verifies the extracted files without starting deliberately broken
processes. The full CI gate also removes libraries and requires loader failures.
On macOS that experiment can display “cannot be opened because of a problem”;
running it locally requires removing `--no-execute` and explicitly setting
`FCAD_ALLOW_LOADER_FAILURE_PROBES=1`. It is not needed to stage or open the app.

What that leaves is
`~/Desktop/FerriteCAD Local Build/extracted/ferritecad-0.0.1-aarch64-apple-darwin/FerriteCAD.app`.
Open it from the Finder. The directory it sits in may be moved or renamed and
may have spaces in its name; the bundle finds its own libraries and needs no
environment variable, no `PATH` entry and no working directory of yours. The
archive beside it is the thing to copy to another machine.

The command line tool travels in the same bundle, at
`FerriteCAD.app/Contents/MacOS/ferritecad`, and works from anywhere:

```sh
"$out/extracted/ferritecad-0.0.1-aarch64-apple-darwin/FerriteCAD.app/Contents/MacOS/ferritecad" \
  export-fbx part.fcad --output part.fbx
```

The archive has no installer or updater. The bundle is signed ad hoc after
the load commands change. It lacks Developer ID signing and notarisation,
so Gatekeeper may refuse a quarantined copy. If another application already
handles `.fcad`, choose **Open With** in Finder and select FerriteCAD.

On Linux, keep `bin/`, `lib/` and `share/` together. On Windows, keep the
executables and DLLs together in `bin/`. On either platform you can also
start the viewer by path and pass a document as the first argument.
