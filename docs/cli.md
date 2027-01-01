# Command-line reference

Use `ferritecad --help` for the installed commands. Each command accepts
`--help` for its arguments. Paths below are positional unless introduced by
a flag. `-o` is short for `--output`. The optional `--json` flag belongs to
the individual command. See the [JSON v1 contract](cli-json-v1.md) for result
fields, error kinds and exit codes.

All commands run without a window or GPU. A stub build can work with stored
document data. Geometry operations need Open CASCADE (OCCT). Solving stored
sketch constraints also needs PlaneGCS. Neither native dependency is needed
to read stored curve identities or edit an independent copy of a checkpoint.
A geometry refusal identifies the affected operation. The CLI never substitutes
a neighbouring face or edge for an unresolved reference. The window and CLI use
the [same modelling and publication rules](decisions/0021-window-and-cli-parity.md).

## Create a document

### Basic shapes

`ferritecad create-shape SHAPE SIZES... -o PATH [--unit UNIT] [--x X] [--y Y] [--json]`

| Shape | Sizes in order |
| --- | --- |
| box | length, width, height |
| cylinder, cone | radius, height |
| sphere | radius |
| torus | major radius, tube radius (smaller than the major radius) |

For example, `ferritecad create-shape box 40 30 20 -o block.fcad` creates a
dimensioned profile and a blind extrusion. The point defaults to (0, 0)
on XY and locates the base corner of the box or the centre of a round
shape or its base. Plain numbers use the display unit (default mm).
Quote length expressions such as `"2 * 5 mm"`. OCCT and PlaneGCS are required.

To work on a copy, supply `--source PATH --expect-version HASH` with the
content version from `inspect --json`. Numbers then use the source units
and dimensions can refer to its parameters. Optionally select a datum with
`--plane UUID` or a planar face with `--face REFERENCE` from
`rebuild --cold --json`. On a face, `--operation add` joins material and
`--operation cut` removes it. The default is `new`. Output must be a new file.
JSON v1 reports the destination, document ID, content version and rebuild.

### Create

`ferritecad create PATH [--length-unit UNIT] [--angle-unit UNIT] [--sample] [--size WIDTH DEPTH HEIGHT] [--json]`

Create an empty document or, with `--sample`, an XY plate. The three sample
dimensions are positive millimetres regardless of the display units. The
defaults for display are mm and deg. Creation needs no kernel or solver.
It refuses invalid dimensions or units and an occupied destination.
The window's New command also creates documents.

### Create a polygon extrusion

`ferritecad create-sketch-extrude REQUEST -o PATH [--json]`

Read a JSON file with `request_version: 1`, `points_mm` (ordered XY vertex
pairs) and positive `height_mm`. Create a closed Line sketch, a blind Extrude
and a Body in a new document. Use 3 to 256 distinct vertices, with implicit
closure. Adjacent edges cannot backtrack, and the boundary cannot cross itself.
Coordinate magnitudes and height must fit within 1,000,000 mm. OCCT checks the
solid. An invalid polygon, height or occupied destination refuses publication.

### Create a circle extrusion

`ferritecad create-circle-extrude REQUEST -o PATH [--json]`

Read `schema_version: 1`, `center_mm: [x,y]`, `radius_mm` and `height_mm`.
Create a circular sketch and extrude it into a solid. OCCT is required.
A nonpositive radius or height refuses creation. The centre coordinates,
radius and height must fit within 1,000,000 mm.

### Create an annular extrusion

`ferritecad create-annular-extrude REQUEST -o PATH [--json]`

Read `schema_version: 1`, `center_mm`, `outer_radius_mm`, `inner_radius_mm`
and `height_mm`. Create two concentric circles and extrude the region between
them. The inner radius must be positive. The wall must be at least 0.001 mm thick.
A bad ring, nonpositive height or OCCT failure refuses publication.

### Create a polygon revolution

`ferritecad create-sketch-revolve REQUEST -o PATH [--json]`

Read `points_mm` on XY and `axis: "sketch_y"`. Version 1 uses
`request_version: 1` and `angle: "full_turn"`. Version 2 uses
`request_version: 2` and `extent: {"kind":"full_turn"}` or
`{"kind":"angle","degrees":137.5}`. The partial angle ranges from 0.01 to
359.99 degrees. The polygon can meet the axis. OCCT checks that the sweep
produces a valid solid. For a different axis, use a generic edit.

All four sketch templates read a JSON object of at most 65,536 bytes. They
refuse unsupported versions and unknown fields, create fresh object identities
and require a new output path. They do not need PlaneGCS. In the window draw
the profile in [sketch mode](sketch-mode.md) and use the
[Extrude or Revolve command](extrude-and-revolve.md).

## Edit

[Project a plate edge into a sketch](projected-edges.md) with `edit`
and inspect its reference with `inspect --json`.

`ferritecad edit SOURCE --expect-version HASH --request REQUEST -o COPY [--json]`

Read a source document and a JSON request file (up to 1 MiB). Use the full
`content_version` from inspection. The request contains `request_version: 1`
and ordered `changes`. The copy keeps the model's identities. A stale version,
invalid graph or newly unbuildable feature refuses the whole request. The
source and any existing destination are protected. OCCT is required. A
constrained sketch that needs solving also requires PlaneGCS.

The window sends the same types of changes from its sketch and feature editors,
parameter table, and tree commands. It keeps accepted versions in the active
document session. See [edit transactions](edit-transactions.md) for units,
selectors, curve and constraint changes, suppression, removal and rollback.
See [patterns and mirrors](patterns.md) for repeating a tool or a whole Body.
Fit two bodies together with [Lip and groove](lip-and-groove.md).
Latch a wall with a [Snap fit](snap-fit.md).
Make [grids and finger joints](grids-and-joints.md) on flat plates.
Use [Shell](shell.md#edit-requests) to grow a wall inward or outward and choose openings.
Use [Draft](draft.md#edit-requests) to taper faces about a neutral plane.
Use [Loft](loft.md#edit-requests) to join a series of closed sections.
Use [Combine](combine-bodies.md) to add, cut or intersect existing Bodies.
Use [Sweep](sweep-path.md) to move a section along a planar chain.
Use [Helix](helix.md#edit-requests) to turn a section while advancing along an axis.

### Assign a material

Send a change such as
`{"kind":"set_material","object":"BODY_UUID","material":{"name":"Steel","density_kg_m3":7850}}`.
Replace `BODY_UUID` with the Body ID from `inspect --json`.
Use `"material":null` to clear the assignment. Run `rebuild SOURCE --cold`
on the edited file for the mass, centre and moments of inertia.

## Read a document

### Inspect

`ferritecad inspect SOURCE [--json]`

Read a pinned snapshot. Read-only commands refuse a WAL-mode file or adjacent
SQLite WAL or shared-memory sidecars, including at a symlink's resolved target.
If SQLite needs to recover a hot journal, the command refuses to open the file.
Text shows metadata, objects, dependencies and available topology names.
JSON exposes the content version, saved features,
expression slots and other edit addresses. Native rebuild facts are available
when the kernel can evaluate them. Inspection can still report stored data
on a stub build. An unreadable file or invalid object payload refuses opening.
In the window, the tree, selection inspector and editors expose parts of the
same model. Use the CLI for its complete structured inventory.

### Validate

`ferritecad validate SOURCE [--json]`

Check stored consistency, including missing dependency edges, payload hashes
and the integrity of embedded sources. An invalid CBOR envelope can prevent
reading the model altogether. A successful validation applies to that snapshot;
a later export opens its own snapshot.
A completed check exits 1 for errors and 0 for warnings alone. Failure to open
or finish checking is an execution error. Validation opens the file read-only,
does not repair it, and needs neither OCCT nor PlaneGCS. The window has no
standalone equivalent to this report.

### Dump graph

`ferritecad dump-graph SOURCE [--format text|dot]`

Read objects and dependencies without a kernel. Text lists evaluation order
and the dependencies each object needs, with a row for every stored role.
A cycle refuses the text report. DOT writes Graphviz source to stdout, drawing
arrows from dependency to dependent. It can show a cycle. No JSON mode or
window command produces this listing.

### Rebuild

`ferritecad rebuild SOURCE --cold [--json]`

Recompute from the model in a new kernel session, without a geometry cache.
The flag is required. The text report gives results and failures by object.
A sketch can have a drawing and a reason it gives no profile. A consumer of
that profile can fail. Failure to build all objects produces a nonzero exit.
The command needs OCCT and, for constrained sketches, PlaneGCS. It does not
save changes. JSON includes the report, solid counts,
[fillet radii](fillets-and-chamfers.md#variable-radius), [hole](holes.md) dimensions,
[Draft](draft.md) settings, [Loft](loft.md) sections, [Sweep](sweep-path.md) paths and [Helix](helix.md) inputs.
The JSON [measurements](cli-json-v1.md#measurements) include body dimensions
and properties of named faces, edges and vertices in document units. The
window rebuilds during open and edit. This cold report is CLI-only.

### Measure between two elements

`ferritecad measure SOURCE FIRST SECOND [--json]`

Run `ferritecad rebuild SOURCE --cold --json` and take two `reference`
strings from `result.measurements`. Use a body, a named face, edge or
vertex in its `entities`, or a STEP placement in `occurrences`. To select
a part of a STEP placement, append `:face:1`, `:edge:1` or `:vertex:1`
for the first partition of that kind. These numbers start at one and
apply only to the current reading of the source.

The command reports the shortest distance, two closest points and the
change in X, Y and Z from the first to the second, in document units.
For two holes it also reports their axis spacing. For two planes it
reports their separation or the smaller angle between them. See
[reading rules](decisions/0045-measure-between.md) and
[JSON fields](cli-json-v1.md#measurements). The command reads the
document without saving or updating its cache.

### Print topology

`ferritecad print-topology SOURCE`

Cold rebuild with OCCT and print derived names with producing feature, kind,
digest, cardinality and derivation. Constrained sketches need PlaneGCS.
An incomplete rebuild exits nonzero. Use the report to construct a semantic
reference for an edit. The window can pick geometry but does not print the
derivation listing. Output is text.

### Clear cache

`ferritecad clear-cache SOURCE`

Read the document to identify its disposable sidecar, then discard the cache.
An absent cache is a successful no-op. Opening or filesystem errors refuse the
operation. No kernel is needed. This operation has no JSON mode or equivalent
window command.

## Exchange

### Import STEP

`ferritecad import-step SOURCE -o PATH [--name NAME] [--as-bodies] [--force] [--json]`

Read a STEP file with OCCT and publish a new document containing the bytes
and the projected scene. No solver is needed. Reader rejection leaves no
output. A published document with reader diagnostics exits 4. An existing
destination requires explicit replacement. The window can open the resulting
document and its embedded STEP scene or [read a STEP file](window.md#import-a-step-part)
directly.

Use `--as-bodies` to start a separate Body at each usable placement. Other
parts stay in the scene. The command lists them with reasons and exits 4.
Use [edit](step-bodies.md) to add a STEP file to an existing model or
convert selected occurrences later.

### Export 3MF

`ferritecad export-3mf SOURCE -o OUTPUT [--solid BODY]... [--linear-deflection MM] [--angular-deflection RAD] [--force] [--json]`

Write all solids to one [3MF file](import-export.md#export-3mf).
Repeat `--solid` to select a subset by unique name, native UUID or STEP
definition key. If several STEP files use the same key, choose the
`source-uuid/key` shown in the error. Use `--force` to replace an existing file.

### Export STL

`ferritecad export-stl SOURCE -o OUTPUT [--solid BODY]... [--separate | --combined] [--linear-deflection MM] [--angular-deflection RAD] [--force] [--json]`

Write binary STL in millimetres. Select by unambiguous name or UUID.
A single Body can be selected implicitly. For multiple selections, choose
`--separate` with an existing folder or `--combined` with a file path.
See [STL export](import-export.md#export-stl) for examples and file names.

### Import a sketch outline

`ferritecad import-outline FILE -o OUTPUT [--document SOURCE [--sketch UUID]] [--layer NAME] [--join-mm MM] [--scale FACTOR] [--rotate DEGREES] [--at X Y] [--json]`

Start a new XY sketch from a text DXF or SVG file. With `--document`,
add the sketch to a copy of SOURCE. Supply a sketch ID from `inspect`
to append to that sketch instead. OUTPUT must be a new file.
For example, `ferritecad import-outline seal.svg --scale 2 --rotate 90 --at 15 -3 -o seal.fcad`
doubles the drawing, turns it counterclockwise and places its origin at
(15, -3) mm. Open the sketch to repair any reported crossings before
extruding. Repeating the command inserts a separate copy.

Use `--join-mm 0.01` to join free ends up to 0.01 mm apart after scaling.
The default is 0.1% of the larger drawing dimension, up to 0.02 mm.
Use `--join-mm 0` to keep only the original numerical snap of 0.0000001 mm.
The JSON result includes the effective `join_mm`, the number of repaired
ends in `joined_ends`, the largest repaired distance in `largest_gap_mm`
and the number of free ends in `open_ends`. Check `notices` for branches
and intersections even if there are no open ends.
See [outline units and limits](decisions/0059-sketch-outline-import.md).

### Export DXF

`ferritecad export-dxf SOURCE --sketch UUID -o CONTOUR.dxf [--force] [--json]`

`ferritecad export-dxf SOURCE --feature UUID --face DIGEST -o FACE.dxf [--force] [--json]`

Use a sketch ID from `inspect --json`. For a face, run
`ferritecad print-topology SOURCE`. Take the UUID from the feature heading
and the digest of a `kind=face` entry with `entities=1` under that heading.
The entry's producer may be an earlier feature that created the face.
In the window, open **File** → **Export DXF** and choose a
sketch or the selected face. Pick the face in the viewport first.

The DXF uses the document length unit. Coordinates are local to the solved
sketch or the outward-facing plane of the selected face. The face frame
uses the projection of the world origin onto that plane and the projected
world X direction (Y when X is normal to the plane). Holes are included.
Construction geometry and isolated points are skipped.

Each chain of lines and circular arcs is a lightweight polyline with a shared vertex at each join,
including the closing segment. Circular arcs keep their signed bulge.
Full circles use circle entities. Each ellipse or elliptical arc uses
an ELLIPSE entity with an axis vector, radius ratio and parameter range.
Open sketch paths stay open. At a branch
each arm ends at the joint. Face boundaries must close.

Splines use chords within 0.01 mm for cutters that accept lines and arcs.
Sketch subdivision bounds each cubic by its control hull. Trimmed face
edges use deflection-controlled sampling on each smooth interval. Both
reserve half the tolerance for joining endpoints. The output is independent
of display zoom and mesh quality.

### Save and dimension a drawing

Run `ferritecad drawing create part.fcad -o sheet.fcad --auto --title Plate`
to add a sheet to a new copy. Options include `--sheet A4`, `--scale 1:1`,
`--view front,top,right,isometric` and repeated `--body ID`. Auto adds
overall sizes, walls, steps, diameters, corner radii, 45° chamfers,
bore locations, depths and thread lengths. It groups matching holes
by pitch or bolt circle when possible. Omit it for an empty set of
dimensions. Read any fit changes and review messages in the command
output before releasing the drawing.

New metric sheets use first angle. Use `--projection A` for third angle
(the inch default) or `--projection E` for first angle. The paper and
scale default to `auto`. Fix either one independently or set it back to
`auto` with `drawing revise`.

`ferritecad drawing revise sheet.fcad -o cut.fcad --section top:v:15 --conditions "ISO 2768-m  Ra 3,2"`

The section line runs vertically through x = 15 mm in Top. Use
`front:h:8` for a horizontal line at z = 8 mm in Front, or `none` to
remove the cut. The coordinate is in model millimetres. Choose a
transverse plane for ribs and fasteners. All cut material is hatched.
Use `--add-view right` to add an absent view.

Export lists the dimension numbers. For example, use
`ferritecad drawing revise cut.fcad -o fitted.fcad --dimension 1 --tolerance H7 --text REF`.
Other tolerance forms include `±0.05` and `+0.02/-0.01` in display units.
Use `--note "Deburr" --leader 80 60 105 45` for a free note with the
tip at (80, 60) and text at (105, 45) in paper millimetres.

Take edge or cylindrical face references from the measurements in
`ferritecad rebuild sheet.fcad --cold --json`. Use the complete reference,
including its body, displayed feature and name digest.

`ferritecad drawing add sheet.fcad -o dimensioned.fcad --view top --kind diameter --at 80 20 REFERENCE`

Use one edge for `length`, a circular edge or cylindrical wall for
`diameter` or `radius`, and one or more matching bore walls for `hole`.
For `distance` or `angle`, give two references separated by a space.
Use a view showing the angle, parallel lines or the two centres.
Coordinates are in sheet millimetres from the upper left.

`ferritecad drawing export dimensioned.fcad -o print.pdf` rebuilds the
part and writes the sheet. Use an SVG destination for the same lines.
Use `--force` to replace an existing export. A lost reference prints
**? MISSING** and returns exit code 6. Check the marks before printing
at actual size.

### Export a drawing

`ferritecad export-drawing SOURCE -o SHEET.svg [--body ID] [--view front,top,right,isometric] [--scale 1:2] [--sheet A4] [--no-hidden] [--no-smooth] [--force] [--json]`

For a half-size print of a plate, run
`ferritecad export-drawing plate.fcad -o plate.svg --view top --scale 1:2`.
Print at 100% to keep the size. A 60 × 40 mm plate measures 30 × 20 mm
on the sheet.

The defaults are all four views, all available bodies and remaining STEP
imports, a 1:1 scale and landscape A4. Repeat `--body` with IDs from
`inspect --json` to draw a subset. Repeat `--view` or use a comma-separated
list. Use A3 or A2 for larger drawings. If the drawing does not fit, choose
a smaller scale or fewer views. The command keeps your chosen scale.

Solid strokes show visible edges and dashed strokes show hidden edges.
Use `--no-hidden` to hide the latter or `--no-smooth` to omit tangent
edges on blends. Long and short dashes mark cylinder axes. Curves use
short straight segments. See [drawing views](decisions/0053-drawing-views.md)
for precision and placement. Use `--force` to replace an existing SVG.
The JSON result reports destination, bytes, sheet_mm, scale, view count,
`complete` and `omissions`. If a STEP definition has an incomplete mesh,
its occurrences are omitted. The command marks the sheet as incomplete,
lists the missing definitions and exits with code 6. If no geometry
remains or a native body fails, no sheet is written.

### Export STEP

`ferritecad export-step SOURCE -o MODEL [--force] [--json]`

Write all shown Bodies and imported assemblies as exact STEP AP214 geometry.
The file declares its length unit. A partial export exits 6 and lists the
omitted Bodies. Use `--force` to replace an existing file. The source document
cannot be a destination.

### Export FBX

`ferritecad export-fbx SOURCE -o MODEL [--force] [--json]`

Write the whole scene as FBX 7.4 ASCII. The model retains definition sharing,
local placement transforms and hierarchy. A partial export exits 6 with the
published file and identified omissions. Unsafe destinations and operational
failures refuse publication. Export FBX in the window uses the same export
job. All three formats need OCCT and need PlaneGCS for geometry that depends
on a constrained sketch. See [import and export](import-export.md).

## Recover window work

### List recovery records

`ferritecad list-recovery [--recovery-dir DIR] [--json]`

Read the recovery folder and list recoverable and refused records. Records
belonging to running windows contribute only to the active count. An unreadable
store can prevent listing. No model rebuild or kernel is involved.

### Extract a record

`ferritecad extract-recovery RECORD -o COPY [--recovery-dir DIR] [--json]`

Copy a recorded model to a new file with its identities intact. Active,
damaged or missing records and existing destinations refuse extraction. The
record remains in the store. The window's Recover command opens a recovered
document for saving. Both recovery commands work without OCCT or PlaneGCS.
See [crash recovery](document-crash-recovery.md).

## Work with named checkpoints

These commands read the document's stored checkpoint images without a geometry
kernel or solver. The window's Checkpoints panel manages the active session.
CLI writes always publish a new document and protect the source and existing
destination. A missing ID, invalid image or version mismatch refuses the
operation that needs it. See [named checkpoints](named-document-checkpoints.md).

### List checkpoints

`ferritecad list-checkpoints SOURCE [--json]`

Report the current content version and the ID, name, time, size and current-model
match of each checkpoint. Listing is read-only.

### Create a checkpoint

`ferritecad create-checkpoint SOURCE --name NAME --expect-version HASH -o COPY [--json]`

Publish the source model and its checkpoint list in a copy with a new snapshot
of the current model. An invalid name or a full checkpoint store refuses
creation. Names can repeat.

### Delete a checkpoint

`ferritecad delete-checkpoint SOURCE --checkpoint ID --expect-version HASH -o COPY [--json]`

Publish a copy with the named checkpoint removed. Other checkpoints remain.

### Extract a checkpoint

`ferritecad extract-checkpoint SOURCE --checkpoint ID -o COPY [--expect-version HASH] [--json]`

Extract the selected checkpoint model with its original identities. The optional
version guards which source is being read. The copy can be opened independently.

## First steps on the command line

After [building the CLI](../README.md#build-for-use), run this Python 3
block from the repository root. It calls `create --sample`, `inspect --json`,
`validate`, `rebuild --cold` and `export-stl`, then reads the binary STL to check
its size and dimensions. Results remain in the printed temporary directory.
Set `FERRITECAD` to an absolute binary path to use another build.

```python
# CLI_PLATE_RECIPE
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile

cli = Path(os.environ.get("FERRITECAD", "target/release/ferritecad")).resolve()
root = Path(tempfile.mkdtemp(prefix="ferritecad-first-steps-"))
source, output = root / "plate.fcad", root / "plate.stl"

def run(*args):
    result = subprocess.run([str(cli), *map(str, args)], capture_output=True, text=True)
    if result.returncode != 0:
        raise RuntimeError((args, result.returncode, result.stdout, result.stderr))
    return result.stdout

run("create", source, "--sample", "--size", 60, 40, 10)
before = source.read_bytes()
reading = json.loads(run("inspect", source, "--json"))
assert reading["schema_version"] == 1 and reading["operation"] == "inspect"
assert reading["ok"] and len(reading["result"]["bodies"]) == 1
body = reading["result"]["bodies"][0]["body_id"]
print(run("validate", source), end="")
print(run("rebuild", source, "--cold"), end="")
print(run("export-stl", source, "--solid", body, "--output", output), end="")
data = output.read_bytes()
triangles, = struct.unpack_from("<I", data, 80)
assert triangles == 12 and len(data) == 84 + 50 * triangles == 684
vertices = [struct.unpack_from("<3f", data, 84 + 50*t + 12 + 12*v)
            for t in range(triangles) for v in range(3)]
assert [max(p[a] for p in vertices) - min(p[a] for p in vertices)
        for a in range(3)] == [60, 40, 10]
assert source.read_bytes() == before
print("CLI_PLATE_OK 12 triangles; 60 x 40 x 10 mm; files:", root)
```

The same result is checked with and without PlaneGCS because this sample has no sketch
constraints. A stub build cannot complete the rebuild or export. Validation
checks stored consistency. Rebuild separately to check geometry.

## Part sizes

Run `ferritecad sizes PART.fcad ACTION [--json]`. Edits create a new file.
List and CSV export read stored data without a kernel.

| Action | Result |
| --- | --- |
| `create M3 -o family.fcad` | Start with one row and a column for each parameter. |
| `list` | Read the active name and CSV. JSON includes the stored table. |
| `import sizes.csv [--active M4] -o family.fcad` | Replace the table. Keep the active name if present, otherwise use the first row. |
| `csv -o sizes.csv [--semicolon]` | Write UTF-8 CSV with a header. Semicolon output uses decimal commas. |
| `select M5 -o M5.fcad` | Rebuild one size as a single edit. |
| `remove -o plain.fcad` | Remove the table, keeping the active expressions and feature states. |
| `check` | Report each size, volume in mm³ and bounds in mm, or the failure. Exit 1 if any size failed. |
| `export stl -o folder [--size M3 --size M4] [--cancel-file STOP]` | Write one file per selected row to an existing folder. Omit the selection for all rows. Formats are `stl`, `3mf`, `step` and `pdf`. |

For a part with length parameters `bore` and `outside`, try this spreadsheet.

```csv
Size;bore;outside
M3;3,2 mm;2 * bore
M4;4,3 mm;
M5;5,3 mm;10 mm
```

Columns after Size are parameter names or unique tree names followed by
` enabled`, such as `Boss1 enabled`. Use `enabled:UUID` when names coincide.
This identifier form always works. Feature cells accept `true` and `false`.
An empty field uses the
original input. A comma-separated file can quote a decimal comma.
Double quotes inside quoted fields. A UTF-8 BOM and trailing blank rows are
accepted. Repeated names and invalid cells refuse
the whole import. Use `check` for geometry before exporting.

An ordinary parameter edit writes the active row if the parameter has a
column. Other parameters are shared. Removing a column restores its original
input. Use `set_sizes` with the `table` from `list --json` in an edit request
to submit several changes together. The document owns the defaults.
Export checks names such as `family-M3.stl` before writing. Creating the
cancel file stops the batch at the next file boundary. Completed outputs stay
in place. A failed row is reported with its name and reason. The other rows
continue and the command exits 1 if any failed. Existing files are refused
before writing. PDF uses the stored sheet or the default views.
