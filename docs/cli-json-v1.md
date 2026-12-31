# CLI JSON v1

Pass `--json` to a [command](cli.md) that supports it. After argument parsing,
stdout contains one UTF-8 JSON object followed by a newline. Help and clap
usage errors are text. JSON paths must be representable as UTF-8. Read names
and paths as JSON strings, including escaped quotes and newlines. A relative
output path is relative to the process working directory. Check both the exit
code and the response before using an output file. The
[CLI contract decision](decisions/0021-window-and-cli-parity.md) explains why
partial publication and refusal have separate outcomes.

## Envelope

Every response has integer `schema_version: 1`, the command's hyphenated
`operation` name, and boolean `ok`. For `ok: true` read `result`. For
`ok: false` read `error`. Only the applicable field is present. IDs are UUID
strings. Content versions and source hashes are 64 hexadecimal digits.
Independent creates mint new IDs. Use the full version token from the source
you intend to edit. Separate commands open separate snapshots.

| Exit | Meaning after argument parsing |
| ---: | --- |
| 0 | Successful operation. Validation may have warnings. |
| 1 | Validation completed with errors. Read the successful result's diagnostics. |
| 2 | Execution failed. Read the error. An argument error also exits 2 and prints clap text. |
| 4 | STEP document published with reader diagnostics. Read the successful result. |
| 5 | STEP reader rejected the input. Read the error and its reader findings. |
| 6 | Incomplete export. FBX or STEP published a file. STL omitted the requested Body and wrote no file. Read the successful result. |
| 7 | Serialization or delivery of stdout failed. The report may be truncated or absent. Check the destination before retrying a write. |

### Errors

An error has `kind`, a human-readable `message`, and an ordered array of
`causes` strings. The kinds are `input`, `constraint`, `topology`, `kernel`,
`rendering`, `io`, `cancellation` and `unsupported`. Use structured fields
for control flow. Clients should accept additional fields.

A rebuild refusal names the operation and its settings in the document's
display units. The `message` gives each failure once, then lists dependent
objects together. Equal names are numbered in document order. The text CLI
prints `details` below the summary. The window uses the same summary and
expands **Details** on request. The `causes` array retains the error chain.

| Additional field | When present |
| --- | --- |
| `details` | For a refused rebuild, a string with one line per failed object (ID and original diagnostic), then each skipped ID and its root cause ID. |
| `rebuild` | An edit refused because of new rebuild failures can carry the complete report described below. |
| `constraint_conflict` | A typed edit conflict has `sketch_id` and `constraints`, each with `constraint_id` and the stored `rule`. Numeric conflict values use mm and degrees. |
| `code`, `step_read` | For a STEP reader rejection, `code` is `reader_rejected` and `step_read` contains the read facts below. An I/O or publication failure has no such reader outcome. |
| `recovery_refusal` | A refused recovery extraction may identify `active`, `busy`, `cancelled`, `damaged`, `mismatch`, `unlockable`, `not-found` or `unknown-version`. |

### Rebuild reports

`failed` lists objects with `id`, error `kind` and `message`. Each `skipped`
entry has an `id` and the root failure's `cause` UUID. Each `degraded_bodies`
entry has `id`, `rolled_back_to` (UUID or null) and `cause`. When any features
are suppressed, `suppressed` lists their UUIDs. This field is omitted when
empty. A report with per-object failures can accompany successful inspection or
a partial export. A document operation that did not rebuild can report null.

## Create and edit results

| Operation | Published result |
| --- | --- |
| `create` | `destination`, `document_id`, `rebuild`. Empty and sample creation require no rebuild and return null there. |
| `create-shape` | `destination`, `document_id`, `content_version`, and `rebuild`. A copy made with `--source` keeps the source document ID. |
| `create-sketch-extrude`, `create-circle-extrude`, `create-sketch-revolve` | `destination`, `document_id`, `rebuild` for the checked creation. |
| `create-annular-extrude` | The same fields plus `sketch_id`, `extrude_id`, `body_id`, `outer_curve_id` and `inner_curve_id` for the newly created objects and circles. |
| `edit` | `destination`, preserved `document_id`, the copy's complete `content_version`, and `rebuild`. [Trim and extend](edit-transactions.md#trim-and-extend) and [offset](edit-transactions.md#offset-a-chain) include `curve_edits` in request order. |

When present, `step_diagnostics` lists reader messages for new and
replacement files. Both `edit` and `import-step` include `remaining_parts`
when bulk conversion leaves parts in the scene. Each entry gives the
`occurrence`, `name` and `reason`.

Each `curve_edits` entry includes `sketch_id`, `sketch_name`, the original
`curve_id` and its `curve_label`. The two lists pair stable IDs with labels
from the same drawing state as the corresponding inspection.

- `removed_constraints` lists `{constraint_id, label}` entries in the original
  drawing order. Dimensions use the document's display units.
- `written_curves` lists `{curve_id, label}` entries for the resulting pieces
  and curves that lost a rule, in the order after this operation. Trimming
  `Circle 1` can produce `Arc 1` with the same ID.

The integer fields
`degrees_of_freedom_before` and `degrees_of_freedom_after` describe the
entire sketch. Other edit kinds add no entries. The field is omitted
for requests without trims, extensions or offsets. For an offset, the first
input curve identifies the chain and `written_curves` lists only the copy.

The version of a [request file](edit-transactions.md) is independent of this
response format. Obtain a created document's content version with inspection.

## Inspect

The snapshot has `document_id`, `content_version`, `display_units` (length and
angle symbols), `distance_unit` (`mm`), `rebuild`, and the arrays below. With
no kernel, `rebuild` is null. If native evaluation itself errors, stored facts
remain available with `rebuild: null` and `rebuild_error` carrying the ordinary
error fields. `rebuild_error` is omitted when absent.

| Array | Fields of each entry |
| --- | --- |
| `parameters` | `object` UUID, `name`, `dimension`, saved expression `source` and base `value`, and `dependents` (object UUIDs with a parameter dependency). |
| `expression_slots` | `object`, nullable `name`, tagged `slot`, `expression` with `source` and `value`, `dimension`, `display_value`, `display_unit`, and nullable `refusal` for numeric editing. Here lengths are mm and angles are degrees. |
| `step_parts` | One row per imported leaf placement. `import` (object UUID), `occurrence`, `definition`, `name` and nullable `feature_id` linking the placement to a [Body root](step-bodies.md). |
| `bodies` | Visible Bodies only. `body_id`, nullable `name`, ordered `history` UUIDs and an optional `rollback` feature UUID, omitted without a saved marker. |
| `features` | Extrudes only. `feature_id`, nullable `name`, `operation`, `profile_sketch_id`, `regions`, nullable `previous_feature_id`, tagged `end_condition` and boolean `reversed`. |
| `revolves` | `feature_id`, nullable `name` and `body_id`, `profile_sketch_id`, `regions`, nullable `plane_id`, `axis`, `axis_curve_id`, `extent`, `angle_deg`, `operation`, `profile`. |
| `fillets`, `chamfers` | `feature_id`, nullable `name`, `previous_feature_id`, `edges` (semantic references), saved `expression`, `display_value` and `display_unit`. The expression value is in mm. The display value is in the document's display length unit. Fillets also report `start` (vertex reference) and `end_radius` (`expression`, `display_value`, `display_unit`). Both are null for a constant radius. |
| `patterns` | `feature_id`, nullable `name`, `previous_feature_id`, `source`, `transform` (including placement and saved expressions), `instances`. Linear spacing and circular span also have `display_value` and `display_unit`. See [patterns and mirrors](patterns.md). |
| `holes` | `feature_id`, nullable `name`, `previous_feature_id`, `sketch`, main point count `points`, `reversed`, `diameter`, `extent` and `head`. Each dimension gives the source text in `expression`, base `value` in mm or radians, `display_value` and `display_unit`. See [holes](holes.md). |
| `drafts` | `feature_id`, nullable `name`, `previous_feature_id`, neutral `plane`, `reversed`, `face_count`, `faces` (semantic references including diagnostic IDs), angle `expression` (source and value in radians), `display_value` and `display_unit`. See [Draft](draft.md). |
| `splits` | `feature_id`, nullable `name`, `previous_feature_id`, `plane` and `side`. See [Split bodies](split-bodies.md). |
| `motions` | `feature_id`, nullable `name`, `kind`, nullable `previous_feature_id`, nullable `source` (Body or feature) and saved `motion`. See [Move and copy](move-bodies.md). |
| `combines` | `feature_id`, nullable `name`, `previous_feature_id`, tool Body IDs in `tools`, `operation` and `keep_tools`. See [Combine](combine-bodies.md). |
| `sweeps` | `feature_id`, nullable `name` and `previous_feature_id`, sketch IDs `profile` and `path`, `reversed` and `operation`. See [Sweep](sweep-path.md). |
| `helices` | `feature_id`, nullable `name` and `previous_feature_id`, sketch ID `profile`, `axis`, `pitch`, `turns`, `left_handed`, `reversed` and `operation`. Both quantities give `expression` (source and value), `display_value` and `display_unit`. Turns use an empty unit. See [Helix](helix.md). |
| `lofts` | `feature_id`, nullable `name` and `previous_feature_id`, ordered sketch IDs `profiles`, Boolean `ruled` and `operation`. See [Loft](loft.md). |
| `shells` | `feature_id`, nullable `name`, `previous_feature_id`, `direction` (`inward` or `outward`), `faces` (semantic references including their diagnostic IDs, empty for a closed cavity), saved thickness `expression`, `display_value` and `display_unit`. |
| `datum_planes` | `object`, nullable `name`, saved `definition` and nullable `computed`. A computed plane has vectors `origin`, `x_axis`, `normal`, each with `x`, `y`, `z`. |
| `sketches` | `sketch_id`, `plane_id`, nullable `name`, stored `curves` and `constraints`. |
| `keep_solids` | `feature_id`, nullable `name`, `previous_feature_id` and `selection`. Selection has `kind: "all"` or `kind: "containing_faces"` with `faces`, an array of references. |
| `feature_results` | Built result `feature_id` and `solid_count`. Stub inspection returns an empty array. Counts serve no purpose as selection addresses. |
| `assembly` | Omitted when the document has no assembly. Carries `id`, `name`, `components` (including external `disk_status` and durable `entities` when built), `instances` (with `parent`, `parent_mate`, `stored_placement`, solved `world_placement` and `remaining_dof`), and `mates`. See [Assemblies](assemblies.md). |

The `rebuild --cold --json` result contains `rebuild`, `feature_results`,
`fillets`, `holes`, `drafts`, `lofts`, `helices`, `shells` and, when present,
`assembly` with the same fields as inspection. An incomplete rebuild exits 2
and carries the report in `error.rebuild`.

### Mass

When a Body has a material, its row in `inspect` includes `material.name`
and `material.density_kg_m3`. In `rebuild --cold`, `mass.bodies` gives the
Body ID, name, material and properties for each independent Body. The
properties include `mass_kg`, `centre_mm` and `moments_kg_mm2`. Both triples
are in X, Y, Z order. The moments refer to axes through the centre of mass.
`mass.total` has the same fields, with the moments shifted to the combined
centre. Missing material leaves the corresponding properties and the total
null. JSON uses these fixed units in every document.

### Measurements

A successful cold rebuild also returns `result.measurements`. Its `length_unit` is the
document display unit. Areas use its square and volumes use its cube. The
`bodies` array follows document order. Each entry has a `body_id`, `properties` and
an `entities` array for the displayed result. Each named entity carries its
`feature_id`, `producer`, `kind`, `digest` and `properties`. The first ID names
the displayed result. The producer identifies the feature that created
the name and can precede that result.

| Selection | Fields in `properties` |
| --- | --- |
| Body | `dimensions` in X, Y, Z order, material `volume`, total `area`, `solids`, `cavities`, combined `cavity_volume` |
| Face | `surface`, `area` and `radius` (null unless cylindrical) |
| Edge | `length` and `radius` (null unless circular) |
| Vertex | `point` in X, Y, Z order |

If a body is empty or an entity cannot be measured, its properties contain
only `unavailable` with the reason. The window uses the same geometry and units.

Each body and entity also has a `reference` for `measure`. The forms are
`body:ID` and `KIND:BODY:FEATURE:DIGEST` with `face`, `edge` or `vertex`
as `KIND`. The `occurrences` array lists imported leaf placements with
`definition`, `name` and `reference` (`step:OCCURRENCE`). An optional
`:KIND:NUMBER` suffix selects a one-based partition of that placed shape
within the current reading only.

The `measure` operation returns `length_unit`, `minimum`, `points` (two
XYZ triples in input order), `delta` (second minus first) and `primary`.
The last field is null or an object with `kind`, `value` and `unit`.
The kinds `parallel_planes`, `parallel_lines`, `axes`, `axis_plane` and
`axis_line` use the document length unit. `angle` uses the document angle unit. See the
[measurement rules](decisions/0045-measure-between.md).

### Sweeps and references

An Extrude `end_condition` with `kind: "blind"` or `"symmetric"` has
`distance: {value,unit}`. Both `up_to_next` and `through_all` carry only their
kind. `up_to_face` has `result`, `face` and a unitful `offset`. `up_to_vertex`
has `result` and `vertex`. Distances and offsets use the document's display
length unit. Thus a saved 25.4 mm Blind extrusion in an inch document has
`{"kind":"blind","distance":{"value":1,"unit":"in"}}`. An unsupported end kind
is reported as `unsupported`.

A reference has diagnostic `id`, `producer`, `kind`, `digest` and `selection`.
The latter four identify its meaning. The entity kind is `face`, `edge` or
`vertex`, and selection is `one` or `all_descendants`. Use the same meaning
for edge selections, face datums, sweep ends and KeepSolids. Datum definitions have a `kind` and
the corresponding fields: `fixed` has `placement`, `offset` has `from` and
`distance_mm`, and `face` has `result`, `face` and `offset_mm`. Both numeric
datum fields are expressions. A fixed placement has `rows`, three rows of four
numbers describing the affine transform.

Revolve `axis` is `sketch_x`, `sketch_y` or `line`; only a line has a non-null
`axis_curve_id`. Extent is `full_turn` or `partial_turn`, with `angle_deg` null
for a full turn. An unrecognised axis or extent can be `unknown`. The profile
has `available`, nullable `refusal` and nullable `segments`; each returned line
has `curve_id`, `start_mm` and `end_mm` as two-coordinate arrays. A profile
description is independent of whether the solid can rebuild.

### Sketch geometry and constraints

Linked curves include `projection` with `result` and `entity`. The geometry
in inspect is the last saved drawing. Rebuild resolves the link again.
See [projected edges](projected-edges.md).

Each inspected curve and constraint includes a derived `label` for display. Its UUID remains the stable reference.

Every curve has `curve_id`, `construction` and tagged `geometry`:

| Geometry kind | Fields |
| --- | --- |
| `point` | `at_mm` |
| `line` | `start_mm`, `end_mm` |
| `circle` | `center_mm`, `radius_mm` |
| `arc` | `center_mm`, `radius_mm`, `start_angle_deg`, `end_angle_deg` |
| `ellipse` | `center_mm`, `semi_a_mm`, `semi_b_mm`, `angle_deg`, `trim_deg` |
| `spline` | `closed` and ordered `points`, each with `id` and `at_mm` |

An ellipse keeps its semi-axes in input order. The first one is at
`angle_deg` from sketch X. The trim is null for a full ellipse or a pair
of parameters in degrees for an elliptical arc. The selectors are
`center`, `axis_a`, `opposite_a`, `axis_b`, `opposite_b` and, on arcs,
`start` and `end`. See [ellipse input and parameters](decisions/0058-sketch-ellipses.md).

For any interpolation point of a spline, including either end, the
selector's `at` is `{"spline_point":"<point UUID>"}`. Inserting a neighbour
can change the displayed ordinal while the saved ID stays the same.

Each constraint has `constraint_id` and a tagged `rule`. A point selector
contains `curve_id` and `at`. A segment contains point selectors `from` and
`to`. Geometry coordinates are pairs in millimetres. Constraint numbers use
`{value,unit}` in the document's display units during inspection.

| Rule kind | Fields |
| --- | --- |
| `coincident`, `horizontal`, `vertical` | Point selectors `a`, `b` |
| `point_on_curve` | Point selector `point` and target `curve_id` |
| `fixed` | `point`, `x`, `y` |
| `distance` | Points `a`, `b` and `distance` |
| `point_line_distance` | Point selector `point`, target `line_id`, `side` (`left` or `right`) and positive `distance` |
| `radius` | `curve_id`, `radius` |
| `equal_length`, `parallel`, `perpendicular`, `collinear` | Directed segments `a`, `b` |
| `directed_angle` | Directed segments `a`, `b` and `angle` |
| `tangent` | Curve IDs `curve_a`, `curve_b`, point selectors `a`, `b` for a joint, or `spline`, `neighbour` for a spline end |
| `symmetric` | Point selectors `a`, `b` and segment `axis` |
| `midpoint` | Point selector `point` and segment `segment` |

An unrecognised geometry or rule can be `unknown`. See
[sketch constraints](sketch-constraints.md) for editable inputs and solver behaviour.

## Validate

The result has `document_id`, boolean `valid`, integer counts `errors` and
`warnings`, and ordered `diagnostics`. Each diagnostic has `code`, `severity`
(`error` or `warning`), `message` and nullable `object_id`. Use the stable
`code` to distinguish findings. An ID can identify a missing object. A completed report
may have `ok: true` and `valid: false`. Failure to obtain a report uses the
error envelope instead.

## Import STEP

The published result contains `destination`, `document_id`, `object_id` of the
import, `source_id`, object `name`, nullable source basename `source_name`,
`step_schema`, `source_unit`, counts `definitions` and `placements`, and the read
facts below. The STEP schema and unit are declarations from the reader and
may be empty strings.

| Read fact | Meaning |
| --- | --- |
| `source_byte_len`, `source_hash` | Length and BLAKE3 of the exact STEP bytes consumed. |
| `importer` | Strings `id`, `version`, `build`. |
| `diagnostics` | Ordered findings with `stage`, `severity`, `entity`, `message`. Stages include `load`, `transfer`, `identity`, `validation`, `unknown`; severities include `warning`, `fail`, `unknown`. |

A rejected read has these facts under `error.step_read`, with no published
IDs. Reader findings describe the import. Export omissions describe a later
export from a separate snapshot.

## Export 3MF

`export-3mf` returns `destination`, `unit` (`millimeter`), `meshes` (unique
definitions), `instances` (placed solids), `triangles` (including repeats)
and `bytes`. A failed mesh check exits 2 and publishes nothing.

## Export STL

The result has `destination`, `body_id`, nullable `body_name`, `length_unit`
(`mm`), `triangles`, `bytes`, `complete`, `omissions` and `rebuild`. A complete
mesh has an empty omission list. For an omitted Body the result names it by
`body_id` and nullable `body_name` in `omissions`, reports zero triangles and
bytes, and retains the requested destination even though no file was published.

## Export DXF

`export-dxf` reports `destination`, `bytes`, `unit` (document length symbol)
and `paths` (number of lightweight polylines, circles and ellipse entities). A missing or
ambiguous selection and a non-planar face fail before publication.

## Export STEP

The result has `destination`, `bytes`, `unit` (the declared length unit),
`bodies` (native Bodies written), `imports` (stored STEP sources written),
`complete`, `omissions` and `rebuild`. One Body may contain multiple solids.
One source may contain multiple products. An omission has the Body UUID
`id`, its display `name` and a `reason`. An empty list means `complete` is
true. With omissions the file is published, `ok` is true and the command
exits 6.

## Export FBX

The result has `destination`, `bytes`, `models`, `geometries`, `materials`,
`complete`, `omissions` and `rebuild`. The counts describe the published
file. A complete file has an empty omission list. Each omission has:

- `source` with `kind: "body"` and `body_id`, or `kind: "imported"`,
  `source_id` and source-local `definition_key`.
- `finding` with `stage`, `severity`, `entity`, `message`.
- `refusal`, the typed reason, and `placements`, the affected file-local node
  keys. Those keys are distinct from saved occurrence IDs.

See [import and export](import-export.md) for what remains in a partial file.

## Recovery and checkpoint results

| Operation | Result |
| --- | --- |
| `list-recovery` | `folder`, `active` (count of exclusively held records) and `records`. A `state: "recoverable"` row has `record`, `name`, `written_unix_ms`, `document_id`, `content_version`, `bytes`. A `state: "refused"` row has `record`, `reason`, `message`. |
| `extract-recovery` | `record`, `destination`, `document_id`, `content_version`, `name`. The listed recovery ID identifies the source record. |
| `list-checkpoints` | `document_id`, `content_version`, `checkpoints`. Each row has `checkpoint_id`, `name`, `created_at`, `bytes`, `holds_current_model`. |
| `create-checkpoint`, `delete-checkpoint`, `extract-checkpoint` | `destination`, `document_id`, resulting `content_version`, and the affected `checkpoint` with `checkpoint_id`, `name`, `created_at` and `bytes`. |

## Snap fit

[Hook and catch](snap-fit.md) add `snaps` to inspect and cold rebuild.
Rows give `feature_id`, `previous_feature_id`, `kind` and `faces`.
A `hook` reports `style`, `dimensions`, `root_strain` as a fraction and
`advice` in percent. A `catch` reports its driving `hook` ID.

## Grids and finger joints

`inspect` and `rebuild` return optional `grids` and `joints` arrays.
Each record includes `feature_id`, `previous_feature_id` and `faces`.
Use one face with selection `one` per feature and `set_faces` to replace it.

- `grid` stores `cell` (`hexagon`, `circle`, `square` or `triangle`),
  `through` and `dimensions` with `size`, `wall`, `margin` and `depth`.
  Use `set_grid_options` with `object`, `cell` and `through` to change the mode.
  Depth is retained while through. Prefix dimension names with `grid_` for slots.
- `fingers` stores `dimensions` with scalar `count`, `width`, `clearance`
  and `radius`. Exactly one of count and width must be positive.
  Prefix dimension names with `joint_` for slots.
- `sockets` stores `fingers`, the driving feature ID on the other body.
  Both kinds appear in `joints`. All dimensions except count are lengths.

See the [worked edit](grids-and-joints.md#executable-example).

## Lip and groove

With [Lip and groove](lip-and-groove.md), inspect and cold rebuild
include a `rims` array. Each entry gives `feature_id`, `previous_feature_id`,
`kind` and `faces`. A `lip` carries `dimensions`, with `source` and evaluated
`value` in millimetres or radians for each dimension. A `groove` carries
`lip`, the identifier of the driving feature. Documents without these
features omit the array.

## Part sizes

The [sizes command](cli.md#part-sizes) uses operation `sizes`. Create, import
and select return `destination`, `content_version` and `table`. Remove returns
the same fields with `table` set to null. List returns
`table` and `csv`. The table has an `id`, an `active` row name, ordered
`columns` (object identifiers), `base` inputs and `rows`. Each row has a
`name` and ordered string `cells`. The `set_sizes` edit takes this table.
Its base inputs are derived again from the document. The `remove_sizes` edit
takes the table id as `object` and preserves active inputs. The `edit` result includes
`edited_size` when a parameter or suppression edit writes an active cell.

Check returns `rows` with `name` and `built`. Successful rows include
`volume_mm3` and `bounds_mm` (three minimum and maximum pairs in XYZ order).
Failed rows carry `reason`. A completed report with failures has `ok: true`
and exits 1. CSV export returns `destination`. Batch export returns `files`
for published outputs and `failures` with `name` and `reason` for failed rows.
It uses the same completed-report exit codes as check.
