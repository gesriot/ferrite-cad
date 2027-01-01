// SPDX-License-Identifier: MIT
//! A picture of a model, complete and unchanging.
//!
//! A snapshot is built once from meshes and placements and is then read-only:
//! no public field, no `&mut` method, nothing to invalidate. A renderer handed
//! one can upload it, draw it and pick against it without asking whether the
//! model moved underneath, because it cannot have. Replacing a snapshot is how
//! the picture changes, and that is one atomic swap rather than a set of edits
//! whose intermediate states are drawable.
//!
//! # A pick names a definition, not a placement
//!
//! Four bolts in one plate are one definition and four placements, and clicking
//! any of them yields the same [`PickId`]. That is not a limitation being worked
//! around; it is the whole of what this build can honestly say. A definition has
//! an identity its source file wrote down, so a reference to one survives being
//! saved and re-imported. An occurrence has only its position in a tree, and a
//! reference to *that* would look durable while resting on an index that the
//! next import is free to renumber.
//!
//! So the information needed to tell two placements apart never reaches a pick
//! result. Not filtered out at the end – never carried, so no later change can
//! start leaking it by accident.

mod preview;

use std::collections::HashMap;

use ferritecad_kernel::Mesh;
use ferritecad_types::{CadError, CanonicalHasher, ContentHash, Result, Transform};

/// Floats per packed vertex: three of position, three of normal.
pub const VERTEX_FLOATS: usize = 6;

/// What a pick can identify.
///
/// Transient by construction: it indexes into the snapshot that produced it and
/// means nothing against any other. Deliberately not serialisable – see the
/// module documentation for why a durable pick would have to name a definition
/// through the document rather than through a picture of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PickId {
    raw: u32,
    snapshot: ContentHash,
}

impl PickId {
    /// What the background reads as, so an empty pick is not definition zero.
    pub const NOTHING: Self = Self {
        raw: 0,
        snapshot: ContentHash::from_bytes([0; 32]),
    };

    /// The value a pick buffer stores.
    pub fn to_raw(self) -> u32 {
        self.raw
    }

    /// Reads a value back out of a pick buffer.
    ///
    /// A value naming no definition in `snapshot` reads as
    /// [`NOTHING`][Self::NOTHING]: a pick buffer is written by a GPU and read
    /// back over a bus, and a value outside this snapshot's definition range
    /// must land on the background rather than on whichever definition it
    /// happens to number. The caller must decode a readback against the exact
    /// snapshot that rendered it: an in-range integer carries no generation.
    pub fn from_raw(raw: u32, snapshot: &RenderSnapshot) -> Self {
        match (raw as usize).checked_sub(1) {
            Some(definition) if definition < snapshot.meshes.len() => Self {
                raw,
                snapshot: snapshot.identity,
            },
            _ => Self::NOTHING,
        }
    }

    fn unbound(raw: u32) -> Self {
        Self {
            raw,
            snapshot: ContentHash::from_bytes([0; 32]),
        }
    }
}

/// One definition's triangles, in the form a vertex buffer wants them.
///
/// Interleaved rather than parallel: one buffer, one stride, one upload. The
/// mesh this came from keeps its own parallel arrays, which are the right shape
/// for the kernel to produce and the wrong shape to draw from.
#[derive(Debug, Clone, PartialEq)]
pub struct PackedMesh {
    pick_bases: [u32; 3],
    vertices: Vec<f32>,
    indices: Vec<u32>,
    /// Which face each vertex belongs to, as an identity of this snapshot.
    ///
    /// The kernel says which triangles make up which face, and that is the
    /// only place that knowledge exists: once a shape is released, the handles
    /// it named are gone, and a picture that had kept them would be holding
    /// numbers belonging to a session nobody can ask any more. What is kept is
    /// the partition itself, renumbered for this snapshot alone.
    ///
    /// Per vertex rather than per triangle because a fragment can be told
    /// which vertex it came from anywhere, and which *triangle* only where the
    /// adapter offers a capability that not every one does. A tessellation
    /// gives each face its own vertices – checked when packing, not assumed –
    /// so the two are the same statement about the same partition.
    face_of_vertex: Vec<u32>,
    /// Index counts of the kernel's face ranges, in range order.
    ///
    /// Kept separately from the vertex attribute because face ranges divide
    /// the index buffer, not the order vertices happen to be stored in. It is
    /// the exact partition hashed into the snapshot identity and the direct
    /// answer to how many faces this mesh has.
    face_index_counts: Vec<u32>,
    /// The visible boundary of every face, as pairs of vertex indices into
    /// the same vertices the triangles use.
    ///
    /// Derived once, while packing, from the partition the kernel already
    /// supplied. Within one face an undirected edge shared by two of its
    /// triangles is inside that face and is not drawn; one used by a single
    /// triangle is where the face stops. Counting within each face rather
    /// than across the mesh is what keeps the boundary between two faces:
    /// each of them owns its own copy of that edge, and both are boundaries.
    ///
    /// This is the boundary of a tessellation, not a B-Rep edge. It is drawn,
    /// and it is not what [`PackedMesh::edges`] identifies; the two answer
    /// different questions about the same picture and are kept apart.
    line_indices: Vec<u32>,
    /// The topological edges of this definition, when the kernel named them.
    ///
    /// `None` when the mesh arrived without an association. That is not the
    /// same as a definition proven to have no edges, which is `Some` of an
    /// association owning nothing, and the difference is kept because only one
    /// of the two entitles a later renderer to say "no edge here" rather than
    /// "no edge information here".
    edges: Option<PackedEdges>,
    /// The topological vertices of this definition, when the kernel named them.
    ///
    /// `None` when the mesh arrived without an association, which is not the
    /// same as a definition proven to have no corner. The difference is kept
    /// for the reason it is kept for the edges: only one of the two entitles a
    /// later layer to say "no corner here" rather than "nothing is known".
    corners: Option<PackedCorners>,
    min: [f32; 3],
    max: [f32; 3],
}

/// One definition's topological edges, renumbered for this snapshot alone.
///
/// The kernel's handles do not survive: a `SubShapeHandle` belongs to the
/// session that issued it, and a picture holding one would be holding a number
/// nobody can ask about once the shape is released. What is kept is the
/// partition — which segments belong together, and in what order — exactly as
/// [`PackedMesh::face_index_counts`] keeps the face partition.
#[derive(Debug, Clone, PartialEq)]
struct PackedEdges {
    /// Pairs of vertex indices, two per segment, into this mesh's vertices.
    segments: Vec<u32>,
    /// How many segments each edge owns, in edge order. The runs are
    /// contiguous and cover `segments` exactly, which the kernel checked and
    /// this preserves.
    segment_counts: Vec<u32>,
}

/// Which packed positions are which topological vertex, after packing.
///
/// The kernel's handles do not survive here either, for the reason they do not
/// survive in [`PackedEdges`]: a `SubShapeHandle` belongs to the session that
/// issued it. What is kept is the partition - how many positions each corner
/// owns and which ones - and nothing that outlives the picture.
///
/// Deliberately not a partition of the positions. Most nodes of a tessellation
/// lie inside a face and are no B-Rep vertex, so the occurrences cover only the
/// positions that really are corners.
#[derive(Debug, Clone, PartialEq)]
struct PackedCorners {
    /// Positions that are a corner, grouped by corner, in corner order.
    occurrences: Vec<u32>,
    /// How many occurrences each corner owns, in corner order. The runs are
    /// contiguous and cover `occurrences` exactly, which the kernel checked
    /// and this preserves.
    occurrence_counts: Vec<u32>,
}

fn runs<'a>(
    indices: &'a [u32],
    counts: &'a [u32],
    stride: usize,
) -> impl Iterator<Item = &'a [u32]> {
    counts.iter().scan(indices, move |tail, &count| {
        let (run, rest) = tail.split_at(count as usize * stride);
        *tail = rest;
        Some(run)
    })
}

impl PackedMesh {
    /// Offsets of the mesh's local face, edge and corner numbers in this picture.
    pub fn pick_bases(&self) -> [u32; 3] {
        self.pick_bases
    }

    /// Interleaved position and normal, [`VERTEX_FLOATS`] floats per vertex.
    pub fn vertices(&self) -> &[f32] {
        &self.vertices
    }

    pub fn indices(&self) -> &[u32] {
        &self.indices
    }

    pub fn vertex_count(&self) -> usize {
        self.vertices.len() / VERTEX_FLOATS
    }

    /// How many faces the kernel divided this mesh into.
    pub fn face_count(&self) -> usize {
        self.face_index_counts.len()
    }

    /// The identity of the face each vertex belongs to, in vertex order.
    ///
    /// For a renderer to hand to a shader as an attribute. The values mean
    /// nothing outside the snapshot that issued them, which is why nothing
    /// here hands out a raw number without one.
    pub fn faces_of_vertices(&self) -> &[u32] {
        &self.face_of_vertex
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    /// Pairs of vertex indices, two per boundary segment.
    pub fn line_indices(&self) -> &[u32] {
        &self.line_indices
    }

    /// How many boundary segments this mesh draws.
    pub fn line_count(&self) -> usize {
        self.line_indices.len() / 2
    }

    /// How many topological edges this definition has, or `None` when the
    /// kernel that produced it did not say.
    ///
    /// The two answers are different and a caller must be able to tell them
    /// apart: `Some(0)` is a definition with nothing to identify, and `None`
    /// is a definition nothing is known about.
    pub fn edge_count(&self) -> Option<usize> {
        self.edges.as_ref().map(|edges| edges.segment_counts.len())
    }

    /// The segments one topological edge of this definition draws, as pairs of
    /// vertex indices into the same vertices the triangles use.
    ///
    /// `None` when this definition has no association, or when `ordinal` names
    /// no edge of it.
    pub fn segments_of_edge(&self, ordinal: usize) -> Option<&[u32]> {
        let edges = self.edges.as_ref()?;
        let count = *edges.segment_counts.get(ordinal)? as usize;
        // Contiguous and in order, so an edge's own run begins after every
        // edge packed before it. Checked by the kernel before packing.
        let first: usize = edges.segment_counts[..ordinal]
            .iter()
            .map(|count| *count as usize)
            .sum();
        edges.segments.get(first * 2..(first + count) * 2)
    }

    /// How many topological vertices this definition has, or `None` when the
    /// kernel that produced it did not say.
    ///
    /// The two answers are different, exactly as they are for the edges:
    /// `Some(0)` is a definition proven to have no corner, and `None` is a
    /// definition nothing is known about.
    pub fn corner_count(&self) -> Option<usize> {
        self.corners
            .as_ref()
            .map(|corners| corners.occurrence_counts.len())
    }

    /// Every packed position one topological vertex of this definition is
    /// drawn at.
    ///
    /// `None` when this definition has no association, or when `ordinal` names
    /// no corner of it.
    pub fn occurrences_of_corner(&self, ordinal: usize) -> Option<&[u32]> {
        let corners = self.corners.as_ref()?;
        let count = *corners.occurrence_counts.get(ordinal)? as usize;
        // Contiguous and in order, so a corner's own run begins after every
        // corner packed before it. Checked by the kernel before packing.
        let first: usize = corners.occurrence_counts[..ordinal]
            .iter()
            .map(|count| *count as usize)
            .sum();
        corners.occurrences.get(first..first + count)
    }

    /// Traverse packed runs once when building a view of all edges or corners.
    pub fn edge_runs(&self) -> impl Iterator<Item = &[u32]> {
        self.edges
            .iter()
            .flat_map(|e| runs(&e.segments, &e.segment_counts, 2))
    }

    pub fn corner_runs(&self) -> impl Iterator<Item = &[u32]> {
        self.corners
            .iter()
            .flat_map(|c| runs(&c.occurrences, &c.occurrence_counts, 1))
    }

    /// The corners of this mesh's own bounding box, before any placement.
    ///
    /// Both are zero for an empty mesh, which is the only answer that is not a
    /// lie about geometry that is not there.
    pub fn bounds(&self) -> ([f32; 3], [f32; 3]) {
        (self.min, self.max)
    }
}

/// Where each face of a tessellation stops, as pairs of vertex indices.
///
/// One pass per face range. An undirected edge used by two triangles of the
/// same face is a seam of the triangulation and is not a boundary of anything
/// a person can see; one used by a single triangle is where that face ends,
/// whether at the silhouette of the solid or against a neighbouring face.
/// Counted face by face rather than over the whole mesh, which is the entire
/// difference between drawing where faces meet and drawing only the outline of
/// the body.
///
/// Refuses an edge used by more than two triangles of one face: such a
/// tessellation is not a surface, and there is no boundary to choose. Skips an
/// edge whose ends name the same vertex, which is a segment of no index length
/// and nothing anybody could see. Distinct coincident vertices remain distinct
/// here: welding them would invent a geometric tolerance this layer does not
/// own.
///
/// Emitted with the smaller index first and in the order the edges are first
/// met, so that the same mesh always packs to the same lines and the winding
/// of a triangle cannot change them.
fn face_boundaries(mesh: &Mesh) -> Result<Vec<u32>> {
    let mut lines = Vec::new();
    // Reused across faces: an edge belongs to the face being counted, and
    // clearing is cheaper than allocating one map per face.
    let mut seen: HashMap<(u32, u32), u32> = HashMap::new();
    let mut order: Vec<(u32, u32)> = Vec::new();

    for range in &mesh.faces {
        seen.clear();
        order.clear();
        let first = range.first_index as usize;
        let end = first + range.index_count as usize;
        for triangle in mesh.indices[first..end].as_chunks::<3>().0 {
            for corner in 0..3 {
                let (a, b) = (triangle[corner], triangle[(corner + 1) % 3]);
                if a == b {
                    continue;
                }
                let edge = (a.min(b), a.max(b));
                let count = seen.entry(edge).or_insert_with(|| {
                    order.push(edge);
                    0
                });
                *count += 1;
                if *count > 2 {
                    return Err(CadError::input(format!(
                        "face {} has an edge between vertices {} and {} shared by more than \
                         two of its triangles, which is not a surface and has no boundary",
                        range.face, edge.0, edge.1
                    )));
                }
            }
        }
        for edge in &order {
            if seen.get(edge).copied() == Some(1) {
                lines.push(edge.0);
                lines.push(edge.1);
            }
        }
    }
    Ok(lines)
}

/// A box being grown to hold everything put into it.
///
/// One implementation of "where is this in the world", used for the whole
/// picture and for any part of it. Two of these would be two answers to one
/// question, and the one nobody exercised would be the wrong one.
#[derive(Debug, Default)]
struct Extent {
    min: [f32; 3],
    max: [f32; 3],
    holds_anything: bool,
}

impl Extent {
    /// Adds one placement of one mesh.
    ///
    /// A mesh with no triangles is not somewhere: it has no corners to place,
    /// and treating its empty bounds as a point would put the middle of a
    /// picture wherever an empty definition happened to sit.
    fn include(&mut self, mesh: &PackedMesh, item: &DrawItem) {
        if mesh.indices.is_empty() {
            return;
        }

        let (low, high) = mesh.bounds();
        // Every corner, not just the two: a rotated box's extent is not the
        // transform of its extent.
        for corner in 0..8 {
            let point = [
                if corner & 1 == 0 { low[0] } else { high[0] },
                if corner & 2 == 0 { low[1] } else { high[1] },
                if corner & 4 == 0 { low[2] } else { high[2] },
            ];
            self.grow(apply(&item.transform, point));
        }
    }

    /// Adds one placement of the part of a mesh belonging to one face.
    ///
    /// Its own vertices, every one of them, rather than the corners of a box
    /// around the whole mesh. The same arithmetic as [`Self::include`] –
    /// transform, then grow – because two ways of placing a point are two
    /// answers to one question.
    fn include_face(&mut self, mesh: &PackedMesh, item: &DrawItem, face: u32) {
        for (vertex, owner) in mesh.face_of_vertex.iter().enumerate() {
            if *owner != face {
                continue;
            }
            let at = vertex * VERTEX_FLOATS;
            let Some(position) = mesh.vertices.get(at..at + 3) else {
                continue;
            };
            self.grow(apply(
                &item.transform,
                [position[0], position[1], position[2]],
            ));
        }
    }

    /// Grows the box to hold one placed point.
    fn grow(&mut self, placed: [f32; 3]) {
        if !self.holds_anything {
            self.min = [f32::INFINITY; 3];
            self.max = [f32::NEG_INFINITY; 3];
            self.holds_anything = true;
        }
        for (axis, value) in placed.into_iter().enumerate() {
            self.min[axis] = self.min[axis].min(value);
            self.max[axis] = self.max[axis].max(value);
        }
    }

    /// What was put in, or nothing if nothing was.
    fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        self.holds_anything.then_some((self.min, self.max))
    }
}

/// One face of one definition, for as long as this picture is on screen.
///
/// Like [`PickId`] and for the same reasons: it is bound to the snapshot that
/// issued it, it carries no number anyone outside can read, and it is not
/// serialisable. This layer has no durable name for a face: a document-aware
/// caller may resolve this value to a topology reference, but this is not one.
/// It says only "the face the pointer is over, in the picture on screen".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FacePickId {
    raw: u32,
    snapshot: ContentHash,
}

impl FacePickId {
    /// What the background and every unfaced pixel read as.
    pub const NOTHING: Self = Self {
        raw: 0,
        snapshot: ContentHash::from_bytes([0; 32]),
    };

    /// The value a face buffer stores.
    pub fn to_raw(self) -> u32 {
        self.raw
    }

    /// Reads a value back out of a face buffer.
    ///
    /// A number naming no face of `snapshot` reads as
    /// [`NOTHING`][Self::NOTHING]. The caller must decode against the exact
    /// snapshot that rendered it: an in-range integer carries no generation.
    pub fn from_raw(raw: u32, snapshot: &RenderSnapshot) -> Self {
        match (raw as usize).checked_sub(1) {
            Some(face) if face < snapshot.face_owner.len() => Self {
                raw,
                snapshot: snapshot.identity,
            },
            _ => Self::NOTHING,
        }
    }
}

/// One topological edge of one definition, for as long as this picture is on
/// screen.
///
/// The same kind of value as [`FacePickId`], for an edge of the model rather
/// than a face of it: bound to the picture that issued it, carrying no number
/// anyone outside can read, and not serialisable. It says "the edge the kernel
/// named, as this picture numbers it", and nothing that outlives the picture.
///
/// What it is *not* is a boundary of a tessellation. [`PackedMesh::line_indices`]
/// draws where faces stop, which is a property of the triangles; this
/// identifies an edge of the B-Rep, which the kernel had to say. A picture
/// whose kernel did not say has no edge identity at all, and every value here
/// resolves to nothing against it.
///
/// Numbered per definition, never per placement. A definition drawn four times
/// has one identity per edge, for the same reason a pick names a definition
/// rather than an occurrence — see the module documentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EdgePickId {
    raw: u32,
    snapshot: ContentHash,
}

impl EdgePickId {
    /// What every pixel on no edge reads as.
    pub const NOTHING: Self = Self {
        raw: 0,
        snapshot: ContentHash::from_bytes([0; 32]),
    };

    /// The value an edge buffer stores.
    pub fn to_raw(self) -> u32 {
        self.raw
    }

    /// Reads a value back out of an edge buffer.
    ///
    /// A number naming no edge of `snapshot` reads as
    /// [`NOTHING`][Self::NOTHING]. The caller must decode against the exact
    /// snapshot that rendered it: an in-range integer carries no generation.
    pub fn from_raw(raw: u32, snapshot: &RenderSnapshot) -> Self {
        match (raw as usize).checked_sub(1) {
            Some(edge) if edge < snapshot.edge_owner.len() => Self {
                raw,
                snapshot: snapshot.identity,
            },
            _ => Self::NOTHING,
        }
    }
}

/// One topological vertex of one definition, for as long as this picture is on
/// screen.
///
/// The same kind of value as [`EdgePickId`], for a corner of the model rather
/// than an edge of it: bound to the picture that issued it, carrying no number
/// anyone outside can read, and not serialisable. It says "the vertex the
/// kernel named, as this picture numbers it", and nothing that outlives the
/// picture. No kernel handle survives inside it.
///
/// What it is *not* is a node of the tessellation. Most packed positions lie
/// inside a face and are no B-Rep vertex at all; this identifies one of the
/// corners the kernel had to name. A picture whose kernel did not name them
/// has no vertex identity, and every value here resolves to nothing against it.
///
/// Numbered per definition, never per placement, for the reason every other
/// identity here is - see the module documentation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VertexPickId {
    raw: u32,
    snapshot: ContentHash,
}

impl VertexPickId {
    /// What every value naming no topological vertex reads as.
    pub const NOTHING: Self = Self {
        raw: 0,
        snapshot: ContentHash::from_bytes([0; 32]),
    };

    /// The value a buffer would store.
    pub fn to_raw(self) -> u32 {
        self.raw
    }

    /// Reads a value back against the picture it is claimed to belong to.
    ///
    /// A number naming no vertex of `snapshot` reads as
    /// [`NOTHING`][Self::NOTHING]. The caller must decode against the exact
    /// snapshot that issued it: an in-range integer carries no generation, so
    /// a value valid in another picture is refused here by its snapshot alone.
    pub fn from_raw(raw: u32, snapshot: &RenderSnapshot) -> Self {
        match (raw as usize).checked_sub(1) {
            Some(corner) if corner < snapshot.corner_owner.len() => Self {
                raw,
                snapshot: snapshot.identity,
            },
            _ => Self::NOTHING,
        }
    }
}

/// What one chosen mark on the picture is on, transiently.
///
/// Five states rather than several optional identities, because a definition,
/// one of its faces, one of its edges and one of its corners are different
/// things to draw and must not be told apart by whichever fields happen to be
/// set. Nothing here is a row number or a face, edge or vertex ordinal: every
/// non-empty arm carries an identity bound to the picture that issued it.
///
/// Deliberately only what is chosen. [`Hovered`] is a separate type because a
/// question and a choice have different precedence and lifetimes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Marked {
    #[default]
    Nothing,
    /// A whole definition, as a list of definitions can say.
    Definition(PickId),
    /// One face, as only a pixel can say.
    Face(FacePickId),
    /// One topological edge, as only a pixel of a line can say.
    ///
    /// A choice rather than a question: an edge reaches this type only once
    /// the document has a durable name for it, which is decided a layer up.
    Edge(EdgePickId),
    /// One topological vertex, as only a pixel inside its aperture can say.
    ///
    /// A choice on the same terms as an edge: a corner reaches this type only
    /// once the document has a durable name for it, which is decided a layer
    /// up. Numbered per definition, so every placement and every face-local
    /// occurrence of one corner carries this one identity.
    Vertex(VertexPickId),
}

impl Marked {
    /// The same mark, resolved against the picture about to be drawn.
    ///
    /// An identity of another picture, of a picture that has been replaced, or
    /// of nothing at all is [`Nothing`][Self::Nothing] here. One place, so a
    /// renderer, a reducer and an inspector cannot each decide differently
    /// what a stale identity means.
    pub fn known_to(self, snapshot: &RenderSnapshot) -> Self {
        match self {
            Self::Nothing => Self::Nothing,
            Self::Definition(pick) => match snapshot.definition(pick) {
                Some(_) => self,
                None => Self::Nothing,
            },
            Self::Face(face) => match snapshot.definition_of_face(face) {
                Some(_) => self,
                None => Self::Nothing,
            },
            Self::Edge(edge) => match snapshot.definition_of_edge(edge) {
                Some(_) => self,
                None => Self::Nothing,
            },
            Self::Vertex(vertex) => match snapshot.definition_of_vertex(vertex) {
                Some(_) => self,
                None => Self::Nothing,
            },
        }
    }
}

/// What one mark on the picture is a question about, transiently.
///
/// A type of its own rather than a second use of [`Marked`]. That separation
/// is the point: `Marked` is what a person has *chosen*, while this is the
/// short-lived answer to a pointer question. The two now carry the same five
/// arms, and that is exactly why they must stay apart: sharing one type would
/// let question and choice flow through the same APIs and blur their different
/// precedence and invalidation rules.
///
/// Every arm carries an identity bound to the picture that issued it, exactly
/// as [`Marked`] does, and none of them is a row number, a face ordinal or an
/// edge ordinal. Not serialisable: what the pointer is over is a fact about
/// one frame of one window.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Hovered {
    #[default]
    Nothing,
    /// A whole definition, as a list row can say.
    Definition(PickId),
    /// One face, as a pixel of the surface can say.
    Face(FacePickId),
    /// One topological edge, as a pixel of a line can say.
    Edge(EdgePickId),
    /// One topological vertex, as a pixel inside its aperture can say.
    Vertex(VertexPickId),
}

impl Hovered {
    /// The same question, resolved against the picture about to be drawn.
    ///
    /// An identity of another picture, of a picture that has been replaced, or
    /// of nothing at all is [`Nothing`][Self::Nothing] here. The same rule
    /// [`Marked::known_to`] applies to all five arms, so a stale answer
    /// cannot mark anything through either type.
    pub fn known_to(self, snapshot: &RenderSnapshot) -> Self {
        match self {
            Self::Nothing => Self::Nothing,
            Self::Definition(pick) => match snapshot.definition(pick) {
                Some(_) => self,
                None => Self::Nothing,
            },
            Self::Face(face) => match snapshot.definition_of_face(face) {
                Some(_) => self,
                None => Self::Nothing,
            },
            Self::Edge(edge) => match snapshot.definition_of_edge(edge) {
                Some(_) => self,
                None => Self::Nothing,
            },
            Self::Vertex(vertex) => match snapshot.definition_of_vertex(vertex) {
                Some(_) => self,
                None => Self::Nothing,
            },
        }
    }

    /// Which definition this question is about, if any.
    ///
    /// One resolution for all five arms, so a renderer deciding what to draw
    /// and a reducer deciding what to forget cannot disagree about which part
    /// of the picture a question concerns.
    pub fn definition(self, snapshot: &RenderSnapshot) -> Option<usize> {
        match self {
            Self::Nothing => None,
            Self::Definition(pick) => snapshot.definition(pick),
            Self::Face(face) => snapshot.definition_of_face(face),
            Self::Edge(edge) => snapshot.definition_of_edge(edge),
            Self::Vertex(vertex) => snapshot.definition_of_vertex(vertex),
        }
    }
}

/// Which definitions of one picture are drawn, for as long as it is on screen.
///
/// Per definition and not per placement: a definition drawn four times is one
/// thing, and hiding one of its four placements would be hiding something the
/// document does not describe.
///
/// Bound to the picture it was made for, like every other transient identity
/// here. A mask from another picture – including one drawn from geometry that
/// looks identical but means something else – applies to nothing, so a
/// replaced document cannot arrive with parts already missing.
///
/// Not serialisable, and not a document fact: what is hidden is what this
/// window is not showing at the moment, and reopening the document shows
/// everything again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Visibility {
    /// Indexed by definition. Empty means every definition is drawn, which is
    /// what a picture nobody has hidden anything in looks like.
    hidden: Vec<bool>,
    /// What `hidden` was immediately before the last change to it, or nothing
    /// when there has been no change to take back.
    ///
    /// History and not a second mask: nothing draws from it and nothing
    /// measures from it. It exists so that one accidental press does not
    /// destroy an arrangement that took several deliberate ones to build.
    ///
    /// One level, and consumed when it is used. A stack would be a general
    /// undo, which is a decision about the document and not about what this
    /// window is showing at the moment.
    previous: Option<Vec<bool>>,
    snapshot: ContentHash,
}

impl Default for Visibility {
    /// A mask belonging to no picture, which hides nothing in any of them.
    ///
    /// What a window holds before a document has been read.
    fn default() -> Self {
        Self {
            hidden: Vec::new(),
            previous: None,
            snapshot: ContentHash::from_bytes([0; 32]),
        }
    }
}

impl Visibility {
    /// Everything drawn, in this picture.
    pub fn new(snapshot: &RenderSnapshot) -> Self {
        Self {
            hidden: vec![false; snapshot.meshes.len()],
            previous: None,
            snapshot: snapshot.identity,
        }
    }

    /// Which definitions this picture is not drawing.
    ///
    /// Empty for a picture this mask was not made for, which is the safe
    /// answer in both directions: nothing is hidden that cannot be verified,
    /// and nothing is revealed that this mask has no business revealing.
    ///
    /// One rule, read by every path that draws and by the one that measures,
    /// so a hidden definition cannot be missing from a window and present in
    /// the extent a camera is framed to.
    pub fn hidden_in<'a>(&'a self, snapshot: &RenderSnapshot) -> &'a [bool] {
        if self.snapshot == snapshot.identity {
            &self.hidden
        } else {
            &[]
        }
    }

    /// Whether this definition of this picture is drawn.
    pub fn shows(&self, definition: usize, snapshot: &RenderSnapshot) -> bool {
        !self
            .hidden_in(snapshot)
            .get(definition)
            .copied()
            .unwrap_or(false)
    }

    /// Whether anything is hidden at all.
    pub fn anything_hidden(&self) -> bool {
        self.hidden.iter().any(|hidden| *hidden)
    }

    /// Whether this mark names a definition that currently draws geometry and
    /// can therefore be hidden.
    ///
    /// A definition may have a catalogue row and a transient pick while its
    /// mesh has no triangles or it has no placements. Such a definition is
    /// already nowhere in the picture. Calling that a successful Hide would
    /// change only the row label and enable Show all while changing no pixel.
    pub fn can_hide(&self, mark: Marked, snapshot: &RenderSnapshot) -> bool {
        self.hideable_definition(mark, snapshot).is_some()
    }

    /// Stops drawing whatever this mark is on, and says whether that changed
    /// anything.
    ///
    /// A face hides the definition it belongs to, not itself: this slice hides
    /// definitions, and hiding the one face a person could see of a part would
    /// leave the part on screen looking like a different part.
    ///
    /// Resolved through the picture, so nothing, a mark from a replaced
    /// picture and a mark from another picture all hide nothing. Hiding what
    /// is already hidden, or a definition that draws no geometry, is not a
    /// change.
    pub fn hide(&mut self, mark: Marked, snapshot: &RenderSnapshot) -> bool {
        let Some(definition) = self.hideable_definition(mark, snapshot) else {
            return false;
        };
        self.change(|hidden| hidden[definition] = true)
    }

    /// Whether Isolate would remove any geometry from this picture.
    ///
    /// True only when this mark names something still drawn and there is
    /// something else still drawn beside it. On its own, a definition is
    /// already isolated, and offering the action would be offering a press
    /// that changes no pixel.
    pub fn can_isolate(&self, mark: Marked, snapshot: &RenderSnapshot) -> bool {
        self.others_to_hide(mark, snapshot)
            .is_some_and(|others| !others.is_empty())
    }

    /// Stops drawing everything except whatever this mark is on, and says
    /// whether that changed anything.
    ///
    /// The same resolution as [`Self::hide`], applied the other way round: the
    /// mark names a definition that is still drawn, and every *other*
    /// definition still drawing geometry stops. A face isolates the part it is
    /// on, for the same reason it hides the part it is on.
    ///
    /// One way only. What was already hidden stays hidden – isolating is a way
    /// of removing distractions, not a way of revealing something – and
    /// definitions that draw nothing are already nowhere, so they are not
    /// newly marked as hidden. [`Self::show_all`] is how everything comes
    /// back.
    pub fn isolate(&mut self, mark: Marked, snapshot: &RenderSnapshot) -> bool {
        let Some(others) = self.others_to_hide(mark, snapshot) else {
            return false;
        };
        if others.is_empty() {
            return false;
        }
        self.change(|hidden| {
            for definition in others {
                hidden[definition] = true;
            }
        })
    }

    /// Whether this mark names a definition that could come back on screen.
    ///
    /// True only for something hidden that has geometry to return: a
    /// definition with no triangles or no placements is nowhere whatever this
    /// mask says, so drawing it again would change a row label and no pixel.
    pub fn can_show(&self, mark: Marked, snapshot: &RenderSnapshot) -> bool {
        self.showable_definition(mark, snapshot).is_some()
    }

    /// Draws one hidden definition again, and says whether that changed
    /// anything.
    ///
    /// Every placement of it and every face of it, because what was hidden was
    /// the definition. Everything else that is hidden stays hidden: this is
    /// the way back to one thing, and [`Self::show_all`] is the way back to
    /// all of them.
    ///
    /// Resolved through the picture, exactly as [`Self::hide`] is, so nothing,
    /// a mark from a replaced picture and a mark from another picture all show
    /// nothing. Showing what is already drawn is not a change.
    pub fn show(&mut self, mark: Marked, snapshot: &RenderSnapshot) -> bool {
        let Some(definition) = self.showable_definition(mark, snapshot) else {
            return false;
        };
        self.change(|hidden| hidden[definition] = false)
    }

    /// Whether the last change to what is drawn can be taken back.
    ///
    /// Answered for the picture on screen: history belongs to the mask that
    /// recorded it, and a mask that is not this picture's has nothing to say
    /// about it.
    pub fn can_undo(&self, snapshot: &RenderSnapshot) -> bool {
        self.snapshot == snapshot.identity && self.previous.is_some()
    }

    /// Puts back what was drawn before the last change, and says whether that
    /// happened.
    ///
    /// Exactly the previous arrangement, not an approximation of it and not
    /// everything: what was hidden before the last press is hidden again, and
    /// what was drawn is drawn again.
    ///
    /// One level, and the record is consumed. Pressing this twice does not
    /// oscillate between two pictures and does not redo: the second press has
    /// nothing to take back and says so.
    pub fn undo(&mut self, snapshot: &RenderSnapshot) -> bool {
        if self.snapshot != snapshot.identity {
            return false;
        }
        let Some(previous) = self.previous.take() else {
            return false;
        };
        self.hidden = previous;
        true
    }

    /// Draws everything again, and says whether that changed anything.
    pub fn show_all(&mut self) -> bool {
        self.change(|hidden| hidden.fill(false))
    }

    /// Where everything still drawn is, taken together.
    ///
    /// The same arithmetic as [`RenderSnapshot::bounds`], over fewer
    /// definitions. A model whose parts are all hidden is nowhere rather than
    /// at the origin, exactly as an empty picture is.
    pub fn bounds(&self, snapshot: &RenderSnapshot) -> Option<([f32; 3], [f32; 3])> {
        let hidden = self.hidden_in(snapshot);
        let mut extent = Extent::default();
        for item in &snapshot.items {
            if hidden.get(item.mesh).copied().unwrap_or(false) {
                continue;
            }
            extent.include(&snapshot.meshes[item.mesh], item);
        }
        extent.bounds()
    }

    /// Applies one change to what is drawn, and records what it replaced.
    ///
    /// The single place any of these operations may write the mask, which is
    /// what makes "every change can be taken back, and nothing else disturbs
    /// the record" one rule rather than five. A change that turns out to alter
    /// nothing is not a change: it writes no history, so an operation that
    /// found nothing to do cannot destroy the record of the one before it.
    fn change(&mut self, apply: impl FnOnce(&mut Vec<bool>)) -> bool {
        let before = self.hidden.clone();
        apply(&mut self.hidden);
        if self.hidden == before {
            return false;
        }
        self.previous = Some(before);
        true
    }

    /// Resolves one hide request all the way to geometry that is still drawn.
    fn hideable_definition(&self, mark: Marked, snapshot: &RenderSnapshot) -> Option<usize> {
        let definition = self.definition_of(mark, snapshot)?;
        self.draws(definition, snapshot).then_some(definition)
    }

    /// Resolves one show request all the way to geometry that would return.
    ///
    /// The mirror of [`Self::hideable_definition`], over the same resolution:
    /// hidden rather than drawn, and with something to draw either way.
    fn showable_definition(&self, mark: Marked, snapshot: &RenderSnapshot) -> Option<usize> {
        let definition = self.definition_of(mark, snapshot)?;
        if !self.hidden.get(definition).copied().unwrap_or(false) {
            return None;
        }
        self.has_geometry(definition, snapshot)
            .then_some(definition)
    }

    /// Which definition of this picture a mark names, if any.
    ///
    /// One place, so every operation here agrees about what a mark from
    /// another picture, from a replaced picture, or from nothing at all means:
    /// no definition, and therefore no change.
    fn definition_of(&self, mark: Marked, snapshot: &RenderSnapshot) -> Option<usize> {
        if self.snapshot != snapshot.identity {
            return None;
        }
        match mark.known_to(snapshot) {
            Marked::Nothing => None,
            Marked::Definition(pick) => snapshot.definition(pick),
            Marked::Face(face) => snapshot.definition_of_face(face),
            Marked::Edge(edge) => snapshot.definition_of_edge(edge),
            Marked::Vertex(vertex) => snapshot.definition_of_vertex(vertex),
        }
    }

    /// What Isolate would stop drawing, for a mark that names something drawn.
    ///
    /// `None` when the mark itself resolves to nothing still drawn, which is
    /// the same refusal [`Self::hide`] makes and for the same reasons. An
    /// empty list means the mark is the only thing on screen already.
    fn others_to_hide(&self, mark: Marked, snapshot: &RenderSnapshot) -> Option<Vec<usize>> {
        let keep = self.hideable_definition(mark, snapshot)?;
        Some(
            (0..self.hidden.len())
                .filter(|definition| *definition != keep && self.draws(*definition, snapshot))
                .collect(),
        )
    }

    /// Whether this definition is currently putting anything on screen.
    ///
    /// Drawn, and with something to draw. A definition whose mesh has no
    /// triangles, or which is placed nowhere, is already absent from every
    /// pixel: hiding it would change a row label and nothing else, so no
    /// operation here counts it as something that can be removed.
    fn draws(&self, definition: usize, snapshot: &RenderSnapshot) -> bool {
        if self.hidden.get(definition).copied().unwrap_or(true) {
            return false;
        }
        self.has_geometry(definition, snapshot)
    }

    /// Whether this definition has anything to put on screen at all.
    ///
    /// A property of the picture rather than of this mask: it is as true of a
    /// hidden definition as of a drawn one, which is what lets one rule serve
    /// both directions.
    fn has_geometry(&self, definition: usize, snapshot: &RenderSnapshot) -> bool {
        snapshot
            .pick_of(definition)
            .and_then(|pick| snapshot.bounds_of(pick))
            .is_some()
    }
}

/// One placement of one definition, ready to draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DrawItem {
    /// Which packed mesh to draw.
    pub mesh: usize,
    /// The composed world placement, column-major, as a GPU expects it.
    pub transform: [f32; 16],
    /// Linear RGB and alpha. Linear because that is what the importer read out
    /// of the file; converting it here would guess at a transfer function.
    pub colour: [f32; 4],
    /// What clicking this draws identifies, which is its definition.
    pub pick: PickId,
}

/// Everything needed to draw one view of a model, and nothing that can change.
#[derive(Debug, Clone, PartialEq)]
pub struct RenderSnapshot {
    meshes: std::sync::Arc<Vec<PackedMesh>>,
    items: Vec<DrawItem>,
    /// Which definition each face belongs to, indexed by identity minus one.
    face_owner: Vec<usize>,
    /// Which definition each topological edge belongs to, indexed by identity
    /// minus one.
    ///
    /// One vector, so an edge identity and the definition it belongs to cannot
    /// disagree: the definition is looked up from the identity rather than
    /// carried beside it.
    edge_owner: Vec<usize>,
    /// Which definition each topological vertex belongs to, indexed by
    /// identity minus one, and kept for the reason `edge_owner` is.
    corner_owner: Vec<usize>,
    min: [f32; 3],
    max: [f32; 3],
    has_geometry: bool,
    identity: ContentHash,
}

impl RenderSnapshot {
    /// The same picture seen in a component's editing coordinates. No
    /// change of document, topology, draw order or pick domain. The GPU
    /// keeps the original vertex buffers as well.
    pub fn editing_view(&self, to_local: &Transform, active: usize) -> Result<Self> {
        let mut view = self.clone();
        let mut extent = Extent::default();
        for (index, item) in view.items.iter_mut().enumerate() {
            let placement = Transform::from_rows(std::array::from_fn(|i| {
                std::array::from_fn(|j| f64::from(item.transform[j * 4 + i]))
            }))?;
            item.transform = column_major(&placement.then(to_local)?)?;
            if index != active {
                item.colour = [0.82, 0.86, 0.91, 1.];
            }
            ensure_placeable(&item.transform, &view.meshes[item.mesh])?;
            extent.include(&view.meshes[item.mesh], item);
        }
        if let Some((min, max)) = extent.bounds() {
            view.min = min;
            view.max = max;
        }
        Ok(view)
    }

    pub fn meshes(&self) -> &[PackedMesh] {
        &self.meshes
    }

    /// The draw list, in the order the placements were added.
    ///
    /// That order is the caller's – document order, in practice – and is kept
    /// rather than sorted. Two builds of the same input produce the same list,
    /// which is what lets one frame be compared with another.
    pub fn draws(&self) -> &[DrawItem] {
        &self.items
    }

    pub fn is_empty(&self) -> bool {
        !self.has_geometry
    }

    /// The world-space bounds of everything drawn, or `None` when nothing is.
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        self.has_geometry.then_some((self.min, self.max))
    }

    /// The identity of one of this snapshot's definitions.
    ///
    /// The way anything other than a click asks for a definition: a list can
    /// say which row was pressed, and this turns that into the same kind of
    /// value a pick buffer yields. Checked against this snapshot for the same
    /// reason [`Self::definition`] is – a number naming a definition of some
    /// other picture would otherwise resolve here into whatever occupies it.
    ///
    /// What comes back is bound to this snapshot and outlives nothing. The
    /// index does not appear in it and cannot be recovered from it by anything
    /// but this snapshot, which is what keeps a row's position out of every
    /// durable thing a selection can become.
    pub fn pick_of(&self, definition: usize) -> Option<PickId> {
        if definition >= self.meshes.len() {
            return None;
        }
        // The same numbering `definition` reads back, and the reason zero is
        // the background rather than the first definition.
        let raw = u32::try_from(definition.checked_add(1)?).ok()?;
        Some(PickId {
            raw,
            snapshot: self.identity,
        })
    }

    /// Where everything drawn as this definition is, taken together.
    ///
    /// Every placement of it and no other definition, which is what a
    /// selection means: a pick names a definition, so what it covers is
    /// wherever that definition appears. One placement of four is not the
    /// answer, and neither is the whole picture.
    ///
    /// Resolved through this snapshot alone. Nothing, a pick from a picture
    /// that has been replaced and a pick from another picture all name no
    /// definition here, and none of them is a place. A definition with no
    /// triangles is nowhere rather than at the origin.
    pub fn bounds_of(&self, pick: PickId) -> Option<([f32; 3], [f32; 3])> {
        let definition = self.definition(pick)?;
        let mut extent = Extent::default();
        for item in self.items.iter().filter(|item| item.mesh == definition) {
            extent.include(&self.meshes[definition], item);
        }
        extent.bounds()
    }

    /// The definition a face belongs to, if this picture issued that face.
    ///
    /// Resolved here and nowhere else, for the same reason a definition is: a
    /// number that named a face of another picture would land on whichever
    /// face occupies it in this one.
    pub fn definition_of_face(&self, face: FacePickId) -> Option<usize> {
        if face.snapshot != self.identity {
            return None;
        }
        let index = (face.raw as usize).checked_sub(1)?;
        self.face_owner.get(index).copied()
    }

    /// How many faces this picture divides its definitions into.
    pub fn face_count(&self) -> usize {
        self.face_owner.len()
    }

    /// The identity this picture gave one face of one definition.
    ///
    /// The inverse of [`Self::definition_of_face`], and the only way to learn
    /// this picture's numbering from outside. A loader that knows what the
    /// kernel called each face of a mesh needs it to say the same thing about
    /// the picture; computing the number itself would be a second account of
    /// the numbering, and the one nobody exercised would drift.
    pub fn face_of(&self, definition: usize, ordinal: usize) -> Option<FacePickId> {
        let mesh = self.meshes.get(definition)?;
        if ordinal >= mesh.face_count() {
            return None;
        }
        let raw = mesh.pick_bases[0] + u32::try_from(ordinal).ok()? + 1;
        Some(FacePickId {
            raw,
            snapshot: self.identity,
        })
    }

    /// Triangle indices of this face in its definition's packed mesh.
    pub fn indices_of_face(&self, face: FacePickId) -> Option<&[u32]> {
        let mesh = &self.meshes[self.definition_of_face(face)?];
        let ordinal = (face.raw - mesh.pick_bases[0] - 1) as usize;
        // Mesh validation requires the face ranges to partition the indices in order.
        let first = mesh.face_index_counts[..ordinal]
            .iter()
            .map(|&n| n as usize)
            .sum::<usize>();
        mesh.indices
            .get(first..first + mesh.face_index_counts[ordinal] as usize)
    }

    /// Bounds for a feature in the coordinate system of its own body.
    /// Multiple instances of a face must not enlarge a sketch on that face.
    pub fn local_face_bounds(&self, face: FacePickId) -> Option<([f32; 3], [f32; 3])> {
        let definition = self.definition_of_face(face)?;
        let mut local = *self.items.iter().find(|item| item.mesh == definition)?;
        local.transform = column_major(&Transform::IDENTITY).ok()?;
        let mut extent = Extent::default();
        extent.include_face(&self.meshes[definition], &local, face.raw);
        extent.bounds()
    }

    /// Where one face of one definition is, in every placement of it.
    ///
    /// The face's own triangles rather than its definition's box: selecting a
    /// face and being shown the whole part would be showing something else.
    /// Every placement, for the same reason [`Self::bounds_of`] covers every
    /// placement – a face belongs to a definition, so it is wherever that
    /// definition appears.
    ///
    /// A face of another picture is nowhere, exactly as a pick from another
    /// picture names nothing.
    pub fn bounds_of_face(&self, face: FacePickId) -> Option<([f32; 3], [f32; 3])> {
        let definition = self.definition_of_face(face)?;
        let mesh = &self.meshes[definition];
        let mut extent = Extent::default();
        for item in self.items.iter().filter(|item| item.mesh == definition) {
            extent.include_face(mesh, item, face.raw);
        }
        extent.bounds()
    }

    /// The definition a topological edge belongs to, if this picture issued
    /// that edge.
    ///
    /// Resolved here and nowhere else, exactly as a face is: an identity from
    /// another picture, or from one that has been replaced, names no edge here
    /// rather than whichever edge occupies its number.
    pub fn definition_of_edge(&self, edge: EdgePickId) -> Option<usize> {
        if edge.snapshot != self.identity {
            return None;
        }
        let index = (edge.raw as usize).checked_sub(1)?;
        self.edge_owner.get(index).copied()
    }

    /// How many topological edges this picture has identities for.
    pub fn edge_count(&self) -> usize {
        self.edge_owner.len()
    }

    /// The identity this picture gave one topological edge of one definition.
    ///
    /// The inverse of [`Self::definition_of_edge`], and the only way to learn
    /// this picture's edge numbering from outside. `None` for a definition
    /// whose mesh carried no edge association, which is the answer that keeps
    /// "nothing is known here" distinct from "there is no edge here".
    pub fn edge_of(&self, definition: usize, ordinal: usize) -> Option<EdgePickId> {
        let mesh = self.meshes.get(definition)?;
        if ordinal >= mesh.edge_count()? {
            return None;
        }
        let raw = mesh.pick_bases[1] + u32::try_from(ordinal).ok()? + 1;
        Some(EdgePickId {
            raw,
            snapshot: self.identity,
        })
    }

    /// Which definition a topological vertex belongs to.
    ///
    /// `None` for [`VertexPickId::NOTHING`], for an identity of another
    /// picture, and for one this picture never issued.
    pub fn definition_of_vertex(&self, vertex: VertexPickId) -> Option<usize> {
        if vertex.snapshot != self.identity {
            return None;
        }
        let index = (vertex.raw as usize).checked_sub(1)?;
        self.corner_owner.get(index).copied()
    }

    /// How many topological vertices this picture has identities for.
    pub fn vertex_count(&self) -> usize {
        self.corner_owner.len()
    }

    /// The identity this picture gave one topological vertex of one definition.
    ///
    /// The inverse of [`Self::definition_of_vertex`]. `None` for a definition
    /// whose mesh carried no vertex association, which is the answer that keeps
    /// "nothing is known here" distinct from "there is no corner here".
    pub fn vertex_of(&self, definition: usize, ordinal: usize) -> Option<VertexPickId> {
        let mesh = self.meshes.get(definition)?;
        if ordinal >= mesh.corner_count()? {
            return None;
        }
        let raw = mesh.pick_bases[2] + u32::try_from(ordinal).ok()? + 1;
        Some(VertexPickId {
            raw,
            snapshot: self.identity,
        })
    }

    /// Every packed position one identified vertex is drawn at, in its
    /// definition's own vertices.
    ///
    /// The whole of what this layer knows about a corner, resolved from an
    /// identity alone. A vertex of another picture is drawn nowhere here.
    pub fn occurrences_of_vertex(&self, vertex: VertexPickId) -> Option<&[u32]> {
        let definition = self.definition_of_vertex(vertex)?;
        let before: usize = self.meshes[..definition]
            .iter()
            .map(|mesh| mesh.corner_count().unwrap_or(0))
            .sum();
        let ordinal = (vertex.raw as usize).checked_sub(1)?.checked_sub(before)?;
        self.meshes[definition].occurrences_of_corner(ordinal)
    }

    /// The segments one identified edge draws, as pairs of vertex indices into
    /// its definition's packed vertices.
    ///
    /// The whole of what this layer knows about an edge, resolved from an
    /// identity alone. An edge of another picture draws nothing here.
    pub fn segments_of_edge(&self, edge: EdgePickId) -> Option<&[u32]> {
        let definition = self.definition_of_edge(edge)?;
        let before: usize = self.meshes[..definition]
            .iter()
            .map(|mesh| mesh.edge_count().unwrap_or(0))
            .sum();
        let ordinal = (edge.raw as usize).checked_sub(1)?.checked_sub(before)?;
        self.meshes[definition].segments_of_edge(ordinal)
    }

    /// Whether one topological edge is a boundary of one face.
    ///
    /// Read out of the partition the picture was packed with: an edge's
    /// segments name vertices, every vertex belongs to exactly one face, and
    /// the faces so named are the faces that edge bounds. No coordinate is
    /// compared and no kernel handle is consulted.
    ///
    /// The answer is a property of the edge and not of either side of it. An
    /// edge shared by two faces bounds both, so both of its face-side
    /// representations get the same answer, and a rule resting on this cannot
    /// depend on which of two coincident lines happened to be drawn last.
    ///
    /// Both must belong to this picture, and to the same definition of it: an
    /// edge of one part does not bound a face of another.
    pub fn edge_bounds_face(&self, edge: EdgePickId, face: FacePickId) -> bool {
        let Some(definition) = self.definition_of_edge(edge) else {
            return false;
        };
        if self.definition_of_face(face) != Some(definition) {
            return false;
        }
        let Some(segments) = self.segments_of_edge(edge) else {
            return false;
        };
        let mesh = &self.meshes[definition];
        segments
            .iter()
            .any(|vertex| mesh.face_of_vertex.get(*vertex as usize).copied() == Some(face.raw))
    }

    /// Whether one topological vertex is a corner of one face.
    ///
    /// Read from the partitions already packed: every position belongs to
    /// exactly one face, and a corner's occurrences are positions, so the
    /// faces a corner touches are the faces its occurrences belong to. No
    /// coordinate, no ordinal and no traversal order takes part.
    pub fn vertex_touches_face(&self, vertex: VertexPickId, face: FacePickId) -> bool {
        let Some(definition) = self.definition_of_vertex(vertex) else {
            return false;
        };
        if self.definition_of_face(face) != Some(definition) {
            return false;
        }
        let Some(occurrences) = self.occurrences_of_vertex(vertex) else {
            return false;
        };
        let mesh = &self.meshes[definition];
        occurrences
            .iter()
            .any(|index| mesh.face_of_vertex.get(*index as usize).copied() == Some(face.raw))
    }

    /// Whether one topological vertex is an end of one topological edge.
    ///
    /// Read the same way: an edge's segments name positions, and the only
    /// positions that are corners are the occurrences of some vertex, so a
    /// corner shared with an edge's segments is one of that edge's ends.
    pub fn vertex_ends_edge(&self, vertex: VertexPickId, edge: EdgePickId) -> bool {
        let Some(definition) = self.definition_of_vertex(vertex) else {
            return false;
        };
        if self.definition_of_edge(edge) != Some(definition) {
            return false;
        }
        let (Some(occurrences), Some(segments)) = (
            self.occurrences_of_vertex(vertex),
            self.segments_of_edge(edge),
        ) else {
            return false;
        };
        segments.iter().any(|index| occurrences.contains(index))
    }

    /// Where one topological edge of one definition is, in every placement.
    ///
    /// The edge's own segments and nothing else: neither the face it bounds
    /// nor the part it belongs to. Every placement, for the reason a face's
    /// bounds cover every placement – an edge belongs to a definition, so it
    /// is wherever that definition appears. The same `Extent` the rest of the
    /// framing uses, so a camera framed on an edge and one framed on a part
    /// are answering the same question in the same arithmetic.
    ///
    /// An edge of another picture, of a replaced one, or one whose segments
    /// are not there is nowhere rather than at the origin.
    pub fn bounds_of_edge(&self, edge: EdgePickId) -> Option<([f32; 3], [f32; 3])> {
        let definition = self.definition_of_edge(edge)?;
        let segments = self.segments_of_edge(edge)?;
        if segments.is_empty() {
            return None;
        }
        let mesh = &self.meshes[definition];
        let mut extent = Extent::default();
        for item in self.items.iter().filter(|item| item.mesh == definition) {
            for vertex in segments {
                let at = *vertex as usize * VERTEX_FLOATS;
                let Some(position) = mesh.vertices.get(at..at + 3) else {
                    continue;
                };
                extent.grow(apply(
                    &item.transform,
                    [position[0], position[1], position[2]],
                ));
            }
        }
        extent.bounds()
    }

    /// Where one topological vertex of one definition is, in every placement.
    ///
    /// Every packed occurrence of the corner and nothing else: not the edges
    /// it ends, not the faces it touches and not the part it belongs to. A
    /// corner of a box is drawn once per face meeting there and all of those
    /// are the same point, so the extent is a point when the placement is one
    /// and spans the placements when there are several. Every placement, for
    /// the reason a face's and an edge's bounds cover every placement - a
    /// corner belongs to a definition, so it is wherever that definition
    /// appears.
    ///
    /// The same [`Extent`] the rest of the framing uses, so a camera framed on
    /// a corner and one framed on a part are answering the same question in
    /// the same arithmetic.
    ///
    /// A corner of another picture, of a replaced one, one whose occurrences
    /// are not there, and one whose definition is placed nowhere is nowhere
    /// rather than at the origin.
    pub fn bounds_of_vertex(&self, vertex: VertexPickId) -> Option<([f32; 3], [f32; 3])> {
        let definition = self.definition_of_vertex(vertex)?;
        let occurrences = self.occurrences_of_vertex(vertex)?;
        if occurrences.is_empty() {
            return None;
        }
        let mesh = &self.meshes[definition];
        let mut extent = Extent::default();
        for item in self.items.iter().filter(|item| item.mesh == definition) {
            for occurrence in occurrences {
                let at = *occurrence as usize * VERTEX_FLOATS;
                let Some(position) = mesh.vertices.get(at..at + 3) else {
                    continue;
                };
                extent.grow(apply(
                    &item.transform,
                    [position[0], position[1], position[2]],
                ));
            }
        }
        extent.bounds()
    }

    /// The definition a pick identifies, if it identifies one.
    pub fn definition(&self, pick: PickId) -> Option<usize> {
        (pick.snapshot == self.identity)
            .then(|| (pick.raw as usize).checked_sub(1))
            .flatten()
            .filter(|index| *index < self.meshes.len())
    }
}

/// Collects meshes and placements into a snapshot.
///
/// Placements are added parent-first, each naming its parent by the value
/// [`place`][Self::place] returned for it, and world transforms are composed as
/// they arrive. A forward reference to a parent not yet added is refused rather
/// than deferred: a tree that has to be resolved in a second pass is a tree that
/// can contain a cycle.
#[derive(Debug, Default)]
pub struct SnapshotBuilder {
    meshes: Vec<PackedMesh>,
    items: Vec<DrawItem>,
    /// Opaque, deterministic meaning supplied by the layer interpreting the
    /// picture. It changes transient identities without putting that meaning
    /// into the snapshot itself.
    identity_context: Option<ContentHash>,
    /// The composed world transform of each placement, kept as `Transform` so
    /// composition stays in `f64` until the last moment.
    world: Vec<Transform>,
    /// The last face identity handed out. Numbered across the whole picture,
    /// so one face of one definition is one identity wherever it is placed.
    next_face: u32,
    /// Which definition each face belongs to, indexed by identity minus one.
    face_owner: Vec<usize>,
    /// The last topological edge identity handed out, numbered the same way
    /// and for the same reason.
    next_edge: u32,
    /// Which definition each topological edge belongs to, indexed by identity
    /// minus one.
    edge_owner: Vec<usize>,
    /// The last topological vertex identity handed out, and which definition
    /// each belongs to, numbered the same way and for the same reason.
    next_corner: u32,
    corner_owner: Vec<usize>,
}

impl SnapshotBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Binds this picture's transient identities to an interpreted context.
    ///
    /// Geometry alone is not always the whole meaning of a pixel. A document
    /// may attach a durable name to one face while another document draws the
    /// same triangles without that name. The layer that knows those names can
    /// supply their deterministic digest here; the viewport retains only the
    /// digest and can then refuse a pick decoded for the other interpretation.
    pub fn bind_identities_to(&mut self, context: ContentHash) -> Result<()> {
        if self.identity_context.is_some() {
            return Err(CadError::input(
                "a picture's transient identities cannot be bound twice",
            ));
        }
        self.identity_context = Some(context);
        Ok(())
    }

    /// Packs one definition's mesh and returns its index.
    ///
    /// The mesh is validated first. A renderer cannot check an index against a
    /// vertex count on the GPU, and the failure looks like a driver fault
    /// rather than like the mesh it came from.
    pub fn add_mesh(&mut self, mesh: &Mesh) -> Result<usize> {
        mesh.validate()?;

        let vertex_count = mesh.vertex_count();
        let mut vertices = Vec::with_capacity(vertex_count * VERTEX_FLOATS);
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];

        for vertex in 0..vertex_count {
            for axis in 0..3 {
                let value = mesh.positions[vertex * 3 + axis];
                if !value.is_finite() {
                    return Err(CadError::input(format!(
                        "vertex {vertex} has a position that is not finite, and a \
                         viewport cannot frame a model whose extent is unknown"
                    )));
                }
                min[axis] = min[axis].min(value);
                max[axis] = max[axis].max(value);
                vertices.push(value);
            }
            for axis in 0..3 {
                let value = mesh.normals[vertex * 3 + axis];
                if !value.is_finite() {
                    return Err(CadError::input(format!(
                        "vertex {vertex} has a normal that is not finite"
                    )));
                }
                vertices.push(value);
            }
        }

        if vertex_count == 0 {
            min = [0.0; 3];
            max = [0.0; 3];
        }

        // The kernel guarantees the ranges are contiguous, non-overlapping and
        // cover every triangle, and refuses the mesh otherwise. What is
        // recorded is that partition and nothing about the session that
        // computed it.
        //
        // Written per vertex, which is exact only if no vertex is shared by
        // two faces. A tessellation gives each face its own nodes, so it is;
        // and it is checked here rather than believed, because a mesh that
        // broke it would draw one face in another's colour and the cause
        // would be nowhere near the symptom.
        let added_faces = u32::try_from(mesh.faces.len())
            .map_err(|_| CadError::input("a picture cannot hold that many faces"))?;
        let next_face = self
            .next_face
            .checked_add(added_faces)
            .ok_or_else(|| CadError::input("a picture cannot hold that many faces"))?;
        let mut face_of_vertex = vec![0u32; vertex_count];
        for (ordinal, range) in mesh.faces.iter().enumerate() {
            // The final value was checked above, so each value on the way to
            // it is representable as well. Kept local until every vertex has
            // been checked: a refused mesh changes no builder state.
            let id = self.next_face + ordinal as u32 + 1;
            let first = range.first_index as usize;
            let end = first + range.index_count as usize;
            for index in &mesh.indices[first..end] {
                let vertex = *index as usize;
                let claimed = &mut face_of_vertex[vertex];
                if *claimed != 0 && *claimed != id {
                    return Err(CadError::input(
                        "a mesh whose faces share a vertex cannot be pictured face by face",
                    ));
                }
                *claimed = id;
            }
        }
        let face_index_counts = mesh.faces.iter().map(|range| range.index_count).collect();
        let line_indices = face_boundaries(mesh)?;

        // The kernel's edge partition, renumbered for this picture and
        // stripped of everything that named a session. The ranges were
        // checked to be contiguous, in order and complete before this, so the
        // counts alone say the same thing the ranges did.
        let packed_edges = mesh.edges.as_ref().map(|edges| PackedEdges {
            segments: edges.segments.clone(),
            segment_counts: edges
                .ranges
                .iter()
                .map(|range| range.segment_count)
                .collect(),
        });
        let added_edges = packed_edges.as_ref().map_or(0, |edges| {
            u32::try_from(edges.segment_counts.len()).unwrap_or(u32::MAX)
        });
        let next_edge = self
            .next_edge
            .checked_add(added_edges)
            .filter(|_| added_edges != u32::MAX)
            .ok_or_else(|| CadError::input("a picture cannot hold that many edges"))?;

        // The kernel's vertex partition, on the same terms. The ranges were
        // checked to be contiguous, in order, complete and free of two corners
        // claiming one position before this, so the counts alone say what the
        // ranges did.
        let packed_corners = mesh
            .topological_vertices
            .as_ref()
            .map(|corners| PackedCorners {
                occurrences: corners.occurrences.clone(),
                occurrence_counts: corners
                    .ranges
                    .iter()
                    .map(|range| range.occurrence_count)
                    .collect(),
            });
        let added_corners = packed_corners.as_ref().map_or(0, |corners| {
            u32::try_from(corners.occurrence_counts.len()).unwrap_or(u32::MAX)
        });
        let next_corner = self
            .next_corner
            .checked_add(added_corners)
            .filter(|_| added_corners != u32::MAX)
            .ok_or_else(|| CadError::input("a picture cannot hold that many vertices"))?;

        // Ordinals are per snapshot, so the same face of one definition is one
        // identity however many times the definition is placed.
        let pick_bases = [self.next_face, self.next_edge, self.next_corner];
        self.face_owner
            .resize(next_face as usize, self.meshes.len());
        self.next_face = next_face;
        // The same rule for edges, and for the same reason. A definition whose
        // mesh carried no association adds none, so its edges are not numbered
        // rather than numbered as absent.
        self.edge_owner
            .resize(next_edge as usize, self.meshes.len());
        self.next_edge = next_edge;
        // And the same for the corners.
        self.corner_owner
            .resize(next_corner as usize, self.meshes.len());
        self.next_corner = next_corner;

        self.meshes.push(PackedMesh {
            pick_bases,
            vertices,
            indices: mesh.indices.clone(),
            face_of_vertex,
            face_index_counts,
            line_indices,
            edges: packed_edges,
            corners: packed_corners,
            min,
            max,
        });
        Ok(self.meshes.len() - 1)
    }

    /// Places a definition, returning the index other placements name as parent.
    ///
    /// `local` is relative to `parent`, exactly as an imported scene records it.
    /// Composition happens here so a renderer never has to walk a tree, and so
    /// a placement's world transform is settled before anything can draw it.
    pub fn place(
        &mut self,
        mesh: usize,
        parent: Option<usize>,
        local: &Transform,
        colour: [f64; 3],
    ) -> Result<usize> {
        if mesh >= self.meshes.len() {
            return Err(CadError::input(format!(
                "placement names mesh {mesh}, and {} have been added",
                self.meshes.len()
            )));
        }

        let world = match parent {
            None => *local,
            Some(parent) => {
                let outer = self.world.get(parent).ok_or_else(|| {
                    CadError::input(format!(
                        "placement names parent {parent}, which has not been placed \
                         yet; parents are added before their children"
                    ))
                })?;
                local.then(outer)?
            }
        };

        let mut linear = [0.0f32; 4];
        for (slot, value) in linear.iter_mut().zip(colour) {
            if !value.is_finite() {
                return Err(CadError::input(
                    "a placement colour must be finite; a channel that is not \
                     would be uploaded as whatever the driver made of it",
                ));
            }
            let value = value as f32;
            if !value.is_finite() {
                return Err(CadError::input(
                    "a placement colour is outside the range a GPU can represent",
                ));
            }
            *slot = value;
        }
        linear[3] = 1.0;

        let transform = column_major(&world)?;
        let raw_pick = u32::try_from(mesh)
            .ok()
            .and_then(|value| value.checked_add(1))
            .ok_or_else(|| {
                CadError::input("there are too many definitions for a u32 pick buffer")
            })?;

        if !self.meshes[mesh].indices.is_empty() {
            ensure_placeable(&transform, &self.meshes[mesh])?;
        }

        self.items.push(DrawItem {
            mesh,
            transform,
            colour: linear,
            // The pick identifies the definition and has no way to say which
            // placement of it this is. See the module documentation.
            pick: PickId::unbound(raw_pick),
        });
        self.world.push(world);
        Ok(self.items.len() - 1)
    }

    /// Freezes what has been collected.
    pub fn build(mut self) -> RenderSnapshot {
        let mut extent = Extent::default();
        for item in &self.items {
            extent.include(&self.meshes[item.mesh], item);
        }
        let (min, max) = extent
            .bounds()
            .unwrap_or(([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]));
        let has_geometry = extent.bounds().is_some();

        let identity = snapshot_identity(&self.meshes, &self.items, self.identity_context.as_ref());
        for item in &mut self.items {
            item.pick.snapshot = identity;
        }

        RenderSnapshot {
            meshes: self.meshes.into(),
            items: self.items,
            face_owner: self.face_owner,
            edge_owner: self.edge_owner,
            corner_owner: self.corner_owner,
            min,
            max,
            has_geometry,
            identity,
        }
    }
}

/// A deterministic generation for CPU pick values.
///
/// It is deliberately absent from the raw GPU value: a pick target there must
/// stay a u32. A readback therefore retains the snapshot used for the draw,
/// while a `PickId` already decoded on the CPU refuses to resolve against a
/// different picture instead of silently keeping the same integer meaning.
fn snapshot_identity(
    meshes: &[PackedMesh],
    items: &[DrawItem],
    context: Option<&ContentHash>,
) -> ContentHash {
    let mut hasher = CanonicalHasher::new("ferritecad.render-snapshot");
    // Five: version two added faces but accidentally hashed runs in vertex
    // storage order, version three fixed that, version four binds the
    // transient identities to any opaque interpretation supplied by the
    // layer that knows what the picture means, and version five covers the
    // topological edge partition.
    //
    // The bump is a declaration rather than a repair. Version four hashed one
    // partition of a mesh; version five hashes two, and the second one carries
    // identities of its own — so a digest computed under the old rules is an
    // answer to a different question about the same triangles, and saying so
    // in the version costs nothing here. Nothing durable is keyed by this: a
    // snapshot identity exists to make a transient pick refuse a picture it
    // was not decoded against, and every one of them is rebuilt with its
    // picture.
    hasher.algorithm_version(6);
    hasher.field("identity_context");
    match context {
        Some(context) => {
            hasher.hash(context);
        }
        None => {
            hasher.str("none");
        }
    }
    hasher.field("meshes").u64(meshes.len() as u64);
    for mesh in meshes {
        hasher.field("vertices").u64(mesh.vertices.len() as u64);
        for value in &mesh.vertices {
            hasher.u64(u64::from(canonical_f32_bits(*value)));
        }
        hasher.field("indices").u64(mesh.indices.len() as u64);
        for index in &mesh.indices {
            hasher.u64(u64::from(*index));
        }
        // How many indices each face owns, in order. That is the partition
        // itself: where every boundary falls and how many there are. The
        // kernel's names for the faces are not hashed, because a handle
        // belongs to the session that issued it and two identical pictures
        // built twice would otherwise differ.
        hasher.field("faces").u64(mesh.face_count() as u64);
        for index_count in &mesh.face_index_counts {
            hasher.u64(u64::from(*index_count));
        }
        // The edge partition, on the same terms: which vertices each segment
        // joins, and how the segments divide between edges. Two pictures with
        // the same triangles whose kernels divided those segments differently
        // are different pictures, because an edge identity of one names
        // something else in the other.
        //
        // Whether there is an association at all is hashed first and
        // separately, so a definition nothing is known about cannot key the
        // same as one known to have no edges. Handles are not hashed, for the
        // same reason the faces' are not: they belong to a session, and two
        // identical pictures built twice would otherwise differ.
        match &mesh.edges {
            None => {
                hasher.field("edges").str("unknown");
            }
            Some(edges) => {
                hasher.field("edges").u64(edges.segment_counts.len() as u64);
                for segment_count in &edges.segment_counts {
                    hasher.u64(u64::from(*segment_count));
                }
                hasher
                    .field("edge_segments")
                    .u64(edges.segments.len() as u64);
                for index in &edges.segments {
                    hasher.u64(u64::from(*index));
                }
            }
        }
        // The vertex partition, on exactly the same terms as the edge one:
        // which positions are corners and how those divide between corners.
        // Two pictures with the same triangles whose kernels divided their
        // corners differently are different pictures, because a vertex
        // identity of one names something else in the other.
        //
        // Whether there is an association at all is hashed first and
        // separately, so a definition nothing is known about cannot key the
        // same as one proven to have no corner. Handles are not hashed, for
        // the reason the faces' and edges' are not.
        match &mesh.corners {
            None => {
                hasher.field("corners").str("unknown");
            }
            Some(corners) => {
                hasher
                    .field("corners")
                    .u64(corners.occurrence_counts.len() as u64);
                for occurrence_count in &corners.occurrence_counts {
                    hasher.u64(u64::from(*occurrence_count));
                }
                hasher
                    .field("corner_occurrences")
                    .u64(corners.occurrences.len() as u64);
                for index in &corners.occurrences {
                    hasher.u64(u64::from(*index));
                }
            }
        }
    }
    hasher.field("items").u64(items.len() as u64);
    for item in items {
        hasher.u64(item.mesh as u64);
        for value in item.transform.iter().chain(item.colour.iter()) {
            hasher.u64(u64::from(canonical_f32_bits(*value)));
        }
        hasher.u64(u64::from(item.pick.raw));
    }
    hasher.finish()
}

fn canonical_f32_bits(value: f32) -> u32 {
    if value == 0.0 { 0 } else { value.to_bits() }
}

/// A 3x4 row-major transform as the 4x4 column-major matrix a GPU wants.
fn column_major(transform: &Transform) -> Result<[f32; 16]> {
    let rows = transform.rows();
    let mut out = [0.0f32; 16];
    for column in 0..4 {
        for row in 0..3 {
            let value = rows[row][column] as f32;
            if !value.is_finite() {
                return Err(CadError::input(
                    "a placement transform is outside the range a GPU can represent",
                ));
            }
            out[column * 4 + row] = value;
        }
    }
    out[15] = 1.0;
    Ok(out)
}

/// Checks the same corner arithmetic a vertex shader will perform.
fn ensure_placeable(matrix: &[f32; 16], mesh: &PackedMesh) -> Result<()> {
    let (low, high) = mesh.bounds();
    for corner in 0..8 {
        let point = [
            if corner & 1 == 0 { low[0] } else { high[0] },
            if corner & 2 == 0 { low[1] } else { high[1] },
            if corner & 4 == 0 { low[2] } else { high[2] },
        ];
        if apply(matrix, point).iter().any(|value| !value.is_finite()) {
            return Err(CadError::input(
                "a placement would overflow while a GPU transforms its vertices",
            ));
        }
    }
    Ok(())
}

/// Applies a column-major matrix to a point.
fn apply(matrix: &[f32; 16], point: [f32; 3]) -> [f32; 3] {
    let mut out = [0.0f32; 3];
    for (row, value) in out.iter_mut().enumerate() {
        *value = matrix[row] * point[0]
            + matrix[4 + row] * point[1]
            + matrix[8 + row] * point[2]
            + matrix[12 + row];
    }
    out
}
