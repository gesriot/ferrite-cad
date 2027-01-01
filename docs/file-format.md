# Native document format

A `.fcad` document is a SQLite database tagged with application id `FCAD`.
It uses rollback journalling and full durability. The schema is created directly:
metadata, objects, dependencies, imported source bytes and checkpoints. Object
payloads carry BLAKE3 integrity hashes. Output topology names are derived during
rebuild and are not stored in the document. A file containing the removed
`topology_refs` table is refused before model payloads are read; it is neither
partially opened nor silently rewritten.

## Stored tables

| Table | Contents |
| --- | --- |
| `meta` | One row with `document_id`, display length and angle units, creation and modification times and generator. |
| `objects` | UUID, kind, optional parent, ordinal, optional name, CBOR payload and its 32-byte hash. |
| `deps` | Dependent UUID, dependency UUID and role. The complete triple is the key. |
| `imported_sources` | Embedded bytes, format, BLAKE3 hash, byte length, source UUID and creation time. The format and content hash identify duplicate content. |
| `imported_source_refs` | Object-to-source claims. Several objects may claim the same bytes. |
| `checkpoints` | UUID, name, creation time, model content hash, image length, image hash and recoverable document image. |

Document and object identifiers use the 16-byte UUID representation. The
canonical input hasher rejects non-finite numbers and treats negative and
positive zero alike. Keys include an algorithm version and the inputs that
affect the result, including applicable tolerances. Unordered inputs such as
an edge selection are canonicalized before hashing. Geometry handles and
transient subshape indices have no persistent meaning.

## Object payloads

Each object has one CBOR envelope containing `type` and a nested CBOR byte string
`payload`. Each supported type has one payload structure. Imported scenes store
source definition keys and durable placement identities. An unknown type or an
unreadable payload fails the entire opening operation with the object id and type;
opening a damaged document does not modify it.

The common envelope has an optional boolean `suppressed`. Absence means false; writers emit
`suppressed: true` for a suppressed history feature and omit it otherwise. The existing payload
hash covers the complete envelope including this flag. A present flag on any non-feature kind
is an `input` error during opening, even when false. Null is not a boolean. No separate flag is
stored in Extrude, Revolve, Fillet, Chamfer, Shell, Pattern, Hole, Draft, Loft, Helix, Sweep, Move, Copy, Combine or KeepSolids payloads.

Removing history entries rewrites retained `previous` fields, `predecessor` rows and Body tips
in the same transaction. A Body with no remaining features stores `tip_feature: None`; it is
empty. A fully suppressed history is also empty when evaluated, while keeping its stored tip.
Removing an import deletes its source claim, and bytes with no remaining claims are reclaimed
in that transaction. No surviving dependency or presentation child is deleted implicitly.
See [Tree operations](decisions/0011-tree-operations.md).

A Body payload has an optional `rollback` feature UUID. The writer omits it when
absent. A present marker must belong to that Body's complete predecessor chain,
strictly before `tip_feature`; an empty Body cannot have one. Opening refuses a
non-UUID, a marker outside the chain, a marker equal to the tip or a marker on an
empty Body, identifying the Body and feature. No new dependency role is stored.
All history features still rebuild. The marker changes only the displayed result
and where additions are inserted, including for exports.

An insertion splices the new feature after the marker, rewrites the old successor's
`previous` and `predecessor` row, and moves the marker to the new feature without
changing the tip. Removing the marker moves it to the nearest retained predecessor,
or clears it if none remains. A marker that equals the tip after removing the tail
is cleared. See [rollback and insertion](decisions/0012-history-rollback.md).

A `.fcad-cache` sidecar is tagged `FCAC`. It uses WAL and normal durability, and
binds derived blobs to a document id, kernel build and input key. Unreadable or
mismatched caches are discarded and recreated. A cached entry whose bytes no
longer match their hash is dropped; a miss rebuilds geometry.

The sidecar's `cache_meta` binds it to the document and kernel. `blobs` holds
content hashes and lengths, `blob_chunks` stores their ordered bytes, and
`blob_refs` associates an object, cache key and kind with a blob. Deleting the
sidecar cannot remove a model input or a saved checkpoint.

The document format is unstable. Change its schema and payloads directly and
regenerate affected fixtures. No migration, layout version or capability contract
is stored or negotiated.

Editable model dimensions store `Expression { source, value }`: Extrude end
conditions, parameters, Fillet `radius_mm`, Chamfer `distance_mm`, the `angle`
of a partial Revolve, and sketch constraint `distance`, `radius`, `angle`, and
Fixed `x`/`y`. Values use millimetres and radians. A parameter payload stores its unique
name, declared dimension and expression. Each referenced name contributes a `parameter` row
from its owner to the parameter UUID. Opening parses the source and checks those rows.
Rebuild evaluates the source in graph order and verifies the exact saved value bits before
using geometry or cache entries. A Revolve driven by an expression stores a `by_angle`
extent with its `angle` expression, including when its value makes exactly one full turn.
See [Expressions and parameters](expressions.md).

A [projected curve](projected-edges.md) stores its ID, construction flag,
a `projection` with a result ID and entity reference, and `last_geometry`
for explicit recovery. Ordinary curves retain the original `geometry` field.
See [ADR 0043](decisions/0043-projected-edges.md).

Sketch curve coordinates, circle and arc radii and arc angles remain `f64`.
These values seed the solver. An Arc runs from `start_angle` to `end_angle`
in the direction given by the sign of their difference. Constraints can name
either derived end or the centre, and Radius can name the arc. Solving
[preserves the direction](decisions/0030-sketch-arc-constraints.md) and leaves
the stored geometry unchanged.

A built Sketch means its drawing was built on its plane and its solver,
if needed, succeeded. Empty drawings, open drawings, points and construction-only
drawings are valid. A profile reads only main Lines, Arcs and Circles, all in closed
boundaries; points and construction geometry are ignored. Stored curve direction
and coordinates remain unchanged when the profile traversal reverses a segment.
The drawing's profile or complete absence reason is derived, not stored. This
changes neither the file format nor its version.

Extrude and Revolve name their consumed feature through `previous`. `NewBody`
requires no predecessor; `Add`, `Cut` and `Intersect` require one. Extrude keeps
`Blind`, `Symmetric`, `ThroughAll`, `UpToFace` and `UpToVertex` plus `reversed`;
`ThroughAll` is valid only for `Cut` and `Intersect`. New bodies and additive bosses
have nothing to go through.
`UpToFace` stores `result: ObjectId`, `face: EntityReference` and signed finite
`offset_mm: Expression`; `UpToVertex` stores `result` and `vertex: EntityReference`.
The former requires a face kind, the latter a vertex with `selection: one`.
Each adds a `support` dependency on its result feature; missing or extra rows refuse
validation. These fields are persisted in the tagged end-condition payload. Changing
an existing condition adds/removes that row and validates new targets and graph cycles.
The signed `extrude_end_offset` expression slot edits only `UpToFace`.
Revolve stores `previous`, `axis` (`sketch_x`, `sketch_y` or `{"line": curve UUID}`),
and `FullTurn` or a partial angle expression. A Line axis follows its stored
start-to-end direction and may be construction geometry. There is no stored
axis-segment classification.

Both sweeps require `regions: Vec<StableEntityId>`. Empty selects every sketch
region; each nonempty entry identifies a curve on a region's outer boundary.
Repeated references to the same region select it once. Missing, construction
and hole-boundary curves refuse selection without retargeting. Containment
uses even/odd depth, with immediate child loops as holes. Fixtures are
regenerated when this payload changes; there is no format migration.

DatumPlane is one object type with a tagged `kind` definition: `fixed` stores
`placement`; `offset` stores `from` and `distance_mm: Expression`; `face` stores
`result`, a face `EntityReference` and `offset_mm: Expression`. Offsets are finite,
signed millimetres. An Offset depends on its source datum with role `plane`; a Face
depends on its result feature with role `support`. Definitions and dependency rows
must agree. Sketches still store only their plane UUID. Computed frames are derived,
not persisted. See [datum planes](datum-planes.md) for orientation and refusals.

Four further kinds use [geometric inputs](decisions/0044-geometric-datum-planes.md).
`angle` stores `base`, `line` and an `angle` expression in radians. `points`
stores three ordered inputs in `points`. `midplane` stores `first` and `second`.
`normal` stores `curve` and `end` (start or end). An input is a datum object,
a curve or point selector in a sketch, or a model result with an entity
reference requiring a single match. The respective dependency roles are
`plane`, `profile` and `support`. Existing definitions and file version are unchanged.

The `brep.generative.v2` cache stores a feature's own derivation nodes, bindings,
ancestry and incidence with its B-Rep; model lineage shares predecessor derivations.
Scene entities carry the feature whose result holds them, the producer that
minted the name, the kind and the name digest. A name with several entities has
no exact scene selection binding.

Fillet stores `previous`, a nonempty `edges` vector and `radius_mm: Expression`;
Chamfer stores `previous`, `edges` and `distance_mm: Expression`. Each
`EntityReference` stores a diagnostic `StableEntityId` alongside its meaning.
The meaning is the CBOR array `[bstr16, uint, bstr32, uint]`: producer UUID,
kind (face 0, edge 1, vertex 2), name digest and selection (one 0, all descendants 1).
Its canonical encoding is 54 bytes. Reading checks field lengths, tags, array arity
and trailing bytes. The diagnostic UUID is outside that meaning and the cache key.

Fillet and Chamfer require unique edge meanings. Their keys contain the predecessor
key, sorted meanings and amount. Reordering references or changing diagnostic UUIDs
does not invalidate geometry.

A variable `feature.fillet` adds `variable` with a `start` vertex reference and
an `end_radius_mm` length expression. The single edge and vertex each use
selection `one`. The existing `radius_mm` applies at that vertex. The version 1
key also includes the start meaning and the evaluated end radius. A constant
fillet omits the entire field and retains its original encoding and key inputs.

A [`feature.shell`](shell.md) payload stores `previous`, a `faces` list of unique
face meanings, `thickness_mm: Expression` and an optional `direction`. An empty
list encloses a cavity in one solid. Each face uses the `EntityReference`
encoding above. Omit `direction` for the default `inward` wall. Store `outward`
when the original surface bounds the cavity.

The operation key uses the `feature.shell` domain, algorithm version 1,
document tolerance, predecessor UUID, sorted set of face meanings and
evaluated thickness. Only an outward wall adds the direction field. The
rebuild combines this key with the predecessor's result key and the kernel
identity.

A [`feature.delete_faces`](edit-transactions.md#delete-faces) payload stores
`previous` and 1 to 1000 distinct named face references in `faces`. The
`feature.delete_faces` key (algorithm version 1) includes the document
tolerance and sorted reference meanings. The rebuild adds the preceding
result key, naming context and kernel identity. Existing payloads and
the document format version stay unchanged.

A [`feature.move_faces`](edit-transactions.md#move-faces) payload adds a
signed length expression `distance_mm` to the same selection and predecessor
fields. Its `feature.move_faces` key (algorithm version 1) feeds the same
tolerance and reference meanings followed by the distance expression.

A [`feature.draft`](draft.md) payload stores `previous`, 1 to 1000 distinct
`faces` references, the neutral datum `plane`, the pull flag `reversed`
and an `angle` expression. The `feature.draft` key (algorithm version 1)
includes the document tolerance, predecessor key, evaluated datum frame,
canonical face meanings, reversal and evaluated angle in radians. Existing
payloads are unchanged.

A [`feature.loft`](loft.md) payload stores 2 to 100 distinct sketch IDs in
`profiles`, in section order, the `ruled` flag (default false), `operation`
and optional `previous`. Each sketch supplies a Profile dependency.
The `feature.loft` key (algorithm version 1) includes the kernel identity,
document tolerance, ordered evaluated profiles and `ruled`. NewBody uses
the tool directly. The common boolean key adds the operation, predecessor
ID and predecessor key. Names also depend on the feature and section
plane IDs. The envelope and all earlier payloads are unchanged.

[`feature.step_body`](step-bodies.md) starts a Body with an import object ID
and a leaf occurrence ID. The occurrence selects its definition and placement
in the stored scene. After a supplier revision, `retained` maps matching STEP
face numbers to their original source hashes and numbers. Source bytes stay
with the import. Documents without this feature keep their existing encoding.

[`feature.move_body`](move-bodies.md) stores `previous` and a rigid `motion`.
`feature.copy_body` stores a `source` Body or feature and the same motion.
The three definitions hold model-axis lengths, a line and angle, or two
plane references. The result key includes the selected source result ID
and key, operation kind, transformation matrix, kernel, tolerances and
naming context.

[`feature.split_body`](split-bodies.md) stores `previous`, an oriented
`plane` reference and `side` (`both`, `positive` or `negative`). Use the
predecessor key, retained side, resolved plane origin and normal, kernel
identity, tolerances and naming context for reuse. A plane or supporting
result ID contributes to the cut face names.

[`feature.combine`](combine-bodies.md) stores the target predecessor in
`previous`, an array of distinct Body IDs in `tools`, `operation` and
`keep_tools`. The target owns this feature. Each `tool_body` dependency
follows another Body. See [ADR 0041](decisions/0041-combine-bodies.md).

A [`feature.sweep`](sweep-path.md) stores distinct sketch IDs in `profile`
and `path`, the `reversed` flag (default false), `operation` and optional
`previous`. Both sketches supply Profile dependencies. The version 1
`feature.sweep` key includes the kernel identity, document tolerance,
evaluated section, resolved path frame, closure, reversal and ordered
path segments. The common boolean key includes the operation and
predecessor. Names use both plane IDs and both sets of curves.

A [`feature.helix`](helix.md) payload stores one sketch ID in `profile`
(a Profile dependency), a Revolve `axis`, the expressions `pitch` and
`turns`, the flags `left_handed` and `reversed`, `operation` and optional
`previous`. The `feature.helix` key (algorithm version 1) includes kernel
identity, document tolerance, evaluated profile and axis, pitch in mm,
turn count and both flags. Equivalent expressions share the same key.
The common boolean key adds operation, predecessor ID and predecessor
key for Add, Cut and Intersect. Earlier payloads are unchanged.

A [`feature.hole`](holes.md) payload stores `previous`, `sketch`, `reversed`,
`diameter`, `extent` and `head`. Blind stores depth and a flat or angled drill
tip. Through all has no additional fields. The head is simple, a counterbore
with diameter and depth, or a countersink with diameter and angle. Dimensions
are expressions. The `feature.hole` key (algorithm version 1) includes the
document tolerance, predecessor result key, evaluated sketch frame, sorted
main point IDs and solved coordinates, direction, extent, tip, head and
evaluated dimensions. Existing envelopes and other payloads are unchanged.

A [`feature.pattern`](patterns.md) payload stores `previous`, an ordered list of
source features or the whole Body, and a transform. Linear placements store
a direction, `reversed`, `count` and `spacing_mm`. Circular placements store an
axis, `reversed`, `count` and `angle`. Counts, lengths and angles are expressions.
A mirror stores a datum plane reference. The result key in the
`feature.pattern` domain, algorithm version 1, includes document tolerance,
predecessor result key, ordered source identities, operations and tool keys,
transform kind and resolved geometry, count, and any pitch, span and reversal.
The existing object envelope and unknown-kind handling apply.

An edit may remove an unconsumed output name. The no-new-failed-features rule protects
consumers. A known name without descendants refuses; an exact selection with several
edges refuses, while an explicit all-descendants selection consumes the full set.

## Solid result sets and KeepSolids

A Body owns one complete predecessor chain and presents the result of its rollback
marker, or its tip when no marker is stored, without creating objects when rebuilt.
Feature results are unordered sets of valid solids. The atomic `brep.generative.v2`
record contains every member and complete elementary naming/incidence.

`feature.keep_solids` stores `KeepSolids { previous, selection }` in the ordinary CBOR
envelope. `selection` is `All` or `ContainingFaces(Vec<EntityReference>)`, encoded with
`kind: all` or `kind: containing_faces` and `faces`. The vector is nonempty and Face-only.
A `predecessor` dependency names `previous`. References retain their diagnostic UUIDs;
the key uses sorted, deduplicated meanings and the predecessor result key. No solid index,
new solid name kind or selected-piece document object is stored. See
[KeepSolids](keep-solids.md) and [ADR 0008](decisions/0008-multibody-results.md).

The Extrude end condition `up_to_next` has no fields. It uses `previous` as the target
and `reversed` for direction. See [up to next](extrude-and-revolve.md#up-to-next).

## Assemblies

An optional assembly is stored in lazy tables `assembly` (one CBOR payload and
32-byte BLAKE3 hash) and `assembly_sources` (embedded `.fcad` snapshots keyed
by UUID with byte length and BLAKE3 hash). Documents without an assembly create
neither table and keep the exact byte layout of part documents. A build from
before assemblies opens such a file as its parts and keeps both tables when it
saves. See [ADR 0064](decisions/0064-assemblies.md).
