# Building Open CASCADE for FerriteCAD

**Status:** pinned and verified on Linux, Windows and macOS.

FerriteCAD links the pinned Open CASCADE build **statically** into each product
executable. PlaneGCS remains a separate shared library. OCCT is LGPL-2.1 with
the Open CASCADE exception; materials allowing third parties to relink a
distributed binary under LGPL-2.1 section 6 are not yet provided. See
[`THIRD_PARTY_LICENSES.md`](../THIRD_PARTY_LICENSES.md) and
[ADR 0019](decisions/0019-static-occt.md).

## Pinning the version

The architecture RFC names OCCT 8.0 as the intent. The pin below is the fact:
the tag that actually built and passed the smoke test on all three platforms.

| Field | Value |
| --- | --- |
| Tag | `V8_0_2` |
| Commit | `83f9abe9477af36e4ca218e1468068aed052779f` |
| Source archive | `https://github.com/Open-Cascade-SAS/OCCT/archive/83f9abe9477af36e4ca218e1468068aed052779f.tar.gz` |
| Source archive SHA-256 | `bfa7135a86b3c88db174637e5aa5eda72a32a21951b14ae82c79df6d7ffd4d8b` |
| Source archive size | 45 197 124 bytes |
| Reported version | `OCC_VERSION_COMPLETE=8.0.2` |
| Verified by | [run 49305732321](https://github.com/gesriot/ferrite-cad/actions/runs/49305732321), 2026-12-14 |

`V8_0_2` is a lightweight tag pointing directly at commit
`83f9abe9477af36e4ca218e1468068aed052779f` (unlike `V8_0_1`, which was an
annotated tag with a `V8.0.1` alias; there is no `V8.0.2` tag). The pin records
the commit directly.

Toolchain each platform used on the previous pinned run (`V8_0_1`,
[run 31254884697](https://github.com/gesriot/ferrite-cad/actions/runs/31254884697),
2026-08-08):

| Platform | Runner image | CMake | Compiler |
| --- | --- | --- | --- |
| Linux | `ubuntu24 20260720.247.2` (x64) | 3.31.6 | GNU 13.3.0 |
| Windows | `win25-vs2026 20260803.193.1` (x64) | 4.4.2 | MSVC 19.51.36252.0, toolset 14.51.36231 |
| macOS | `macos26 20260728.0273.1` (arm64) | 4.4.0 | AppleClang 21.0.0.21000101 |

All eleven smoke-test steps pass on `V8_0_2` as well. The smoke input is
FerriteCAD's synthetic, provenance-recorded
`fixtures/step/canonical/02-flat-assembly.step` (first verified on all three
platforms in [pin run 31410527797](https://github.com/gesriot/ferrite-cad/actions/runs/31410527797)).
Tessellation produces 284 triangles on every platform, unchanged from `V8_0_0`
and `V8_0_1`. `LICENSE_LGPL_21.txt` and `OCCT_LGPL_EXCEPTION.txt` are present
in the source tree; their absence fails the run rather than warning.

`V8_0_2` is 36 commits ahead of `V8_0_1`
([comparison](https://github.com/Open-Cascade-SAS/OCCT/compare/V8_0_1...V8_0_2))
and is a maintenance release preserving 8.0.1 public interfaces and class
layouts. It carries fixes in filleting (`ChFi3d`), boolean result handling and
classifier retention in `BOPAlgo_BuilderSolid`, closed-loft history, meshing,
and STEP reading (for example, `fixtures/step/damaged/02-broken-reference.step`
now reports `Unresolved reference` where 8.0.1 reported `Entity has illegal
type`).

**The commit is the authoritative pin, not the archive checksum.** GitHub
generates tag archives on demand rather than storing them, and their bytes have
changed before when the underlying archive format changed. The checksum above
is of the *commit* archive, which is what the workflow downloads; a checksum
taken from `.../archive/refs/tags/V8_0_2.tar.gz`, or from the `.zip`, will
differ without anything being wrong. A build script that must still be
reproducible in three years should clone the commit.

Previous pins: `V8_0_1` / `b8f597c677811d1f9f4d8a97f5ae2825c0353a42` (40 commits
ahead of `V8_0_0`,
[comparison](https://github.com/Open-Cascade-SAS/OCCT/compare/V8_0_0...V8_0_1)),
verified on all three platforms in
[run 31254884697](https://github.com/gesriot/ferrite-cad/actions/runs/31254884697)
and [run 31410527797](https://github.com/gesriot/ferrite-cad/actions/runs/31410527797);
and `V8_0_0` / `d3056ef80c9668f395da40f5fd7be186cae4501f`, verified on all
three platforms in
[run 31227437597](https://github.com/gesriot/ferrite-cad/actions/runs/31227437597).

Re-running the pin workflow for a new tag is how this table changes. It should
not be edited by hand from a single machine: a pin is a claim about three
platforms.

### Producing the record

Run the **OCCT pin** workflow from the Actions tab with the candidate tag, e.g.
`V8_0_2`. Automatic push and pull-request runs read `tools/occt/pin.env`;
a manual dispatch can override the tag and checksum. It resolves the tag once,
downloads the source snapshot by the
resulting immutable commit, builds OCCT on Linux, Windows and macOS, runs
[`tools/occt-smoke`](../tools/occt-smoke) against each build, and prints a
filled-in version of the table above in the run summary.

Commit-based download is deliberate. Downloading by tag after recording its
commit leaves a race in which a moved tag can make the table name one commit
while the runners compile another.

Prefer it to a manual run on one machine. The deliverable here is not "it
compiled" but the record of *which* compiler and CMake produced that result, and
a workflow log states that where a person's recollection does not. It also
covers platforms you may not have to hand.

A tag is pinnable only when all three platforms pass. Two green platforms and
one that was never run is not a pin, and the workflow fails rather than
reporting a partial result as a success.

Build-cache reuse is optional. Cached installs carry the CMake version,
configured compiler and original runner identity that produced them; a reused
build reports that stored provenance rather than incorrectly attributing the
binary to the current runner. The cache key also includes the resolved commit,
platform, runner architecture, image family (`ImageOS`), and CMake’s C++ compiler ID and
version. Weekly image revisions do not invalidate a build made with the same compiler.

## Required OCCT modules

The bridge loads these OCCT modules to discover their imported targets:

- `FoundationClasses` – collections, `Standard_Failure`, `Message_ProgressRange`
- `ModelingData` – `TopoDS`, `BRep`, `Geom`
- `ModelingAlgorithms` – booleans, fillet, chamfer, shell, `BRepTools_History`
- `Visualization` has no direct FerriteCAD API use: rendering goes through
  `wgpu`, and the adapter takes only tessellation data from OCCT
- `DataExchange` – STEP through XDE

Its direct link set is explicit in
[`crates/ferritecad-occt-bridge/CMakeLists.txt`](../crates/ferritecad-occt-bridge/CMakeLists.txt):
`TKernel`, `TKMath`, `TKG3d`, `TKGeomBase`, `TKBRep`, `TKTopAlgo`,
`TKPrim`, `TKBO`, `TKFillet`, `TKOffset`, `TKHLR`, `TKMesh`, `TKLCAF`, `TKXSBase`,
`TKDESTEP` and `TKXCAF`. Configuration fails with the toolkit name when one
of those targets is absent. The other toolkits in the discovered modules are
not added to the direct link set.

The Visualization module is disabled, but XCAF/DataExchange still bring in
`TKService` and `TKV3d` transitively. The toolkit closure has 26 archives;
FerriteCAD never creates an OCCT viewer.

Optional third-party dependencies (Tcl/Tk, FreeType, VTK, Qt, OpenGL samples)
are all disabled.

## Common CMake configuration

```sh
. tools/occt/static-toolkit-set.sh
cmake -S occt -B build \
  -DCMAKE_BUILD_TYPE=Release \
  -DBUILD_LIBRARY_TYPE=Static \
  -DBUILD_ADDITIONAL_TOOLKITS="$OCCT_STATIC_TOOLKITS" \
  -DBUILD_MODULE_FoundationClasses=OFF -DBUILD_MODULE_ModelingData=OFF \
  -DBUILD_MODULE_ModelingAlgorithms=OFF -DBUILD_MODULE_Visualization=OFF \
  -DBUILD_MODULE_ApplicationFramework=OFF -DBUILD_MODULE_DataExchange=OFF \
  -DBUILD_MODULE_Draw=OFF \
  -DUSE_TK=OFF -DUSE_TCL=OFF -DUSE_FREETYPE=OFF -DUSE_VTK=OFF \
  -DUSE_XLIB=OFF \
  -DBUILD_DOC_Overview=OFF \
  -DCMAKE_INSTALL_PREFIX=../vendor/install
cmake --build build --config Release --parallel
cmake --install build --config Release
mkdir -p ../vendor/install/share/ferritecad/licenses
cp occt/LICENSE_LGPL_21.txt occt/OCCT_LGPL_EXCEPTION.txt \
  ../vendor/install/share/ferritecad/licenses/
```

The additional set names the bridge's 15 direct toolkits. OCCT builds their
required dependencies, including XDE, XCAF, `TKService` and `TKV3d`, while
other module toolkits stay out of the install. The `USE_*` flags disable
optional viewer and third-party backends.

`BUILD_LIBRARY_TYPE=Static` is the only supported OCCT build path. The bridge
checks the imported toolkit target types and rejects a shared install.

## Per-platform notes

### Linux

Toolchain: GCC 12 or newer, or Clang 15 or newer.

```sh
sudo apt install build-essential cmake ninja-build \
  libx11-dev libxext-dev libxmu-dev libxi-dev \
  libgl1-mesa-dev libglu1-mesa-dev
```

The pinned CI image installs these headers. XCAF still requires `TKService`
even with the Visualization module disabled. `USE_XLIB=OFF` keeps the optional
X11 backend out of this build; macOS and Windows use their native system
headers.

Static archives install to `vendor/install/lib` as `libTK*.a`. They enter the
CLI and viewer during the Rust link; no OCCT library path is needed at run time.
The link names `dl` and `pthread` from TKernel's external dependencies and
`stdc++` for the C++ runtime.
The packaging stage still tests the product from a clean environment with the
build directories removed, since PlaneGCS remains dynamic.

It is measured by the [combined runtime layout](../.github/workflows/runtime-layout.yml)
workflow, which builds the real product against pinned Open CASCADE and pinned
planegcs at the same time and starts the result with both build trees renamed
away. What it found, and the candidate layout it ran, are in
[runtime-layout.md](runtime-layout.md).

### macOS

Target: **Apple Silicon only**, `aarch64-apple-darwin` / Mach-O `arm64`.
Intel macOS and Rosetta are not supported. See [platform-support.md](platform-support.md).
Use a native arm64 Rust toolchain and Apple Clang from Xcode Command Line Tools.
Pass `-DCMAKE_OSX_ARCHITECTURES=arm64` to the OCCT configure command above;
the native bridge and planegcs CMake definitions default to arm64 and refuse
Intel or multi-architecture values on macOS.

```sh
brew install cmake ninja
```

The pinned OCCT archives are linked into the CLI and viewer; no `libTK*.dylib`
or OCCT run path enters the application bundle. PlaneGCS still uses a
bundle-relative run path. The delivered CLI, viewer and planegcs library each
carry exactly one `arm64` slice. Staging and the native checks of staged and
extracted bundles inspect every image with `lipo -archs`; Intel-only and
universal images are refused.

The imported TKService interface offers `objc`, `AppKit` and `IOKit` to the
linker. The [workspace Cargo configuration](../.cargo/config.toml) passes
`-Wl,-dead_strip_dylibs` on macOS so each executable keeps only the libraries
it references. The [release CLI](runtime-layout.md#current-static-occt-layout)
loads `libSystem`, `libc++` and PlaneGCS. The viewer also uses AppKit and Metal.
An explicit `RUSTFLAGS` overrides Cargo's target flags. The native package
checks inspect the resulting executables.

Public distribution still requires signing the executables and dynamic
PlaneGCS library and notarising the delivery. The current staging signature is ad hoc;
it is not Developer ID signing or notarisation. Dropping Intel does not establish
a minimum macOS version: that remains a separate compatibility measurement.

### Windows

Toolchain: the MSVC C++ toolset, from Visual Studio Build Tools or any Visual
Studio edition that includes it. **Do not name a Visual Studio generator.**

`-G "Visual Studio 17 2022"` fails with *"could not find any instance of Visual
Studio"* on machines that have moved past VS 2022, which now includes both
current developer installs and the GitHub runner image. A generator that names
one Visual Studio release has to be edited on every release, and CMake cannot
target a Visual Studio it does not yet know about.

Use Ninja instead. It names no version, so the build follows whichever MSVC is
installed, and it is single-config, so `--config` disappears:

```bat
:: from a developer prompt, or after calling vcvars64.bat
cmake -S occt -B build -G Ninja ^
  -DCMAKE_C_COMPILER=cl -DCMAKE_CXX_COMPILER=cl ^
  -DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreadedDLL ^
  <flags above>
cmake --build build --parallel
cmake --install build
```

`cl` is selected explicitly because a MinGW toolchain earlier on `PATH` will
otherwise be picked ahead of MSVC once the generator no longer implies a
compiler. This is not hypothetical: it happens on machines with MinGW installed
and on the CI runners.

`TK*.lib` static archives are linked into the executable. OCCT and Rust must
use the same MSVC C runtime selection (`/MD` for the current Rust toolchain);
mixing `/MD` and `/MT` is unsupported. The debug and release C runtimes cannot
be mixed, so a debug FerriteCAD build needs a compatible OCCT build. TKernel,
TKService and TKV3d name `advapi32`, `gdi32`, `user32`, `wsock32`, `psapi` and
`winmm`; the Rust link names those system libraries explicitly.

## Smoke test

Before any Rust code touches OCCT, a plain C++ program must demonstrate that
the library works and that our expectations of it hold. The implementation is
[`tools/occt-smoke/`](../tools/occt-smoke/) (CMake + C++17, static OCCT only);
build and run instructions are in its README.

1. build a box;
2. extrude a planar profile into a solid;
3. run a boolean cut;
4. apply a fillet to a selected edge;
5. serialise and deserialise the B-Rep;
6. read a STEP file through XDE and confirm units, a name and a colour survive;
7. write a STEP file and read it back;
8. tessellate with an explicit deflection and count the triangles.

Step 6 is the one that most often fails quietly. It is the reason the smoke
test exists rather than an assumption in a design document.

For XDE (steps 6–7) the OCCT install must include DataExchange **and** the OCAF
document toolkits XCAF depends on (`ApplicationFramework`). Stock OCCT CMake
packages also list Visualization toolkits (`TKService`/`TKV3d`) as link
dependencies of XCAF even when no viewer is used – the smoke test’s
`find_package` accounts for that; the program itself never opens a viewer.

STEP output is not byte-deterministic merely because its header is fixed.
`STEPCAFControl_Writer` may emit independent colour/style entities in a
different order: a flat two-colour assembly produced two byte layouts across
six processes on OCCT 7.9.3, and OCCT 8.0.1 differed between platforms in
[pin run 31402276003](https://github.com/gesriot/ferrite-cad/actions/runs/31402276003).
Both layouts read back into the same names, assembly tree, placements, colours,
units and geometry. Consequently `tools/build-step-corpus` compares a sorted
semantic manifest; the SHA-256 of a committed STEP file is an integrity check
for that artifact, not a promise that regeneration reproduces its encoding.

## What Open CASCADE actually does, measured

Two questions the adapter had to answer empirically rather than from
documentation. Both were measured on OCCT 7.9.3 and are asserted by tests in
`crates/ferritecad-occt`.

**`BRepBuilderAPI_MakeWire` replaces the edges it welds.** Building four edges,
adding them to a wire and then asking `BRepTools_History::Generated(edge)`
which face each raised returns a face for the *first* edge and nothing for the
rest: MakeWire re-creates the others in order to share vertices between
neighbours, so the edges we built are no longer in the shape. Creating the
corner vertices first and building each edge between two of them leaves nothing
to weld, every edge keeps its identity, and history is complete. A naming layer
built on the naive version would have silently lost three quarters of its
references.

**`BRepPrimAPI_MakePrism` never polls the progress indicator.** A
`Message_ProgressIndicator` whose `UserBreak` returns true is called zero times
during a prism, and the build completes normally. Cancellation for extrusion is
therefore checked between steps – before the profile is built and before the
sweep – and not inside them. The indicator is installed anyway, for the
algorithms that do poll it, but no claim is made that a long extrusion can be
interrupted.

`FirstShape()` and `LastShape()` return a `TopoDS_Face` for a prism, which is
why the adapter reports the caps directly rather than exploring for them.

## The shim and Open CASCADE are static

`crates/ferritecad-occt-bridge` builds as a **static** library and is linked
into the Rust binary. The pinned OCCT toolkit dependency closure is also
linked statically. The shim is FerriteCAD's own MIT code; OCCT retains its own
licence and the distribution obligations described above.

Static was not the first choice, and the reasons it became one are worth
keeping. A shared shim exports nothing on Windows without
`__declspec(dllexport)`, so the Rust link failed with `LNK2019: unresolved
external symbol fc_occt_*` on a build that had just compiled cleanly. Fixing
that leaves a second problem: Windows has no RPATH, so the shim's own DLL then
has to be findable at run time. A static shim has
neither problem on any platform.

Two consequences for the Rust build script. It must name the Open CASCADE
toolkits itself, so CMake writes the resolved list into a file rather than
leaving the Rust side to guess which toolkits a given build provides. And a
static C++ library dragged into a Rust link needs the C++ runtime named
explicitly – `c++` on macOS, `stdc++` on Linux – because rustc assumes only a C
one; MSVC picks its runtime up from the object files.

On GNU/Linux the bridge build uses the target toolchain's `nm` and `objcopy`
to bind the toolkit archives' math references to the default ABI versions
exported by the target's `libm.so.6`. It prepares copies in the build directory
and links them with `-lm`. This keeps OCCT calls such as `fmod` and `sqrt` in
the system math library when the Rust executable also defines those symbols.
The build sysroot supplies the required glibc symbol versions.

Static linkage is verified from the imported CMake target types and from the
**test executable**: its import table must contain no separate OCCT toolkit.

## What a cached B-Rep does and does not restore

Shapes are serialised with `BinTools`, Open CASCADE's binary B-Rep format,
wrapped in a four-byte magic, a format version, the payload length and a
BLAKE3-256 payload digest of FerriteCAD's own. The length rejects appended and
truncated data; the digest rejects same-length corruption before untrusted
bytes reach `BinTools`. The format and kernel versions move independently: the
kernel identity changes when Open CASCADE or the bridge build changes, while
the blob format version changes when FerriteCAD changes what it stores around
the kernel's bytes. A blob is refused unless both agree and its framing is
internally consistent.

Triangulation is deliberately not written into the blob. A tessellation belongs
to its own cache key at its own deflection, and bundling one here would tie two
independent results together.

**A decoded shape carries geometry and nothing else.** The format stores a
shape, not the history of the operations that produced it, so a restored shape
has no side faces and no caps. The bridge refuses those queries on a decoded
shape rather than answering with an empty list, which a naming layer would read
as "this feature produced nothing".

The library’s `rebuild_cached` restores the topology mapping alongside the B-Rep.
Names, references, topology and rebuild statuses match a cold rebuild exactly. A miss
with fresh inputs computes the cold result exactly. Once a feature is restored, geometric
measurements of it and of every feature computed from it agree within a relative archive
tolerance of `1e-12`. Coordinates use the diagonal of the fresh model’s bounding box as
their scale.

OCCT reconstructs locations with `gp_Trsf::SetValues`, which normalises the rotation
matrix. Reading a 220° revolution changed its measured volume from 2691.9767487373606
to 2691.97674873736 mm³, one step in double precision. Plane axes can also change the
sign of zero. The CLI and window use cold rebuilds when opening documents and do not
consume these shape archives. Before exposing warm rebuilds to users, exports must be
independent of cache state. That requires either an exact OCCT archive reader or a
cold rebuild before export.

The cache key includes a full BLAKE3-256 digest of the bridge's own sources,
target and configured C++ toolchain, not the crate version. The code, compiler
and flags that produce the geometry change independently from releases, so
keying on the crate version would go on serving results computed by a build
that no longer exists. Comment-only edits invalidate the cache too; that costs
a rebuild, where the alternative costs a wrong answer served quickly.

This v2 framing, the build identity and 25 adapter tests against real geometry
were verified with pinned OCCT 8.0.1 on Linux, Windows and macOS in
[run 31275991427](https://github.com/gesriot/ferrite-cad/actions/runs/31275991427).

## A fillet can report success and hand back nonsense

The most important measurement in this project so far. On a 60 x 40 x 10
plate, `BRepFilletAPI_MakeFillet` over every edge behaves like this on 7.9.3:

| radius | `IsDone()` | `BRepCheck_Analyzer` | volume |
|-------:|:-----------|:---------------------|-------:|
| 4.0    | true       | valid                | 22 575 |
| 4.9    | true       | valid                | 21 890 |
| 5.0    | **false**  | –                    | –      |
| 5.1    | **true**   | **invalid**          | **25 815** |
| 6.0    | **true**   | **invalid**          | **25 088** |
| 20.0   | false      | –                    | –      |

Half the plate's thickness is 5 mm, so 5.0 failing is correct. What matters is
the band above it: the builder reports success and returns a shape that fails
the analyser and encloses more material than the 24 000 mm³ block it was cut
from. Rounding a convex edge removes material. Those shapes are not poor
answers, they are not answers, and a caller that trusted `IsDone()` would put
one in a document.

So the adapter checks every result with `BRepCheck_Analyzer` and refuses what
fails, issuing no handle. `IsDone()` alone is not a contract.

**Confirmed on the pinned kernel.** The table above was measured on 7.9.3, and
the pin workflow now records which path each refusal took. On OCCT 8.0.2, on
Linux, Windows and macOS alike:

```
radius 5.0: Open CASCADE could not round every edge of this shape
radius 5.1: produced a shape Open CASCADE reports as invalid; it is refused
radius 6.0: produced a shape Open CASCADE reports as invalid; it is refused
```

The band where the builder claims success and produces an invalid solid is
still there on the version this project ships against, so the check is
load-bearing rather than a precaution against an older release.

## What the corpus measured

Twenty procedural parts – blocks of varying proportion, L-shapes, and outlines
whose corners are arcs – swept from well inside each part's nominal limit to
well past it, on every platform in the pin workflow.

**Fillets never silently misbehaved once the check above was in place.** Every
part had at least one successful radius, and every other request was an
explicit refusal rather than an invalid handle. The nominal half-dimension is
a sweep scale, not a universal boundary: nineteen parts stopped below it, but
`rounded-tall` still rounded at the full nominal value. Two readings are worth
keeping:

- An L-shape's limit is set by its narrowest arm, not by its bounding box.
  `ell-thick` (50 x 50 x 40, 20 mm cut) rounded to 6.7 mm where its bounding
  box suggests 20 mm.
- `rounded-tall` rounded at its full nominal limit, so the nominal figure is a
  sweep scale, not a prediction.

The open inward mode of [Shell](shell.md) uses the same offset as the
original corpus. The additional wall cases compare outward offsets and
closed cavities across systems, including the resulting names and bounds.

**Shells are robust on sharp-cornered parts and weaker on cylindrical ones.**
Blocks and L-shapes hollowed to walls well past their nominal limit – the real
constraint is the wall against the part's thickness. Parts with small corner
radii are where `BRepOffsetAPI_MakeThickSolid` struggles: `rounded-tight`
(30 x 30 with 2 mm corners) hollowed only to 1.3 mm, and `rounded-tall`
(30 x 30 x 60 with 6 mm corners) to 5 mm, both refusing ten of twelve steps.
That is the shape of the risk for a shell feature: not sharp geometry, but
small-radius cylindrical faces.

Both operations were deterministic on all twenty parts: two identical fillet
requests and two identical shell requests gave identical face counts and
volumes to within 1e-9. These are separate assertions; repeating only the
fillet would say nothing about the offset algorithm behind shell.

The pin workflow runs the adapter tests with captured output enabled and keeps
`adapter-test-output.txt` beside each platform's pin report. Besides the sweep
tables, the output records whether the 5.0/5.1/6.0 plate boundary was refused
by the builder itself or by FerriteCAD's validity check. A green test alone
proves the policy but cannot distinguish those mechanisms.

## What identifies an imported definition

Durable selection into an imported assembly – "this bolt, the one I picked" –
needs a key that names something in the file rather than something in the
reader. Four candidates were ruled out before measuring: a `TDF_Label` entry is
a position in a document Open CASCADE built this run, a name is neither unique
nor always present, a position in the definition list is exactly what
`PersistedScene::bind` already refuses to trust, and geometry is a guess
wearing a number.

`tools/step-key-probe` measures what is left, on both halves of the corpus, and
the pin workflow runs it on all three platforms. Two things it distinguishes
that are easy to confuse: `#12` is an identifier the file wrote, while `(#12)`
is where the entity sits in the model this run. Open CASCADE prints them
similarly and only the first is an identity.

**PRODUCT_DEFINITION is present, unique and stable on every file that produces
a scene except the one built to collide identifiers.** The two files Open
CASCADE refuses outright have no scene and so nothing to key, which is the
right answer rather than a gap. The identifiers are identical on Linux, Windows
and macOS, and identical when the same bytes are read a second time in a second
reader.

**The route to it is typed, not a graph search.** The chain runs up and then
down, and every transition checks both the concrete STEP type and the field
that refers back to the entity just visited. A hop-limited walk over arbitrary
`Sharings` would still be a graph crawl, and could still arrive at a
neighbouring part:

    MANIFOLD_SOLID_BREP
      <- shared by  ADVANCED_BREP_SHAPE_REPRESENTATION
      <- shared by  SHAPE_DEFINITION_REPRESENTATION
      -> refers to  PRODUCT_DEFINITION_SHAPE
      -> refers to  PRODUCT_DEFINITION

The assembly half is equally strict: only
`NEXT_ASSEMBLY_USAGE_OCCURRENCE` is accepted, not its generic
`PRODUCT_DEFINITION_RELATIONSHIP` base class.

**An assembly has no geometry, so it has no entity of its own.** The shape
entity is usable for every definition in only four of the eleven files that
produce a scene – every leaf part has one and no assembly does. An assembly is
instead named by the occurrences that put its components inside it:
`NEXT_ASSEMBLY_USAGE_OCCURRENCE` relates the assembly to each component, so the
parent every component agrees on identifies it. This is why `shape entity` is
measured and reported but cannot be the key: it disappears exactly on the
nodes a user is most likely to select.

Two findings came out of getting this wrong first, and both are recorded
because they are the shape of the risk rather than incidents:

- One assembly may contain the same part several times, and each placement is
  its own occurrence. Collecting parents without collapsing duplicates made a
  correct nested assembly look unidentifiable.
- Two assemblies with identical component sets cannot be told apart from their
  components alone. The probe reports no key in that case rather than choosing,
  and the corpus does not currently contain such a file.

**What the importer does about it.** The bridge computes this key
for every definition and refuses the scene if any definition has none or two
share one. Both are refusals rather than warnings, and both release every shape
the import registered: Open CASCADE really built those solids, so an error
return that merely reported the problem would leak an entire assembly per
attempt. The refusal carries an identity diagnostic – a third stage beside load
and transfer, because attributing it to either would blame Open CASCADE for a
file it read without complaint.

That makes FerriteCAD stricter than the kernel on exactly one corpus file, and
deliberately so. A scene stored with an unidentifiable definition could never be
re-attached to geometry: the handles go with the session, and the only thing
left to find them by is what was written down.

**What a collided identifier does, measured.**
`06-duplicate-product-definition.step` exists because the corpus previously
could not answer this: `05-duplicate-entity-id.step` duplicates a shape
representation, and duplicates it identically, so nothing about it is
ambiguous. The new file writes `#31` twice with different contents – the second
carrying another part's formation and context – while every reference in the
file still resolves.

Open CASCADE reads it (`RetDone`), says `F: Ident defined SEVERAL TIMES : #31`
at load, transfers it successfully, and produces the same three nodes with the
same volumes as the undamaged assembly. **The geometry is untouched; what is
lost is an identity.** The two parts keep their keys, and the *assembly* loses
its own: its components' occurrences name the other `#31`, so the parent every
component agrees on is empty and the probe reports no key rather than choosing
between them.

That is the failure mode to design for, and it is not the obvious one. A
collided identifier does not produce two definitions sharing a key, which a
uniqueness check would catch. It produces a node with **no** key, in a file that
imports and looks entirely normal. An importer must therefore check that every
definition has a key, not only that the keys it has are distinct – and the load
diagnostic is available to explain why, which is more than
`04-corrupted-number.step` offers.

Uniqueness across arbitrary vendor files remains a measurement on this corpus
rather than a property of the format, so both checks belong at read time.

The workflow's denominator is independent of the key probe: the earlier
diagnostic probe counts files that transferred, and the key gate requires the
same number of files with definitions. Otherwise a regression that silently
dropped one file could still report a smaller but apparently perfect `N/N`.

## Result checks and multi-tool booleans

The bridge runs the full geometric checks of `BRepCheck_Analyzer` in
parallel within each result solid. It still checks every solid and
integrates volumes in the same order. A Cut, Add or Intersect uses
`SetRunParallel` from eight tools in one operation. A pattern counts
only the copies, and a Hole counts every centre. In cold rebuilds,
forcing parallel execution for single tools added 4.8% to a sequence
of 20 holes and 4.2% to 100 pockets. Eight tools was the first measured
win. The validity verdict, geometry, names and raw archives must agree
with serial execution on the same platform.

## What meshing does, and does not, do

FerriteCAD explicitly selects its meshing algorithms, so `CSF_MeshAlgo`
cannot change the mesh used for display, STL or FBX.
With the same build, input and settings, exports are reproducible on a
given platform. Mesh bytes can differ across platforms, as can triangle
counts on curved surfaces.

Across platforms, the sweep corpora require identical topology counts,
ambiguity counts and names. Lengths and bounds use the default document
tolerance of 10⁻⁷ mm so the allowed difference stays fixed at any distance
from the origin. Volumes and areas use a relative tolerance of 10⁻⁷ because
integration over trimmed faces can amplify rounding differences.

In December 2026 we tested Delabella on planar faces. It was faster on
plates with many holes, but a partial Revolve produced an open mesh on
macOS and a face with no triangles on Windows. On macOS the gap was
already present in the triangulation returned by OCCT. Delabella also
chose different diagonals on rectangular faces across platforms. We
therefore keep Watson on every face for exports. Delabella also ended with
an invalid memory access on two of 300 random plates with 16 to 22
openings. No check after the mesh can prevent that, so it is not used.

In the viewport and on document sheets
([ADR 0057](decisions/0057-drawing-dimensions.md)), a plane with at least
16 inner wires can instead use a sweep over OCCT's sampled boundary. The
sweep inserts no extra vertices. OCCT legalizes the interior diagonals.
The adapter checks every boundary link once and each interior link twice.
For the viewport it also checks triangle orientation at display precision.
On failure it clears the triangulations and retries with Watson. Curved
faces and sparsely perforated planes keep their usual algorithms. The same rules apply to accepted and preview scenes.

Three things about `BRepMesh_IncrementalMesh` that the adapter depends on,
measured on 7.9.3.

**It polls the progress indicator.** A six-faced box asked for 32 user-break
checks. This is the opposite of `BRepPrimAPI_MakePrism`, which polls zero
times, so tessellation can be stopped partway rather than only between
operations. Worth knowing before assuming the whole family behaves alike.

**The triangulation carries no normals.** `Poly_Triangulation::HasNormals()`
is false for every face of a freshly meshed prism, so the adapter computes
them: a node's normal is the average of the triangles meeting at it inside its
own face, which is exact for a plane and smooth across a cylinder.

**Orientation is not applied for you.** Five of a prism's six faces come back
`TopAbs_REVERSED`, and the top cap has a non-identity location. A caller that
took the stored winding at face value would light most of the solid inside out
and put one face in the wrong place. The adapter swaps the winding and negates
the normals of reversed faces, and transforms every node by its face's
location.

## A tessellation must not inherit the previous tessellation

Open CASCADE keeps triangulation on the shape. That is not only an internal
cache: it changes the answer. On a half-cylinder, a coarse request made after a
fine one reused the fine mesh and returned 632 triangles, while the same coarse
request on a fresh shape returned 28. Since tessellation parameters participate
in FerriteCAD's mesh cache key, serving those two different answers under one
key would be a correctness bug.

The bridge therefore calls `BRepTools::Clean` before every meshing pass. Each
tessellation runs in a single pass into a bridge-owned result handle that Rust
copies and releases, and a permanent curved-profile regression compares
`fine → coarse` with `coarse on a fresh shape`, including positions, normals
and indices.

The bridge also cleans on every exit path (including errors and cancellation)
after packing the mesh into its result vectors. Raw OCCT behaviour without that
cleanup is surprising: even though `BinTools::Write` is asked for no triangles
and no normals, a prism's payload before and after meshing has the same length
and a different checksum. A mesh-free `BRepBuilderAPI_Copy` did not help; with
`copyMesh` off it produced a payload twice the size and was still unstable.
Cleaning the original shape does: a regression test now requires byte-identical
B-Rep before and after drawing, so transient rendering state cannot leak into
persistence.

## A shape-set index is not a name

The obvious way to point at a face inside a cached B-Rep is `BinTools_ShapeSet`:
it hands out an index per shape, `Index()` looks one up and `Shape()` gives it
back. It does not work, and the way it fails is silent.

`Index()` strips the location. The top cap of a prism is the bottom cap with a
translation – the two share a `TShape` – so both resolve to the same index.
Measured on OCCT 7.9.3: the located form returns 0, meaning not found, and the
form with its location stripped returns exactly the bottom cap's index. A
reference to the top face would have resolved to the bottom one, which is the
retargeting the whole naming design exists to prevent.

What the bridge does instead is write the wanted sub-shapes down. An archive is
a compound built deliberately – the shape first, then each named sub-shape in
the order asked for – and a *slot* is a position in that list. It is an
internal index of a blob we wrote, not a traversal index of geometry, and it
means nothing outside the blob it came with. After a round trip each slot
returns a face that is `IsSame` a face of the restored solid, with the same
area, and six names come back as six distinct faces.

An archive carries a different magic from a plain blob. Reading one as the
other would hand back the compound instead of the solid, or find no sub-shape
table, and both are wrong quietly.

## Open CASCADE 8.0 changed things the adapter uses

The bridge compiles against 7.9 and 8.0 alike, because a contributor's
installed Open CASCADE is not necessarily the pinned one. Three changes in 8.0
required care, all found by compiling the bridge against the pinned headers:

- `Standard_Failure` was reparented from `Standard_Transient` to
  `std::exception`. `DynamicType()` is gone and `GetMessageString()` is
  deprecated in favour of `what()`. The bridge selects on `OCC_VERSION_HEX`.
  Note the ordering consequence: `Standard_Failure` is now caught by a
  `catch (const std::exception&)`, so the more specific handler must come
  first – it does.
- `Standard_Boolean`, `Standard_True` and `Standard_False` are deprecated in
  favour of `bool`, `true` and `false`, which are the same types on 7.9.
- `TopTools_ListOfShape` moved to a deprecated alias header;
  `NCollection_List<TopoDS_Shape>` is the spelling that works on both.

Checking this does not need a full build. Extracting the pinned source archive
and running `clang++ -fsyntax-only` with every header directory on the include
path answers the question in a minute, where a pin workflow run costs the best
part of an hour. `OCC_VERSION_HEX` has to be defined for that check –
`Standard_Version.hxx` is generated by CMake and absent from the source tree,
so a stub supplying the pinned version numbers is needed, and an empty stub
silently selects the wrong branch.

## FFI boundary

The Rust side never sees an OCCT type. The first adapter is a flat `extern "C"`
C++17 shim. Its surface is deliberately composed of DTOs plus opaque owned
handles, so it can later be implemented by an out-of-process worker without
changing `cad-kernel`:

- no OCCT handle, exception type or container appears in the bridge header;
- every wrapper entry point catches `Standard_Failure` and every other C++
  exception, translating it into a structured adapter error before returning a
  status code; every exported entry point is `noexcept`;
- every OCCT object crossing the boundary is an opaque pointer with an explicit
  destructor function;
- long operations take a cancellation token and a progress callback;
- tolerances are passed explicitly, never left to a kernel default.

This boundary is chosen over `cxx` because OCCT's API is built on `Handle<T>`,
exceptions and non-movable types; `cxx` would still need an opaque wrapper for
every meaningful operation. The C ABI makes ownership, errors, progress and
future IPC explicit rather than hiding them behind generated glue.

## Packaging

The OCCT notice and full LGPL-2.1 text still ship in every package. Replacing
OCCT now requires rebuilding FerriteCAD against the pinned source. Materials
for relinking distributed binaries under LGPL-2.1 section 6 are not yet provided;
this is recorded in [`THIRD_PARTY_LICENSES.md`](../THIRD_PARTY_LICENSES.md).

## CI suites

`ci.yml` runs `cargo test --workspace` in the stub build on all three platforms.
`runtime-layout.yml` reuses its pinned native builds for two complete workspace
runs: OCCT without the solver, then `--all-features` with OCCT and PlaneGCS.
`occt-pin.yml` runs those same suites automatically. Native runs include ignored
process entry points and the catalog timing test with `--include-ignored`.
Missing required OCCT, PlaneGCS or GPU dependencies fail in the shared test helper;
there are no gates on individual test names, execution markers or pass counts.
The independent FBX reader, documented CLI recipes and packaging checks still run.
