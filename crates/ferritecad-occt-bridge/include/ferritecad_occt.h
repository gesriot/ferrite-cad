/* SPDX-License-Identifier: MIT */
/*
 * The flat C ABI between FerriteCAD and Open CASCADE.
 *
 * Everything Rust knows about OCCT passes through this header. No OCCT type,
 * template, handle or header appears in it. Fixed-size results and errors are
 * written into caller-owned structs; variable-length single-pass results
 * (FcOcctBytes, FcOcctMesh) are allocated by the bridge and released through
 * their matching *_free functions so expensive operations never run twice just
 * to learn output lengths.
 *
 * Every function is noexcept. A C++ exception unwinding into Rust is undefined
 * behaviour, not a rough edge, so each entry point catches Standard_Failure,
 * std::exception and everything else, and converts it to a status code.
 */

#ifndef FERRITECAD_OCCT_H
#define FERRITECAD_OCCT_H

#include <stddef.h>
#include <stdint.h>

/* No segment of a revolved profile lies on the axis (§27C). */
#define FC_OCCT_NO_AXIS_SEGMENT SIZE_MAX

#ifdef __cplusplus
extern "C" {
#endif

/* Longest error message carried across the boundary. Messages are truncated
 * rather than allocated; an OCCT failure that needs more than this to identify
 * has bigger problems than its wording. */
#define FC_OCCT_ERROR_CAPACITY 512

/* Fixed-width rather than a C enum: an enum's underlying type is an
 * implementation choice, which is exactly what a cross-compiler ABI must not
 * contain. */
typedef int32_t FcOcctStatus;
enum {
  FC_OCCT_OK = 0,
  /* The request is malformed: a degenerate profile, a bad plane. */
  FC_OCCT_INVALID_INPUT = 1,
  /* The kernel refused or failed to build the geometry. */
  FC_OCCT_KERNEL = 2,
  /* The caller's cancellation callback asked to stop. */
  FC_OCCT_CANCELLED = 3,
  /* Well-formed, but this bridge does not implement it. */
  FC_OCCT_UNSUPPORTED = 4,
  /* A shape or sub-shape identifier this session did not issue. */
  FC_OCCT_UNKNOWN_HANDLE = 5,
  /* An exception that is not Standard_Failure or std::exception. */
  FC_OCCT_INTERNAL = 6,
  /* A tessellation has at least one face without usable triangles. */
  FC_OCCT_INCOMPLETE_FACE_TESSELLATION = 7,
  /* The operation cannot identify exactly one solid for a required selection. */
  FC_OCCT_TOPOLOGY = 8
};

/* Caller-owned error detail. Always NUL-terminated after a failed call, and
 * left untouched after a successful one. */
typedef struct FcOcctError {
  char message[FC_OCCT_ERROR_CAPACITY];
} FcOcctError;

typedef int32_t FcOcctSegmentKind;
enum {
  FC_OCCT_SEGMENT_LINE = 0,
  FC_OCCT_SEGMENT_ARC = 1,
  /* A whole circle, given by `center_x`, `center_y` and `radius`.
   *
   * This curve closes on itself, so it is a whole loop rather than one link of
   * a chain: it is accepted only as the single segment of a loop, and such a
   * loop has no corners. See fc_occt_extrude. */
  FC_OCCT_SEGMENT_CIRCLE = 2,
  FC_OCCT_SEGMENT_SPLINE = 3,
  FC_OCCT_CLOSED_SPLINE = 4,
  /* Spline data follows the logical edges in traversal order. Each run
   * contains n >= 4 poles (start_x, start_y), ending with SPLINE_LAST.
   * The first n-2 end_x values are distinct knots. The first and last
   * knots have multiplicity four. All interior knots are simple. */
  FC_OCCT_SPLINE_POLE = 5,
  FC_OCCT_SPLINE_LAST = 6,
  /* radius and start_x are major/minor radii, start_y is the major
     direction in radians. The two parameters follow this frame. */
  FC_OCCT_ELLIPSE = 7,
  FC_OCCT_ELLIPTICAL_ARC = 8
};

/* One profile segment, in the sketch plane's own 2D coordinates.
 *
 * A single struct rather than a union so the layout is trivially stable across
 * compilers; the unused fields cost a few bytes per segment and remove a whole
 * class of ABI question. */
typedef struct FcOcctSegment {
  int32_t kind; /* FcOcctSegmentKind */
  double start_x, start_y;
  double end_x, end_y;
  double center_x, center_y;
  double radius;
  double start_angle, end_angle;
} FcOcctSegment;

/* The sketch plane in model space. Axes must be unit and orthogonal; the
 * bridge checks rather than assumes. */
typedef struct FcOcctPlane {
  double origin[3];
  double x_axis[3];
  double normal[3];
} FcOcctPlane;

/* Returns non-zero to ask the running operation to stop.
 *
 * See fc_occt_extrude for what Open CASCADE actually does with this. */
typedef int32_t (*FcOcctCancelFn)(void *context);

/* What sort of sub-shape an archive restored.
 *
 * Reported rather than assumed. An archive carries faces, edges and vertices
 * alike, and a caller that guessed would hand back a vertex under a face's
 * name. These three are the whole vocabulary: fc_occt_decode_shape_named
 * refuses an archive holding anything else rather than reporting a kind that
 * is not on this list. */
typedef int32_t FcOcctSubShapeKind;
enum {
  FC_OCCT_SUB_SHAPE_FACE = 0,
  FC_OCCT_SUB_SHAPE_EDGE = 1,
  FC_OCCT_SUB_SHAPE_VERTEX = 2
};

/* An opaque kernel session. Shapes belong to the session that made them. */
typedef struct FcOcctSession FcOcctSession;

/* An opaque bridge-owned byte buffer returned by single-pass encoders and STEP
 * import. Release with fc_occt_bytes_free. */
typedef struct FcOcctBytes FcOcctBytes;

/* An opaque bridge-owned tessellation returned by fc_occt_tessellate. Inspect
 * with fc_occt_mesh_view and release with fc_occt_mesh_free. */
typedef struct FcOcctMesh FcOcctMesh;

/*
 * Borrowed read-only view of an FcOcctMesh. Pointers stay valid until
 * fc_occt_mesh_free is called on the owning handle.
 *
 * `vertex_count` counts vertices (`positions` and `normals` each hold
 * `vertex_count * 3` floats). Vertices are never shared between faces, so
 * every triangle belongs to exactly one face range.
 *
 * `edge_segments` holds two vertex indices per segment (`edge_segment_count`
 * segments), into the same vertices the triangles use. `edge_shapes` holds one
 * session-local sub-shape identifier per topological edge, and
 * `edge_first_segment` / `edge_segment_counts` say which contiguous run of
 * segments that edge owns.
 *
 * `vertex_occurrences` holds packed position indices for B-Rep vertices
 * (corners). A B-Rep vertex is one point of the model and several points of
 * the mesh, because every face meeting there carries its own copy. The
 * association is read from topology via BRep_Tool::PolygonOnTriangulation and
 * TopExp::Vertices:
 *
 *   * the face's location is load-bearing (dropping it loses every association
 *     on assembly fixtures);
 *   * the polyline follows the edge's own sense, not the face's use of it.
 *
 * `vertex_shapes` holds one session-local identifier per topological vertex,
 * and `vertex_first` / `vertex_occurrence_counts` say which contiguous run of
 * `vertex_occurrences` that vertex owns.
 */
typedef struct FcOcctMeshView {
  const float *positions;
  const float *normals;
  size_t vertex_count;
  const uint32_t *indices;
  size_t index_count;
  const uint64_t *face_shapes;
  const uint32_t *face_first;
  const uint32_t *face_index_count;
  size_t face_count;
  const uint32_t *edge_segments;
  size_t edge_segment_count;
  const uint64_t *edge_shapes;
  const uint32_t *edge_first_segment;
  const uint32_t *edge_segment_counts;
  size_t edge_count;
  const uint32_t *vertex_occurrences;
  size_t vertex_occurrence_count;
  const uint64_t *vertex_shapes;
  const uint32_t *vertex_first;
  const uint32_t *vertex_occurrence_counts;
  size_t topological_vertex_count;
} FcOcctMeshView;

#ifdef __cplusplus
#define FC_OCCT_NOEXCEPT noexcept
#else
#define FC_OCCT_NOEXCEPT
#endif

/* The Open CASCADE version this bridge was compiled against, e.g. "7.9.3".
 * Static storage; never freed. Reported rather than assumed, because it is
 * part of every cache key. */
const char *fc_occt_version(void) FC_OCCT_NOEXCEPT;

FcOcctStatus fc_occt_session_create(FcOcctSession **out_session,
                                    FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Destroys a session and every shape it still holds. Null is accepted. */
void fc_occt_session_destroy(FcOcctSession *session) FC_OCCT_NOEXCEPT;

/* Accessors and destructors for bridge-owned single-pass result handles.
 * Null is accepted by every function here. */
const uint8_t *fc_occt_bytes_data(const FcOcctBytes *bytes) FC_OCCT_NOEXCEPT;
size_t fc_occt_bytes_len(const FcOcctBytes *bytes) FC_OCCT_NOEXCEPT;
void fc_occt_bytes_free(FcOcctBytes *bytes) FC_OCCT_NOEXCEPT;

void fc_occt_mesh_view(const FcOcctMesh *mesh,
                       FcOcctMeshView *out_view) FC_OCCT_NOEXCEPT;
void fc_occt_mesh_free(FcOcctMesh *mesh) FC_OCCT_NOEXCEPT;

/* Collects the result facts: solid count, smallest member volume, member validity,
 * free lower-dimensional shapes and a null shape. Classification is separate. */
FcOcctStatus fc_occt_solid_properties(FcOcctSession *session, uint64_t shape,
    size_t *count, double *minimum_volume, int32_t *valid,
    int32_t *free_shapes, int32_t *null_shape,
    FcOcctError *error) FC_OCCT_NOEXCEPT;

/* Classifies collected result facts without examining geometry again. */
FcOcctStatus fc_occt_check_solid_properties(size_t count, double minimum_volume,
    int32_t valid, int32_t free_shapes, int32_t null_shape, const char *operation,
    FcOcctError *error) FC_OCCT_NOEXCEPT;

/* Trusted cached geometry needs only nonempty solids and no free lower dimensions. */
FcOcctStatus fc_occt_validate_solid_structure(FcOcctSession *session, uint64_t shape,
    FcOcctError *error) FC_OCCT_NOEXCEPT;

/* Connect an open chain to the first enclosing walls of the target.
 * For both Rib and Boss a non-null out_tool also receives the pre-fuse solid
 * or compound. The caller owns both returned handles. */
FcOcctStatus fc_occt_rib(FcOcctSession *session, uint64_t target, const FcOcctPlane *plane,
    const FcOcctSegment *lines, size_t count, double negative, double positive,
    double draft, FcOcctCancelFn cancel, void *context, uint64_t *out_shape,
    uint64_t *out_tool, FcOcctError *error) FC_OCCT_NOEXCEPT;

/* Fuse one solid or hollow post per sketch point. The limit contains a point followed
 * by a unit normal. The five face roles use the sketch point's input index. */
FcOcctStatus fc_occt_boss(FcOcctSession *session, uint64_t target, const FcOcctPlane *plane,
    const double (*points)[2], size_t count, int reversed, double diameter, double bore,
    double fillet, double draft, const double *limit, FcOcctCancelFn cancel, void *context,
    uint64_t *out_shape, uint64_t *out_tool, FcOcctError *error) FC_OCCT_NOEXCEPT;

/* Split solids with an infinite oriented plane. Side -1 keeps the negative
 * half, +1 the positive half, and zero both with separate interfaces. */
FcOcctStatus fc_occt_split(FcOcctSession *session, uint64_t target,
    const double *origin, const double *normal, int side, FcOcctCancelFn cancel,
    void *cancel_context, uint64_t *out_shape, FcOcctError *error) FC_OCCT_NOEXCEPT;

/* Proper rigid transform, three rows of four doubles. The result owns
 * new geometry and an exact input-to-output sub-shape correspondence. */
FcOcctStatus fc_occt_transform(FcOcctSession *session, uint64_t target,
    const double *rows, uint64_t *out_shape, FcOcctError *error) FC_OCCT_NOEXCEPT;

/* Positive diagonal scale and translation about a fixed centre, in model axes. */
FcOcctStatus fc_occt_scale(FcOcctSession *session, uint64_t target,
    const double *rows, uint64_t *out_shape, FcOcctError *error) FC_OCCT_NOEXCEPT;

/* Each family must have one native owning solid. No owner ordinals are returned.
 * A refusal sets the family counts and leaves out_shape zero; All has no families. */
FcOcctStatus fc_occt_keep_solids(FcOcctSession *session, uint64_t target,
    const uint64_t *faces, const size_t *offsets, size_t family_count,
    size_t *owner_counts, uint64_t *out_shape, FcOcctError *error) FC_OCCT_NOEXCEPT;

FcOcctStatus fc_occt_solid_count(FcOcctSession *session, uint64_t shape,
    size_t *count, FcOcctError *error) FC_OCCT_NOEXCEPT;

/*
 * Sweeps disjoint planar regions into a shape.
 *
 * `base_offset` and `top_offset` are distances along the plane normal, so a
 * blind extrusion is (0, d) and a symmetric one is (-d, +d).
 *
 * # Loop boundaries
 *
 * `segments` holds every segment of every loop, and `loop_segment_counts`
 * holds `loop_count` lengths that partition it: loop 0 owns the first
 * `loop_segment_counts[0]` entries, loop 1 the next, and so on. The lengths
 * must account for exactly the logical edges. With the optional spline
 * data they must consume exactly `segment_count` records. `region_loop_counts` partitions
 * these loops into regions. Each region starts with its outer loop, followed
 * by its holes. The caller establishes containment and disjointness.
 *
 * Each loop on its own is either two or more segments meeting at corners, or
 * exactly one FC_OCCT_SEGMENT_CIRCLE or FC_OCCT_CLOSED_SPLINE. The closed form
 * has no corners, so it contributes no joints: the seam Open CASCADE puts on a
 * circular edge belongs to that edge's parameterisation and is never reported
 * as a corner of the drawing. A circle mixed into a longer loop is refused.
 *
 * A hole runs the opposite way round the plane from the boundary it is cut out
 * of, and which way round the caller drew it is not assumed: each hole is added
 * in whichever of its two orientations both makes a face BRepCheck_Analyzer
 * accepts and measurably reduces that face's area. The finished face is then
 * checked again, because holes that each sit inside the boundary may still
 * overlap each other. So a wire that is not strictly inside the boundary,
 * coincides with it, crosses another hole, or encloses no region at all refuses
 * the call instead of producing a solid whose cavity is wherever Open CASCADE
 * happened to put it — or, for a wire of no area, a solid with no cavity and no
 * complaint.
 *
 * Cancellation: `cancel` is consulted before the profile is built and again
 * before the sweep, and is also installed as an Open CASCADE progress
 * indicator. Be aware that BRepPrimAPI_MakePrism does not poll that indicator
 * — measured on OCCT 7.9.3, UserBreak was called zero times during a prism —
 * so for this operation cancellation is effectively checked between steps, not
 * inside them. The indicator is wired anyway because the algorithms that come
 * later do poll it.
 *
 * A nonzero `boolean_tool` marks a prism the same feature consumes in a boolean at once;
 * its member-volume checks are deferred to that boolean's result.
 *
 * On success `*out_shape` receives a session-local shape identifier.
 */
FcOcctStatus fc_occt_extrude(FcOcctSession *session, const FcOcctPlane *plane,
                             const FcOcctSegment *segments,
                             size_t segment_count,
                             const size_t *loop_segment_counts,
                             size_t loop_count, const size_t *region_loop_counts,
                             size_t region_count, double base_offset,
                             double top_offset, int32_t boolean_tool,
                             FcOcctCancelFn cancel,
                             void *cancel_context, uint64_t *out_shape,
                             FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* 12 doubles: centre, normal, radius, sweep, minor radius and major direction.
   The two vertices follow increasing parameters of the underlying curve. */
FcOcctStatus fc_occt_analytic_edge_v2(FcOcctSession *session, uint64_t shape,
    uint64_t edge, uint64_t *vertices, double *data, FcOcctError *error) FC_OCCT_NOEXCEPT;

/* Count first with a null buffer, then fill capacity xyz triples. */
FcOcctStatus fc_occt_edge_polyline(FcOcctSession *session, uint64_t shape,
    uint64_t edge, double deflection, double *points, size_t capacity,
    size_t *count, FcOcctError *error) FC_OCCT_NOEXCEPT;

/* Returns the point of the exact vertex occurrence. */
FcOcctStatus fc_occt_vertex_point(FcOcctSession *session, uint64_t shape,
    uint64_t vertex, double *point, FcOcctError *error) FC_OCCT_NOEXCEPT;

/* Sweeps to the untrimmed named surface, preserving ordinary sweep inputs. */
FcOcctStatus fc_occt_extrude_to_face(FcOcctSession *session, const FcOcctPlane *plane,
    const FcOcctSegment *segments, size_t segment_count,
    const size_t *loops, size_t loop_count, const size_t *regions, size_t region_count,
    uint64_t shape, const uint64_t *ids, size_t count, double offset, double sign,
    double linear, double angular, FcOcctCancelFn cancel, void *cancel_context,
    uint64_t *out_shape, FcOcctError *error) FC_OCCT_NOEXCEPT;

/* End the sweep at the first forward boundary of the complete target. */
FcOcctStatus fc_occt_extrude_to_next(FcOcctSession *session, const FcOcctPlane *plane,
    const FcOcctSegment *segments, size_t segment_count, const size_t *loops, size_t loop_count,
    const size_t *regions, size_t region_count, uint64_t target, double sign,
    FcOcctCancelFn cancel, void *context, uint64_t *out_shape, FcOcctError *error) FC_OCCT_NOEXCEPT;

/* Each run holds translation, centre, unit axis and angle. A zero angle
 * translates the section. Otherwise revolve about the directed axis. */
FcOcctStatus fc_occt_pipe(FcOcctSession *session, const FcOcctPlane *plane,
    const FcOcctSegment *section, size_t count, size_t width, const double *runs,
    size_t length, int32_t closed, FcOcctCancelFn cancel, void *context,
    uint64_t *out_shape, FcOcctError *error) FC_OCCT_NOEXCEPT;

/* Two planes and two edge counts in section, path order. Each segment
 * array includes its own trailing spline pole records in the total count.
 * mitres is null for a smooth path, otherwise two signed half-angle
 * tangents per path edge, in start and end order. */
FcOcctStatus fc_occt_sweep_path(FcOcctSession *session, const FcOcctPlane *planes,
    const FcOcctSegment *section, size_t section_count, const FcOcctSegment *path,
    size_t path_count, const size_t *lengths, int32_t closed, const double *mitres,
    FcOcctCancelFn cancel, void *cancel_context, uint64_t *out_shape, FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Sweep one closed wire. The axis and initial spine point are in model space.
 * Reverse negates both the angular and axial displacement. */
FcOcctStatus fc_occt_helix(FcOcctSession *session, const FcOcctPlane *plane,
    const FcOcctSegment *segments, size_t segment_count, const double *origin,
    const double *direction, const double *start, double pitch, double turns,
    int32_t left_handed, int32_t reversed, FcOcctCancelFn cancel, void *cancel_context,
    uint64_t *out_shape, FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Build one solid from 2 to 100 ordered planes and one closed wire per plane.
 * Section lengths partition the segment array in section order. */
FcOcctStatus fc_occt_loft(FcOcctSession *session, const FcOcctPlane *planes,
    const FcOcctSegment *segments, size_t segment_count,
    const size_t *section_lengths, size_t section_count, int32_t ruled,
    FcOcctCancelFn cancel, void *cancel_context, uint64_t *out_shape,
    FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Pairs of shape ID and first curve index, outer wall first. Only a
 * closed Sweep has no end caps. crossing asks to check that the walls stay
 * apart between the caps, which only a Loft can violate. The caller retains
 * all input shapes. */
FcOcctStatus fc_occt_join_walls(FcOcctSession *session, const uint64_t *parts,
    size_t count, int32_t closed, int32_t crossing, FcOcctCancelFn cancel, void *cancel_context,
    uint64_t *out_shape, FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Turn the same planar region accepted by extrude about an in-plane model-space axis.
 * angle is in (0, 2*pi], and 2*pi is the full turn with no caps. */
FcOcctStatus fc_occt_revolve(FcOcctSession *session, const FcOcctPlane *plane,
    const FcOcctSegment *segments, size_t segment_count,
    const size_t *loop_segment_counts, size_t loop_count,
    const size_t *region_loop_counts, size_t region_count,
    const double *axis_origin, const double *axis_direction, double angle_radians,
    FcOcctCancelFn cancel, void *cancel_context, uint64_t *out_shape,
    FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* kind 0 translates by pitch, 1 rotates by the step in radians, 2 mirrors.
 * Count includes the original. The direction is a plane normal for kind 2. */
typedef struct FcOcctPattern {
  uint32_t kind, count;
  double origin[3], direction[3], step;
  /* Apply the centres' translations before each placement. Kind 3
   * places the original drill only. Missing is a one-based tool index. */
  const double (*translations)[3];
  size_t *missing;
  uint64_t entry_face; /* Closing disk of a drill tool, never proof of penetration. */
  uint32_t columns; /* Zero for a single row. */
  double row_step[3];
  uint32_t centres;
} FcOcctPattern;

/* Write the line origin and unit direction in six doubles. When rotation
 * is nonzero a circle also qualifies, with its centre and normal. */
FcOcctStatus fc_occt_pattern_axis(FcOcctSession *session, uint64_t shape, uint64_t edge,
    int32_t rotation, double *axis, FcOcctError *error) FC_OCCT_NOEXCEPT;

/*
 * Cut, fuse or intersect without consuming the target or the tool.
 * A null pattern uses the tool itself. A pattern uses copies 1 through
 * count - 1 together in one operation. The target already includes instance 0.
 * Return every valid solid. Refuse an empty result, a cut removing no material
 * or a pattern copy with no face contribution.
 * `*out_removed_volume` receives the difference in volume, which is how the
 * caller can say what was removed without measuring the result itself.
 *
 * # History
 *
 * Open CASCADE answers what became of an input sub-shape only while the
 * algorithm object is alive, so every registered sub-shape of both inputs is
 * asked about here and the answers are stored with the result. Ask for them
 * afterwards with fc_occt_naming_data. A copy keeps the original tool slots.
 * Its input kind encodes the instance index above the low byte.
 *
 * Cancellation: `cancel` is consulted before the boolean and is installed as an
 * Open CASCADE progress indicator, which BRepAlgoAPI_Cut does poll.
 *
 * On success `*out_shape` receives a session-local shape identifier.
 */
FcOcctStatus fc_occt_boolean(FcOcctSession *session, int32_t kind,
                         uint64_t target, const uint64_t *tool_ids, size_t tool_count,
                         int32_t simplify, const FcOcctPattern *pattern,
                         FcOcctCancelFn cancel, void *cancel_context,
                         uint64_t *out_shape, double *out_removed_volume,
                         FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* All faces must be planar, coplanar and equally oriented within tolerance.
 * The six output doubles are a model-space point followed by the outward normal. */
FcOcctStatus fc_occt_support_plane(FcOcctSession *session, uint64_t shape,
    const uint64_t *faces, size_t count, double linear, double angular,
    double *out_plane, FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* View: front, top, right, isometric. Synchronous callback, model mm.
 * Style: 0 visible, 1 hidden, 2 smooth, 3 hidden smooth, 4 centre. */
typedef struct { uint64_t shape; double rows[12]; } FcOcctDrawingPart;
typedef void (*FcOcctProgressFn)(void *, double);
typedef void (*FcOcctLineFn)(void *, size_t, int32_t, double, double, double, double);
FcOcctStatus fc_occt_section(FcOcctSession *session, const FcOcctDrawingPart *part,
    size_t axis, double offset, double *area, FcOcctLineFn emit, void *output,
    FcOcctCancelFn cancel, void *token, FcOcctError *error) FC_OCCT_NOEXCEPT;
FcOcctStatus fc_occt_drawing(FcOcctSession *session, const FcOcctDrawingPart *parts,
    size_t count, uint8_t *omitted, const uint64_t *walls, size_t wall_count, const int32_t *views, size_t view_count, double scale,
    uint8_t sheet, FcOcctProgressFn progress, FcOcctLineFn emit, void *output, FcOcctCancelFn cancel,
    void *token, FcOcctError *error) FC_OCCT_NOEXCEPT;

/* Two XYZ triples. For display sizing, skip expensive extremum searches. */
FcOcctStatus fc_occt_body_bounds(FcOcctSession *session, const FcOcctDrawingPart *part,
    uint8_t quick, double *out_bounds, FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Tight extrema along direction; both arrays have three and two doubles respectively. */
FcOcctStatus fc_occt_projected_bounds(FcOcctSession *session, uint64_t shape,
    const double *direction, double *out_bounds, FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/*
 * Complete naming data; capacity/count are uint64_t words, not row counts.
 *
 * history=0: triples (entity, kind, incident_face). UINT64_MAX marks the entity
 * itself; following triples list each incident face once. Kinds: face=0,
 * edge=1, vertex=2. Faces have only the entity marker.
 * history=1: six words (input_shape, input, input_kind, relation, output, kind).
 * Input kinds 0..2 are sub-shapes; 3 is a profile curve, 4/5 its start/end, 6
 * an operation cap (input 0=start, 1=end). Profile inputs use shape=0 and the
 * request's flattened curve position, translated to UUIDs by the adapter.
 * Input kind 7 reports a cap boundary curve; UINT64_MAX declares a set without adding a curve.
 * Relations: kept=0, modified=1, generated=2, deleted=3 (output words unused).
 * All positions are session-local transport, never durable names.
 * Capacity zero measures the buffer; decoded B-Reps have no operation history.
 */
FcOcctStatus fc_occt_naming_data(FcOcctSession *session, uint64_t shape,
                                 int32_t history, uint64_t *out, size_t capacity,
                                 size_t *count, FcOcctError *error) FC_OCCT_NOEXCEPT;

/*
 * How many sub-shapes of `shape` this session has registered.
 *
 * Session-local inventory size; durable names never use this ordering.
 */
FcOcctStatus fc_occt_sub_shape_count(FcOcctSession *session, uint64_t shape,
                                     size_t *out_count,
                                     FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* What analytic surface a face lies on.
 *
 * Reported so a caller can tell an analytic solid from one that only looks
 * like it in a mesh: a cylinder raised from a circle has one cylindrical side
 * face of a known radius, while a polygon approximating that circle would have
 * many planar ones. `out_radius` is meaningful only for
 * FC_OCCT_SURFACE_CYLINDER and is set to 0 otherwise.
 *
 * `face` is a sub-shape identifier this session handed out — from
 * fc_occt_naming_data or the tessellation inventory — and must belong to
 * `shape`. Anything that is not a face of that shape is refused rather than
 * described. */
typedef int32_t FcOcctSurfaceKind;
enum {
  FC_OCCT_SURFACE_OTHER = 0,
  FC_OCCT_SURFACE_PLANE = 1,
  FC_OCCT_SURFACE_CYLINDER = 2,
  FC_OCCT_SURFACE_CONE = 3
};

FcOcctStatus fc_occt_face_surface(FcOcctSession *session, uint64_t shape,
                                  uint64_t face, int32_t *out_kind,
                                  double *out_radius,
                                  FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Analytic plane of the exact named planar face (§29A): a point on it, its
 * outward unit normal as the solid has the face (the U/V cross product,
 * reversed when the solid uses the face reversed), and its area in square
 * millimetres. Arrays have length 3. Diagnostic only, like
 * fc_occt_cylinder_axis: never searches for a face or assigns a topology
 * name, and refuses a face that is not planar. */
FcOcctStatus fc_occt_face_plane(FcOcctSession *session, uint64_t shape,
                                uint64_t face, double *out_origin,
                                double *out_normal, double *out_area,
                                FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Centre, axis, radius and signed semi-angle at mid-span. Eight doubles. */
FcOcctStatus fc_occt_turn_section(FcOcctSession *session, uint64_t shape,
                                  uint64_t face, double *out, FcOcctError *error) FC_OCCT_NOEXCEPT;

/* Whether any selected face lies on an exterior shell. */
FcOcctStatus fc_occt_outer_faces(FcOcctSession *session, uint64_t shape,
                                 const uint64_t *faces, size_t count,
                                 FcOcctCancelFn cancel, void *context,
                                 int32_t *out, FcOcctError *error) FC_OCCT_NOEXCEPT;

/* Analytic axis of the exact named cylindrical or conical face; arrays have
 * length 3. Diagnostic only, like fc_occt_cylinder_axis: never searches for a
 * face or assigns a topology name. */
FcOcctStatus fc_occt_surface_axis(FcOcctSession *session, uint64_t shape,
                                  uint64_t face, double *out_origin,
                                  double *out_direction,
                                  FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Analytic axis of the exact named cylindrical face; arrays have length 3.
 * Diagnostic only: never searches for a face or assigns a topology name. */
FcOcctStatus fc_occt_cylinder_axis(FcOcctSession *session, uint64_t shape,
                                  uint64_t face, double *out_origin,
                                  double *out_direction,
                                  FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Exact-geometry properties in millimetres and their powers. Use a body,
 * face or edge target. A zero radius denotes a noncircular edge or a face
 * other than a cylinder. Fields outside the requested kind are unused. */
typedef struct {
  double dimensions[3], centre[3], moments[3], volume, area, cavity_volume, length, radius;
  uint64_t solids, cavities;
  char surface[32];
} FcOcctProperties;

enum { FC_OCCT_MEASURE_BODY = 0, FC_OCCT_MEASURE_FACE = 1, FC_OCCT_MEASURE_EDGE = 2, FC_OCCT_MEASURE_VERTEX = 3 };

typedef struct {
  uint64_t shape, index;
  double world[12];
  int32_t kind;
} FcOcctElement;

enum {
  FC_OCCT_PLANES = 1, FC_OCCT_LINES = 2, FC_OCCT_AXES = 3, FC_OCCT_ANGLE = 4,
  FC_OCCT_AXIS_PLANE = 5, FC_OCCT_AXIS_LINE = 6
};
typedef struct {
  double distance, points[2][3], value, rays[2][3];
  int32_t relation;
} FcOcctBetween;

FcOcctStatus fc_occt_between(FcOcctSession *session, const FcOcctElement elements[2],
                             FcOcctCancelFn cancel, void *context, FcOcctBetween *out,
                             FcOcctError *error) FC_OCCT_NOEXCEPT;

FcOcctStatus fc_occt_measure(FcOcctSession *session, uint64_t shape,
                            int32_t kind, uint64_t index, FcOcctProperties *out,
                            FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Face count and volume of a shape. */
FcOcctStatus fc_occt_shape_stats(FcOcctSession *session, uint64_t shape,
                                 uint64_t *out_face_count, double *out_volume,
                                 FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/*
 * Serialises a shape into Open CASCADE's binary B-Rep form in a single pass.
 *
 * On success `*out_bytes` receives a bridge-owned buffer; release it with
 * `fc_occt_bytes_free`. On failure `*out_bytes` is set to null.
 *
 * The bytes are Open CASCADE's own and carry no FerriteCAD framing; the caller
 * adds its version, length and integrity check. Triangulation is deliberately
 * not written: a tessellation is cached under its own key, at its own
 * deflection, and embedding one here would tie two independent results
 * together.
 */
FcOcctStatus fc_occt_encode_shape(FcOcctSession *session, uint64_t shape,
                                  FcOcctBytes **out_bytes,
                                  FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/*
 * Restores a shape from bytes written by fc_occt_encode_shape.
 *
 * The result carries geometry and nothing else. Open CASCADE's B-Rep format
 * stores shapes, not the history of the operations that made them, so a
 * decoded shape has no side faces and no caps — and this bridge refuses those
 * queries on one rather than answering with an empty list. A caller that needs
 * names must cache the mapping alongside the geometry and restore both.
 */
FcOcctStatus fc_occt_decode_shape(FcOcctSession *session,
                                  const uint8_t *bytes, size_t length,
                                  uint64_t *out_shape,
                                  FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/*
 * Reads a STEP file that is already in memory.
 *
 * Bytes rather than a path: the bridge opens nothing. Where the data came
 * from — a file, a network, a test — is the caller's business, and a bridge
 * that took a path would have to grow its own opinions about encodings,
 * permissions and what happens when the file changes underneath it.
 *
 * The result is one bridge-owned buffer in FerriteCAD's own encoding,
 * produced in a single pass; release `*out_buffer` with `fc_occt_bytes_free`.
 * A tree with names in it does not fit a handful of parallel arrays without
 * inventing a second protocol, so it is written down once and parsed on the
 * other side.
 *
 * The encoding, all little-endian, is:
 *
 *   magic "FCSI", format version u16
 *   status u8            0 = imported, 1 = rejected before anything was built
 *   source unit          length-prefixed UTF-8
 *   schema               length-prefixed UTF-8
 *   definition count u32, then per definition:
 *       shape            u64, a handle into this session
 *       name             length-prefixed UTF-8
 *       solids           u32
 *       key              length-prefixed UTF-8, never empty
 *       material         u8, 0 = absent, 1 = UTF-8 name followed by f64 kg/m³
 *   instance count u32, then per instance:
 *       definition       u32
 *       parent           u32, or 0xFFFFFFFF for a root
 *       name             length-prefixed UTF-8
 *       placement        12 f64, a row-major 3x4 matrix
 *       colour source    u8   0 = none, 1 = from the instance, 2 = inherited
 *       colour           3 f64, linear RGB, meaningless when the source is 0
 *   diagnostic count u32, then per diagnostic:
 *       stage            u8   0 = load, 1 = transfer, 2 = identity,
 *                             3 = validation
 *       severity         u8   0 = warning, 1 = fail
 *       entity           length-prefixed UTF-8, empty when not attributed
 *       message          length-prefixed UTF-8
 *
 * The key says what identifies a definition in the file rather than in this
 * reading of it, and it is the one field this bridge refuses to hand over a
 * scene without. A definition it cannot name, or two that carry one name, end
 * the import: status becomes rejected, an identity diagnostic says which, and
 * every shape the import registered is released. That is stricter than Open
 * CASCADE, which reads such a file without complaint — and it has to be,
 * because the alternative is a stored scene that can never be re-attached to
 * geometry once the session that read it is gone.
 *
 * A key is local to its source. `step.product_definition#31` identifies
 * something within one file and nothing at all between two, so a durable
 * reference has to carry the identity of the source alongside it.
 *
 * There is no "valid" flag and there will not be one. Measured on 8.0.2: of
 * six deliberately damaged files, Open CASCADE refuses two outright and reads
 * four. Of those four, this bridge refuses one more because a definition has
 * no identity, two are read and reported precisely, and one is read,
 * transferred and reported clean while carrying a malformed coordinate. A file
 * that produced no diagnostics is a file nothing was noticed about, which is
 * not the same as a sound one, and a flag would collapse that distinction
 * exactly where it matters.
 */
FcOcctStatus fc_occt_import_step(FcOcctSession *session, const uint8_t *bytes,
                                 size_t length, FcOcctBytes **out_buffer,
                                 FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Same import, retaining file labels on part definitions until release.
 * Supply exactly one slot per face in the session inventory. */
FcOcctStatus fc_occt_import_parts(FcOcctSession *session, const uint8_t *bytes,
                                  size_t length, FcOcctBytes **out_buffer,
                                  FcOcctError *out_error) FC_OCCT_NOEXCEPT;
FcOcctStatus fc_occt_part_faces(FcOcctSession *session, uint64_t shape, uint32_t *out,
                                size_t count, FcOcctError *error) FC_OCCT_NOEXCEPT;

/* The session retains the shapes. The caller borrows the UTF-8 strings
 * and source arrays to this call and owns the returned byte buffer. */
/* A zero shape is an assembly. SIZE_MAX marks a root, negative red means no colour. */
typedef struct {
  const char *material;
  double density_kg_m3;
  uint64_t shape;
  const char *name;
  const char *instance;
  size_t parent;
  double placement[12];
  double colour[3];
} FcOcctStepProduct;
typedef struct { const uint8_t *bytes; size_t length; } FcOcctStepSource;

FcOcctStatus fc_occt_write_step(FcOcctSession *session,
                                const FcOcctStepProduct *products, size_t count,
                                const FcOcctStepSource *sources, size_t imports,
                                const char *unit, const char *timestamp, const char *system,
                                FcOcctBytes **out_buffer, FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Linear law from a sub-shape vertex on the target to the other endpoint. */
typedef struct FcOcctVariableFillet {
  uint64_t start;
  double end_radius;
  double linear_tolerance;
} FcOcctVariableFillet;

/*
 * Round a nonempty set at one positive radius (variable is null), or one
 * open edge from radius at variable->start to variable->end_radius.
 * Every edge must belong to the target. The kernel decides whether
 * the operation fits and must return valid solids with a finite
 * volume change, in which every selected edge generated at least one face.
 * `IsDone()` alone is not trusted. A concave round may add volume.
 *
 * The retained history covers every registered target sub-shape, including
 * generated faces and vertex junctions. Read it with fc_occt_naming_data.
 * Cancellation is checked before the build and by its progress indicator.
 * Success writes the session-local shape and signed removed volume.
 */
FcOcctStatus fc_occt_fillet_edges(FcOcctSession *session, uint64_t target,
                                 const uint64_t *edges, size_t edge_count, double radius,
                                 const FcOcctVariableFillet *variable,
                                 FcOcctCancelFn cancel, void *cancel_context,
                                 uint64_t *out_shape, double *out_removed_volume,
                                 FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/*
 * Chamfers a nonempty set of target edges in one builder at one equal
 * distance along both adjacent faces.
 *
 * The same checks and history as a constant fillet apply here. Supply a
 * finite positive distance in millimetres in place of the radius.
 * The builder is BRepFilletAPI_MakeChamfer's symmetric form, which takes no
 * reference face, so the two distances are equal by construction and no
 * arbitrary choice of face can change the result. The faces generated from
 * each edge are read with fc_occt_naming_data; what became of every
 * registered sub-shape of the target is read with fc_occt_naming_data.
 */
FcOcctStatus fc_occt_chamfer_edges(FcOcctSession *session, uint64_t target,
                                  const uint64_t *edges, size_t edge_count, double distance,
                                  FcOcctCancelFn cancel, void *cancel_context,
                                  uint64_t *out_shape, double *out_removed_volume,
                                  FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/*
 * Rounds every edge of a shape to one radius.
 *
 * Evaluation surface, not yet part of any feature. It exists to find out where
 * Open CASCADE's filleting stops working, which is a question that has to be
 * answered before a fillet feature is designed around it.
 *
 * The result is checked before it is kept. Measured on 7.9.3 with a 60 x 40 x
 * 10 plate: at r = 5 the builder reports failure, which is correct, but at
 * r = 5.1 and r = 6 it reports success and hands back a shape that fails
 * BRepCheck_Analyzer and encloses MORE volume than the block it was cut from.
 * A fillet on a convex edge removes material, so that shape is not a worse
 * answer — it is not an answer. Anything that fails the check is refused here
 * and no handle is issued for it.
 */
FcOcctStatus fc_occt_fillet_all(FcOcctSession *session, uint64_t shape,
                                double radius, FcOcctCancelFn cancel,
                                void *cancel_context, uint64_t *out_shape,
                                FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Checks the measured solid count, opening membership and volume loss of one member.
 * A loss below 1e-7 of the volume before is integration noise. */
FcOcctStatus fc_occt_check_shell_member(size_t solid_count, int32_t opening_kept,
    int32_t require_loss, double volume_before, double removed_volume,
    FcOcctError *error) FC_OCCT_NOEXCEPT;

/*
 * Grow a wall of positive thickness in millimetres. A nonzero outward
 * selects sharp outward offsets. Open the named faces on their owning
 * solids or pass zero faces to enclose a cavity in a single solid.
 * The signed volume change is input minus output and may be negative.
 */
FcOcctStatus fc_occt_shell(FcOcctSession *session, uint64_t shape,
                           double thickness, int32_t outward, const uint64_t *open_faces,
                           size_t open_face_count, FcOcctCancelFn cancel,
                           void *cancel_context, uint64_t *out_shape,
                           double *out_removed_volume, FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Remove all selected faces in one operation or publish nothing. */
FcOcctStatus fc_occt_delete_faces(FcOcctSession *session, uint64_t shape,
                                  const uint64_t *faces, size_t count, FcOcctCancelFn cancel,
                                  void *cancel_context, uint64_t *out_shape,
                                  double *out_removed_volume, FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Ten doubles: entry centre, inward axis, diameter, length, bore and through flags. */
FcOcctStatus fc_occt_thread_cylinder(FcOcctSession *session, uint64_t shape, uint64_t face,
                                     double *geometry, FcOcctError *error) FC_OCCT_NOEXCEPT;
/* Same target builds the lip. A different target cuts the matching groove. */
FcOcctStatus fc_occt_snap(FcOcctSession *session, uint64_t base, uint64_t base_face,
                          uint64_t target, uint64_t target_face, int32_t ledge,
                          const double *dimensions, FcOcctCancelFn cancel, void *token,
                          uint64_t *out_shape, double *removed, FcOcctError *error) FC_OCCT_NOEXCEPT;
FcOcctStatus fc_occt_grid(FcOcctSession *session, uint64_t stock, uint64_t face,
                          uint32_t sides, double size, double wall, double margin, double depth,
                          FcOcctCancelFn cancel, void *token, uint64_t *out_shape,
                          double *removed, FcOcctError *error) FC_OCCT_NOEXCEPT;
FcOcctStatus fc_occt_joint(FcOcctSession *session, uint64_t base, uint64_t base_face,
                          uint64_t target, uint64_t target_face,
                          const double *dimensions, FcOcctCancelFn cancel, void *token,
                          uint64_t *out_shape, double *removed, FcOcctError *error) FC_OCCT_NOEXCEPT;
FcOcctStatus fc_occt_lip(FcOcctSession *session, uint64_t rim, uint64_t rim_face,
                         uint64_t target, uint64_t target_face, double height, double thickness,
                         double clearance, double draft, double fillet, FcOcctCancelFn cancel,
                         void *token, uint64_t *out_shape, double *removed,
                         FcOcctError *error) FC_OCCT_NOEXCEPT;
FcOcctStatus fc_occt_thread(FcOcctSession *session, uint64_t shape, uint64_t face,
                            double size, double pitch, double length, double gap,
                            int32_t left, int32_t reverse, int32_t chamfer, int32_t cosmetic,
                            FcOcctCancelFn cancel, void *token, uint64_t *out_shape,
                            double *removed, FcOcctError *error) FC_OCCT_NOEXCEPT;

/* Offset along each face normal. Report an interfering source face or UINT64_MAX. */
FcOcctStatus fc_occt_move_faces(FcOcctSession *session, uint64_t shape,
                                const uint64_t *faces, size_t count, double distance,
                                FcOcctCancelFn cancel, void *cancel_context, uint64_t *out_shape,
                                double *out_removed_volume, uint64_t *out_problem_face,
                                FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Taper faces together. On failure out_problem_face is the source sub-shape
 * handle for a reported face or UINT64_MAX if the builder supplied none. */
FcOcctStatus fc_occt_draft(FcOcctSession *session, uint64_t shape,
                           const uint64_t *faces, size_t count, const FcOcctPlane *plane,
                           int32_t reversed, double angle, FcOcctCancelFn cancel,
                           void *cancel_context, uint64_t *out_shape, double *out_removed_volume,
                           uint64_t *out_problem_face, FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/*
 * Whether Open CASCADE considers a shape well formed.
 *
 * Offered so a caller can assert about shapes this bridge did not just build,
 * and so a corpus can say which inputs were sound before blaming an operation
 * for what came out.
 */
FcOcctStatus fc_occt_shape_is_valid(FcOcctSession *session, uint64_t shape,
                                    uint8_t *out_valid,
                                    FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/*
 * Triangulates a shape, reporting which face, edge and vertex each element
 * belongs to. With viewport = 1, perforated planes may use a batch algorithm
 * with a clean Watson retry. File writers pass 0.
 *
 * On success `*out_mesh` receives a bridge-owned result handle; read its
 * arrays with `fc_occt_mesh_view` and release it with `fc_occt_mesh_free`. On
 * failure or cancellation `*out_mesh` is set to null and nothing is leaked.
 *
 * Every call meshes from a clean shape and removes transient triangulation on
 * exit (including error and cancel paths). Open CASCADE otherwise reuses a
 * prior finer triangulation for a later coarse request, making the result
 * depend on call order rather than these parameters, and retained
 * triangulation alters later B-Rep serialisation. `relative` is the
 * fixed-width boolean 0 or 1; every other value is refused.
 *
 * Vertices are never shared between faces, so every triangle belongs to
 * exactly one range and a caller can draw one face without touching another's
 * data.
 *
 * The face of each range is reported as a sub-shape identifier of this
 * session, the same kind `fc_occt_extrude` hands out, so a caller that already
 * knows which face its name refers to can find that face's triangles without
 * comparing geometry.
 *
 * Normals are computed here rather than read back: on OCCT 7.9.3 the
 * triangulation a mesher produces carries none. A node's normal is the
 * average of the triangles meeting at it within its own face, which is exact
 * for a plane and smooth across a cylinder.
 *
 * Orientation is applied, not assumed. Five of a prism's six faces come back
 * REVERSED, so a caller that trusted the stored winding would light most of
 * the solid inside out. Reversed faces have their winding swapped and their
 * normals negated here, and each face's location is applied to its nodes.
 *
 * Cancellation: unlike a prism, the mesher does poll the progress indicator —
 * 32 times for a six-faced box on 7.9.3 — so `cancel` can stop this operation
 * partway rather than only between operations.
 *
 * Edge segments come from BRep_Tool::PolygonOnTriangulation, which stores a
 * polyline of triangulation nodes for each edge of each face. Measured on
 * 7.9.3 across a prism, a half cylinder, a cylinder, a sphere, a torus, a
 * filleted plate, a shelled plate and five STEP fixtures: of 205 topological
 * edges and 403 edge-face sides, every side had a polygon, and no polygon
 * named a node outside its triangulation. So the association is read, never
 * inferred, and a missing polygon is reported as a failure rather than
 * patched over.
 *
 * TopLoc_Location is part of the query and not an optimisation. On the two
 * STEP assemblies, every one of the 125 sides loses its polygon if the face's
 * location is dropped and the identity location is passed instead; even the
 * plate loses 4 of 24.
 *
 * One topological edge is one identity. The two faces that meet at an edge
 * each carry their own polyline for it, and a seam edge carries two polylines
 * on the single face it lies on; all of them are reported under one
 * identifier, consolidated by TopoDS_Shape::IsSame, so orientation never
 * splits an edge into two. Each edge's segments are ordered as the polylines
 * are, face by face in the order the faces were packed.
 */
FcOcctStatus fc_occt_tessellate(
    FcOcctSession *session, uint64_t shape, double linear_deflection,
    double angular_deflection, uint8_t relative, uint8_t viewport,
    FcOcctCancelFn cancel,
    void *cancel_context, FcOcctMesh **out_mesh,
    FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Store the B-Rep and each requested elementary sub-shape in one compound in a
 * single pass. Slot zero is the root; out_slots records each sub-shape's
 * explicit position. Explicit members preserve location and IsSame identity,
 * including caps that share a TShape. Release `*out_bytes` with
 * `fc_occt_bytes_free`. */
FcOcctStatus fc_occt_encode_shape_named(
    FcOcctSession *session, uint64_t shape, const uint64_t *sub_shapes,
    size_t sub_shape_count, uint32_t *out_slots, FcOcctBytes **out_bytes,
    FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/*
 * Restores a shape and the sub-shapes named by their slots.
 *
 * `out_sub_shapes` receives one session-local identifier per requested slot
 * and must have room for `slot_count`, and `out_sub_kinds` receives what each
 * of them actually is, as an FcOcctSubShapeKind read off the restored shape.
 * Slot 0 is the shape itself and is refused here: it is not a sub-shape.
 *
 * Every entry of the archive is checked, including entries no slot asks for.
 * An archive holding anything other than faces, edges and vertices of its own
 * root is refused whole rather than read past.
 *
 * The restored shape still carries no history. This call returns the
 * sub-shapes the caller archived, and nothing about how they were made; a
 * semantic name is reattached by the layer that stored the slot table, not by
 * the kernel.
 */
FcOcctStatus fc_occt_decode_shape_named(
    FcOcctSession *session, const uint8_t *bytes, size_t length,
    const uint32_t *slots, size_t slot_count, uint64_t *out_shape,
    uint64_t *out_sub_shapes, int32_t *out_sub_kinds,
    FcOcctError *out_error) FC_OCCT_NOEXCEPT;

/* Drops a shape. Releasing an unknown or already-released identifier is not an
 * error: an unwinding caller must be able to release everything it might hold
 * without first working out what it actually holds. */
void fc_occt_release_shape(FcOcctSession *session,
                           uint64_t shape) FC_OCCT_NOEXCEPT;

/* How many shapes the session still holds. For tests: handles are opaque, so
 * "did anything leak" cannot be answered from outside without asking. */
size_t fc_occt_live_shape_count(const FcOcctSession *session) FC_OCCT_NOEXCEPT;

#ifdef __cplusplus
} /* extern "C" */
#endif

#undef FC_OCCT_NOEXCEPT

#endif /* FERRITECAD_OCCT_H */
