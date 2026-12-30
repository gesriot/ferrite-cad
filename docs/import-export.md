# Import and export

The editable model lives in a [native document](file-format.md). Import places
a STEP scene and its source bytes in that document. Export rebuilds from a
document snapshot and writes a separate file. The exchange files carry the result
without a parametric feature history.

## Import STEP

```sh
ferritecad import-step assembly.step -o assembly.fcad --json
```

You can also [import directly in the window](window.md#import-a-step-part).
Moving or removing the original STEP file does not break reopening or export.

To drill or round a part, [start a Body from its occurrence](step-bodies.md).
Use `--as-bodies` for all usable parts. Each converted occurrence appears
once in the scene and STEP export, with the changes made to its Body.
The other placements remain in the scene with an explanation for each.

The import job reads the source once. The Open CASCADE XDE reader consumes the
same bytes whose length and BLAKE3 hash are recorded. A successful import
stores those bytes, its importer identity, source basename, STEP schema, unit,
definitions, placements, local transforms, names, colours and diagnostics.
The import object's default name is the filename stem, with `Imported` as a
fallback. Use `--name` to override it. The parts keep their names. The STEP
unit is the source declaration. The model uses millimetres.

An imported source UUID and a definition key identify a part. A key is local
to one source. Repeated placements share their definition and have their own
occurrence identities. Equal names or equal geometry do not establish identity.
A scene the reader cannot identify unambiguously can be refused. Importing
independently creates new document and source IDs.

| CLI exit | What is on disk | What to inspect |
| ---: | --- | --- |
| 0 | New native document | No reader diagnostics. |
| 4 | New native document | Ordered findings. Review their stages, severities, entities and messages. |
| 5 | No new document | The reader rejected the source. JSON includes the read facts and findings. |
| 2 | No publication | Input, kernel, I/O or destination failure. |

The job writes a temporary document beside its destination, closes SQLite
and checks the destination again before publication. It refuses aliases of
the source, including a hard link to it. Use `--force` to replace an existing
destination. Cancellation before publication discards the pending output.
A blocking native read can finish before the job observes cancellation.

## Export STEP

```sh
ferritecad export-step model.fcad -o model.step --json
```

In the window choose **Export STEP…** beside the mesh exports. The suggested
filename uses the document name with a `.step` extension. The background job
reads the accepted version, including unsaved edits. Check the Export section
for the result and the reasons for any omissions. Use **Cancel export** to
stop a running job.

Use STEP AP214 for exact solid geometry. Each shown Body is one named
product, even if a cut left several separate solids. Equal names stay
separate. A saved history rollback exports the selected result. Imported
assemblies retain their hierarchy, placements, names and colours. The file
uses the document length unit, or the original recognised length unit for
a standalone STEP import.

Exit 0 means all products were written. Exit 6 means a file was published
with omissions. Check the list before sending it for manufacture. A failed
Body's repair preview, an empty Body and a suppressed result without a shape
are left out. If nothing remains, the file has an empty data section.

Use `--force` to replace a destination. The source and its aliases are
protected. A cancelled export discards its temporary output. A native transfer
can finish before cancellation is observed. The header uses the document
modification time and FerriteCAD version. It contains no local path, user
or host name. See [the STEP export decision](decisions/0042-step-export.md).

## Export 3MF

Choose **File → Export 3MF…** and check the parts to print. The window
starts with all solid definitions selected. Selecting a STEP part includes
every placement of that definition. **Open in slicer** starts unchecked.
Check it to ask the system to open the saved file in its default 3MF app.

```sh
ferritecad export-3mf assembly.fcad -o assembly.3mf
ferritecad export-3mf box.fcad --solid Box --solid Lid -o kit.3mf --json
```

The package uses millimetres, including for inch documents. Each selected
Body keeps its name and assigned material. A STEP assembly uses components
with local placements and shares one mesh across repeats. Base materials
carry sRGB display colours. A STEP occurrence with a different colour keeps
that override in `fcad:displaycolor` metadata. Slicers that ignore this
metadata display the shared mesh colour.

A missing, open, degenerate or inconsistently wound mesh stops the export
and names the part. Each closed shell must face out of the solid, including
into any cavity. Cancellation before publication leaves the old file intact.
The stored ZIP uses a fixed date and has a 4 GiB limit.

For both **3MF** and **STL**, choose **Draft** (0.1 mm), **Normal** (0.01 mm)
or **Fine** (0.002 mm). The count includes all selected placements.
**Custom accuracy** lets you set linear and angular deflection separately.
Smaller values typically add triangles on curved surfaces.

## Export STL

```sh
ferritecad export-stl assembly.fcad --solid BODY_ID -o part.stl --json
ferritecad export-stl box.fcad --solid Box --solid Lid --separate -o .
ferritecad export-stl box.fcad --solid Box --solid Lid --combined -o kit.stl
```

Select native Bodies by UUID or unambiguous name. A single Body can be
selected implicitly. Repeat `--solid` and choose a layout for several Bodies.
Use STEP or FBX for an imported hierarchy.

In **Export STL…**, hover over a row to locate a Body, then check the
Bodies to include. **Separate files by body name** writes to an existing
folder. Unsafe filename characters become underscores and repeated names
get suffixes such as `Lid (2).stl`. Choose a folder with unused names.
The CLI can replace files with `--force`. Each file is published atomically.
A later write failure or cancellation can leave earlier files in place.

**One combined STL** writes all selected triangles to one file in their
model positions, without joining solids. The window asks before replacing
that file. For multiple Bodies, JSON lists the selected `bodies` and published `files`. The
original `body_id` and `body_name` identify the first selection. Triangle
and byte counts cover the entire export. Window exports use an
accepted snapshot from the active tab, including edits still awaiting Save.
The [document session decision](decisions/0005-document-session.md) describes
how the export keeps that version available while the user continues editing.

STL contains tessellated triangles in millimetres. The file carries no model
unit declaration, object names, hierarchy or stable topology references. The
default linear deflection is 0.01 mm and the angular deflection is 0.5 rad.
Use `--linear-deflection` and `--angular-deflection` to set mesh tolerances.
Document display units do not scale the mesh.

A complete result reports the Body, number of triangles and bytes published.
If the selected Body is degraded or has no exportable shape, the CLI exits 6,
names the omitted Body and writes no STL. A failed feature's fallback display
geometry is never written. A saved history rollback marker, however, selects
that accepted history result for export. See [body history](document-session.md).

## Export FBX

```sh
ferritecad export-fbx assembly.fcad -o assembly.fbx --json
```

The CLI and **Export FBX…** in the window rebuild the document and write FBX
7.4 ASCII. Each definition has one shared geometry wherever possible. Each
placement has a model node in its parent hierarchy and a local transform.
Coordinates use metres, Y up, with the mapping
`(x, y, z) → (x, z, -y) / 1000` from model millimetres. Rotations preserve
handedness. Material colours and recorded placement transforms travel with the
scene. Repeating the same export introduces no random IDs or timestamps.

`FerriteCADDefinitionId` identifies a native Body or a source and definition.
`FerriteCADOccurrenceId` identifies a placement. A file-local node key in an
omission report addresses a node in that export. It is unsuitable as a durable
document reference. Identity properties can only describe identities the source
actually recorded. See the [independent reader measurements](measurements/) for
the observed behaviour on downstream import and reimport.

A partial FBX is a published file. An omitted definition keeps its node and
placements without geometry. The file carries omission properties. The report
names the affected source, finding, refusal and every affected node key.
A degraded Body can be omitted even if its last usable shape is still visible
in the window. The CLI exits 6 on partial publication. An operational failure
refuses publication instead.

Both export commands protect the input document even with `--force`. Check a
[structured response](cli-json-v1.md) before treating a destination as complete.
Failure to deliver the report after publication can leave the file on disk.
