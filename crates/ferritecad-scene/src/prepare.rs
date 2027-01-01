// SPDX-License-Identifier: MIT
//! The one way a stored document becomes geometry.
//!
//! Two things are built from a document: the picture a viewport draws and the
//! scene an interchange writer is handed. They want different values out of
//! the same work, and the work is the expensive and delicate half: one
//! read-only open, one cold rebuild, one reading of each stored STEP source,
//! one canonical identity per definition, one tessellation per definition
//! however many places it appears, one policy about which tessellation refusal
//! may become an explicit omission, and one release of every shape on success,
//! failure and cancellation.
//!
//! Writing that twice would be writing two answers to the same question, and
//! the second would drift. So it is written here once, and what differs is
//! only what each caller keeps: [`LoadSink`] is handed the results and decides
//! what to make of them.
//!
//! # What this deliberately does not decide
//!
//! Packing, picking identity, naming, colour defaults, hierarchy flattening
//! and validity for a particular file format. Every one of those is a property
//! of the thing being built rather than of the document being read.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::Arc;

use ferritecad_document::{
    Document, ImportedDefinitionRef, ObjectPayload, ObjectRecord, StepImporter,
};
use ferritecad_eval::{RebuildResult, rebuild_cold};
use ferritecad_exchange::{ColourSource, Diagnostic, Import, PersistedScene, Severity, Stage};
use ferritecad_kernel::{
    GeometryKernel, KernelIdentity, Mesh, OperationContext, ProgressSink, ShapeHandle,
    TessellationParams, TessellationRefusal,
};
use ferritecad_types::{CadError, ImportedSourceId, ObjectId, OccurrenceId, Result, Transform};

use crate::{GeometryOmission, SceneItem};

/// How much of a load is building geometry rather than drawing it.
///
/// A guess, and the honest kind: nothing here can know the ratio for a
/// particular document, and any number would be wrong for some of them. What
/// it must not do is reach the end before the work does.
pub(crate) const BUILDING: f64 = 0.75;

/// What one sighting of a definition said about it.
#[derive(Debug, Default)]
pub(crate) struct Seen {
    pub(crate) name: Option<String>,
    pub(crate) source_file: Option<String>,
    pub(crate) solids: Option<u32>,
    pub(crate) source_unit: Option<String>,
    pub(crate) schema: Option<String>,
}

/// What repeated sightings of one display fact add up to.
///
/// Three states rather than two. "Nobody said" and "two sources said
/// different things" are different situations, and collapsing them would let
/// a third sighting refill a fact that had already been found ambiguous.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Fact {
    Unknown,
    Known(String),
    /// Two sightings disagreed. Nothing is shown rather than one of them
    /// chosen by which import happened to be read first: display facts are
    /// not identity, and a window must not present document order as though
    /// it were a decision about which name is right.
    Ambiguous,
}

impl Fact {
    fn seen(&mut self, value: Option<String>) {
        let Some(value) = value.filter(|value| !value.trim().is_empty()) else {
            return;
        };
        *self = match std::mem::replace(self, Self::Unknown) {
            Self::Unknown => Self::Known(value),
            Self::Known(known) if known == value => Self::Known(known),
            Self::Known(_) | Self::Ambiguous => Self::Ambiguous,
        };
    }

    fn into_option(self) -> Option<String> {
        match self {
            Self::Known(value) => Some(value),
            Self::Unknown | Self::Ambiguous => None,
        }
    }
}

/// One definition while the load is still going on.
#[derive(Debug)]
struct Growing {
    item: SceneItem,
    name: Fact,
    source_file: Fact,
    source_unit: Fact,
    schema: Fact,
    solids: Option<u32>,
    omission: Option<GeometryOmission>,
    structural: bool,
    /// Whether this load has already said what this definition holds.
    ///
    /// Not the same as having been met. A definition met first as an assembly
    /// frame and used as a part further down is settled where the part is,
    /// which is where the meshing order of a picture has always been decided.
    reported: bool,
}

/// One definition, once every sighting of it has been read.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PreparedDefinition {
    /// What this is, in terms a document could store.
    pub(crate) item: SceneItem,
    /// What the document or the file called it, when they agreed.
    pub(crate) name: Option<String>,
    /// The file an imported definition came from, by name.
    pub(crate) source_file: Option<String>,
    /// The unit the source file declared, as it declared it.
    pub(crate) source_unit: Option<String>,
    /// The schema the source file declared.
    pub(crate) schema: Option<String>,
    pub(crate) solids: Option<u32>,
    /// Why this definition has no triangles, when its retained topology could
    /// not be meshed by this build and the document knew it was invalid.
    pub(crate) omission: Option<GeometryOmission>,
    /// Whether this definition is structure that carries no geometry of its
    /// own. Distinct from an omission, and distinct from an empty mesh.
    pub(crate) structural: bool,
    /// What this definition durably is, taken from what the document stored
    /// and from nowhere else.
    pub(crate) identity: DefinitionIdentity,
}

/// What one definition durably is, in terms a document stores.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DefinitionIdentity {
    /// A native body, identified by the object that holds it.
    Object(ObjectId),
    /// One definition of one imported file, as its document recorded it: the
    /// identity of the bytes and the key those bytes gave it.
    Source {
        source: ImportedSourceId,
        definition_key: String,
    },
}

/// Every definition of one load, one entry per portable identity.
///
/// Canonical across the whole document rather than within one imported
/// object. Two objects can store the same bytes, and what they then hold is
/// the same definition: meshing it twice would give it two identities, and
/// choosing one of them would leave half of its placements pointing at the
/// other.
///
/// Keyed by [`SceneItem`] and by nothing else. A name, a file name, a solid
/// count, a position in a file and an object's place in the document are all
/// things two different definitions can share and one definition can be
/// described by differently.
#[derive(Debug, Default)]
pub(crate) struct Registry {
    entries: Vec<Growing>,
    /// Where each identity is. Never iterated: it is a lookup, and what is
    /// ordered is the entries beside it.
    known: HashMap<SceneItem, usize>,
}

impl Registry {
    /// The index of this identity, adding it when it is new.
    ///
    /// Reports whether this sighting is the first, which is what stops one
    /// definition from being tessellated twice merely because two imported
    /// objects both refer to it.
    pub(crate) fn register(&mut self, item: SceneItem, seen: Seen) -> Result<(usize, bool)> {
        if let Some(&index) = self.known.get(&item) {
            let entry = &mut self.entries[index];
            entry.name.seen(seen.name);
            entry.source_file.seen(seen.source_file);
            entry.source_unit.seen(seen.source_unit);
            entry.schema.seen(seen.schema);
            match (entry.solids, seen.solids) {
                (Some(known), Some(now)) if known != now => {
                    // Not two definitions, and not a number to pick between:
                    // one identity has one geometry, so two counts mean the
                    // document and the file disagree about what this is.
                    return Err(CadError::topology(format!(
                        "{item:?} was read as {known} solids and again as {now}; one durable \
                         definition cannot be two shapes"
                    )));
                }
                (None, now) => entry.solids = now,
                _ => {}
            }
            return Ok((index, false));
        }

        let index = self.entries.len();
        let mut entry = Growing {
            item: item.clone(),
            name: Fact::Unknown,
            source_file: Fact::Unknown,
            source_unit: Fact::Unknown,
            schema: Fact::Unknown,
            solids: seen.solids,
            omission: None,
            structural: false,
            reported: false,
        };
        entry.name.seen(seen.name);
        entry.source_file.seen(seen.source_file);
        entry.source_unit.seen(seen.source_unit);
        entry.schema.seen(seen.schema);
        self.entries.push(entry);
        self.known.insert(item, index);
        Ok((index, true))
    }

    /// Whether this load has already said what this definition holds.
    fn is_reported(&self, definition: usize) -> bool {
        self.entries
            .get(definition)
            .is_some_and(|entry| entry.reported)
    }

    fn growing(&mut self, definition: usize) -> Result<&mut Growing> {
        self.entries.get_mut(definition).ok_or_else(|| {
            CadError::topology(format!(
                "definition {definition} was settled before it was registered"
            ))
        })
    }

    fn meshed(&mut self, definition: usize) -> Result<()> {
        self.growing(definition)?.reported = true;
        Ok(())
    }

    fn omit(&mut self, definition: usize, omission: GeometryOmission) -> Result<()> {
        let entry = self.growing(definition)?;
        entry.omission = Some(omission);
        entry.reported = true;
        Ok(())
    }

    fn structural(&mut self, definition: usize) -> Result<()> {
        let entry = self.growing(definition)?;
        entry.structural = true;
        entry.reported = true;
        Ok(())
    }

    pub(crate) fn finish(self) -> Vec<PreparedDefinition> {
        self.entries
            .into_iter()
            .map(|entry| PreparedDefinition {
                identity: identity_of(&entry.item),
                item: entry.item,
                name: entry.name.into_option(),
                source_file: entry.source_file.into_option(),
                source_unit: entry.source_unit.into_option(),
                schema: entry.schema.into_option(),
                solids: entry.solids,
                omission: entry.omission,
                structural: entry.structural,
            })
            .collect()
    }
}

/// What the document durably calls this definition.
///
/// A native body is the object that holds it and always has been: the object
/// identifier is stored, is durable and is unique in the document. An imported
/// definition is the source it belongs to together with the key that source
/// gave it, as the document stored them. There is no arm here that produces an
/// identity from a position, a name or a fresh reading.
fn identity_of(item: &SceneItem) -> DefinitionIdentity {
    match item {
        SceneItem::Body(object) => DefinitionIdentity::Object(*object),
        SceneItem::Imported(reference) => DefinitionIdentity::Source {
            source: reference.source(),
            definition_key: reference.definition_key().to_owned(),
        },
    }
}

/// What a definition turned out to hold.
#[derive(Debug)]
pub(crate) enum Geometry<'a> {
    /// Triangles, in the kernel session this load owns.
    Mesh(&'a Mesh),
    /// Retained topology this build could not turn into triangles, and the
    /// typed refusal that says so. The persisted finding is on the definition;
    /// both observations that permitted this are already checked by the time
    /// it is reported.
    Omitted(TessellationRefusal),
    /// Structure with no geometry of its own: an assembly frame whose parts
    /// are separate definitions placed inside it.
    Structural,
}

/// What one placement durably is, in terms a document stores.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NodeIdentity {
    /// A native body, identified by the object that holds it.
    Object(ObjectId),
    /// One placement of an imported scene, read back from the stored payload.
    Occurrence(OccurrenceId),
}

/// One place a definition appears, exactly as the source recorded it.
#[derive(Debug, Clone)]
pub(crate) struct PreparedNode {
    /// Which definition this places, by its index in the registry.
    pub(crate) definition: usize,
    /// The node this sits inside, by its index among the nodes already
    /// reported, or `None` at the top of a scene.
    pub(crate) parent: Option<usize>,
    /// Local to the parent, never accumulated.
    pub(crate) local: Transform,
    /// The same placement with its parents multiplied in, for a consumer that
    /// draws rather than writes a hierarchy.
    pub(crate) world: Transform,
    /// Whether this placement holds other placements. Such a node is the
    /// frame its children sit in; drawing it as well as them would draw the
    /// same solids twice.
    pub(crate) structural: bool,
    /// What the document or the file called this placement.
    pub(crate) name: Option<String>,
    /// What this placement durably is, taken from what the document stored and
    /// from nowhere else.
    pub(crate) identity: NodeIdentity,
    pub(crate) colour_source: ColourSource,
    /// Linear RGB. Meaningless when the source is [`ColourSource::None`].
    pub(crate) colour: [f64; 3],
}

/// What one caller keeps from a load.
///
/// The events arrive in a fixed order: [`opened`][Self::opened] once, then for
/// each object of the document its definitions and then its nodes, then
/// [`finish`][Self::finish]. Definitions are reported the moment their
/// geometry is decided, and never twice for one identity; nodes are reported
/// in source order with parents before children.
pub(crate) enum BodyMesh {
    New(Box<Mesh>, TessellationParams),
    Reused(std::sync::Arc<crate::BodyDrawing>),
}

impl BodyMesh {
    fn build(
        kernel: &mut (impl GeometryKernel + ?Sized),
        shape: ShapeHandle,
        params: &TessellationParams,
        context: &OperationContext,
        export: bool,
    ) -> Result<Self> {
        if export {
            return Ok(Self::New(
                Box::new(kernel.tessellate(shape, params, context)?),
                *params,
            ));
        }
        let view = if *params == TessellationParams::default() {
            params.for_view(kernel.view_diagonal(shape).unwrap_or_default())
        } else {
            *params
        };
        Ok(Self::New(
            Box::new(kernel.tessellate_for_view(shape, &view, context)?),
            view,
        ))
    }
}

pub(crate) trait LoadSink {
    type Output;

    fn import_drawings(&mut self) -> Option<(&crate::BodyMeshes, &mut crate::BodyMeshes)> {
        None
    }

    fn cached_body(
        &self,
        _id: ObjectId,
        _key: Option<ferritecad_types::ContentHash>,
    ) -> Option<std::sync::Arc<crate::BodyDrawing>> {
        None
    }

    fn draw_body(
        &mut self,
        definition: usize,
        _id: ObjectId,
        _key: Option<ferritecad_types::ContentHash>,
        _solids: u32,
        mesh: BodyMesh,
    ) -> Result<()> {
        match mesh {
            BodyMesh::New(mesh, _) => self.definition(definition, Geometry::Mesh(&mesh)),
            BodyMesh::Reused(drawing) => self.definition(definition, Geometry::Mesh(&drawing.mesh)),
        }
    }

    fn exports_geometry(&self) -> bool {
        false
    }

    /// The single read-only open and the single cold rebuild, before any
    /// object is looked at.
    ///
    /// `objects` is the one read of the object table this load performs.
    fn opened(
        &mut self,
        document: &Document,
        objects: &[ObjectRecord],
        built: &RebuildResult,
        kernel: &mut (impl GeometryKernel + ?Sized),
    ) -> Result<()>;

    /// Only a picture needs support planes. Exports issue no face queries.
    fn bind_supports(
        &mut self,
        _kernel: &mut (impl GeometryKernel + ?Sized),
        _context: &OperationContext,
    ) -> Result<()> {
        Ok(())
    }

    /// One definition, identified by its registry index.
    ///
    /// The indices do not necessarily arrive in order: a definition that only
    /// ever appears as an assembly frame is settled as soon as it is met,
    /// while one that carries geometry is settled where that geometry is
    /// built.
    fn definition(&mut self, definition: usize, geometry: Geometry<'_>) -> Result<()>;

    /// One placement.
    fn node(&mut self, node: &PreparedNode) -> Result<()>;

    /// Everything the load settled, with every sighting of every display fact
    /// already merged.
    fn finish(self, definitions: &[PreparedDefinition]) -> Result<Self::Output>;
}

/// Reads a document and reports what it holds.
///
/// Cancellation is checked between objects and between definitions as well as
/// inside the rebuild, so a document whose geometry takes a while can be
/// abandoned without waiting for it to finish. Every shape this obtains is
/// released before it returns, on the path that succeeds and on every path
/// that does not.
pub(crate) fn load<K, S>(
    path: &Path,
    kernel: &mut K,
    read_step: impl FnMut(&mut K, &[u8]) -> Result<Import>,
    params: &TessellationParams,
    context: &OperationContext,
    sink: S,
) -> Result<S::Output>
where
    K: GeometryKernel + ?Sized,
    S: LoadSink,
{
    // Opening is read-only, which changes neither the file nor a persistent
    // pragma. Anything that quietly rewrote the file it was asked
    // to look at would be the worst kind of surprise: the change would be
    // invisible, and it would happen to the one copy the user has.
    let document = Document::open_read_only(path)?;

    // Two phases of one job, so they share one scale. Building the geometry
    // is the slow half and gets most of it; the rest is describing what was
    // built. A bar that reached the end when the rebuild did would sit at
    // "finished" for the whole of the meshing.
    //
    // Cold on purpose, as everywhere else a result must be right rather than
    // quick: consulting a cache would make what comes out depend on the state
    // of a sidecar that exists only to save time.
    let built = rebuild_cold(&document, kernel, &phase(context, 0.0, BUILDING))?;
    let output = from_rebuild(
        &document,
        &built,
        kernel,
        read_step,
        params,
        &phase(context, BUILDING, 1.0),
        sink,
    );
    built.release_all(kernel);
    output
}

/// Describes an existing rebuild; its owner retains and releases its shapes.
pub(crate) fn from_rebuild<K, S>(
    document: &Document,
    built: &RebuildResult,
    kernel: &mut K,
    mut read_step: impl FnMut(&mut K, &[u8]) -> Result<Import>,
    params: &TessellationParams,
    context: &OperationContext,
    mut sink: S,
) -> Result<S::Output>
where
    K: GeometryKernel + ?Sized,
    S: LoadSink,
{
    let describing = context;
    // Handles this function obtained itself, as opposed to the ones the
    // rebuild owns. Filled as it goes so that a failure halfway through an
    // assembly still gives back what had already been read.
    let mut imported: Vec<ShapeHandle> = Vec::new();

    // Everything that can fail happens in here, so the shapes can be handed
    // back in one place whatever the outcome.
    let output = (|| -> Result<S::Output> {
        let objects = document.objects()?;
        let assembly = document.assembly()?;
        let claimed_bodies = assembly
            .as_ref()
            .map(ferritecad_document::Assembly::claimed_bodies)
            .unwrap_or_default();
        let claimed_steps = assembly
            .as_ref()
            .map(ferritecad_document::Assembly::claimed_step_imports)
            .unwrap_or_default();
        let consumed = ferritecad_document::consumed_bodies(&objects);
        let usage = ferritecad_document::StepUse::of(&objects, |id| built.shape(id).is_some())?;
        sink.opened(document, &objects, built, kernel)?;
        sink.bind_supports(kernel, context)?;

        let mut registry = Registry::default();
        let mut nodes = 0usize;

        let used_assembly_components: BTreeSet<ObjectId> = built
            .assembly()
            .map(|eval_asm| {
                eval_asm
                    .instance_order
                    .iter()
                    .filter_map(|id| eval_asm.instances.get(id))
                    .filter(|inst| inst.visible)
                    .map(|inst| inst.component)
                    .collect()
            })
            .unwrap_or_default();

        // Counted before anything is described, so each one can say what
        // fraction of the work it is. An object that holds nothing is not part
        // of the count: the bar would stall on it and then jump.
        let holds_geometry = objects
            .iter()
            .filter(|object| {
                !claimed_bodies.contains(&object.id)
                    && !claimed_steps.contains(&object.id)
                    && draws(object)
            })
            .count()
            + used_assembly_components.len();
        let mut done = 0usize;

        for object in &objects {
            context.check_cancelled()?;
            let unclaimed =
                !claimed_bodies.contains(&object.id) && !claimed_steps.contains(&object.id);
            let scoped = phase(
                describing,
                done as f64 / holds_geometry.max(1) as f64,
                (done + 1) as f64 / holds_geometry.max(1) as f64,
            );
            if unclaimed && draws(object) {
                done += 1;
            }

            match &object.payload {
                ObjectPayload::Body(body) => {
                    // A body with no tip feature is empty by definition rather
                    // than broken: nothing has been built into it yet.
                    // One used by a Combine has no result of its own to miss.
                    // One claimed by an assembly is emitted through its instances below.
                    if claimed_bodies.contains(&object.id)
                        || body.shown_feature().is_none()
                        || consumed.contains(&object.id)
                        || (matches!(
                            built.status(object.id),
                            Some(ferritecad_eval::RebuildStatus::Built)
                        ) && built.shape(object.id).is_none())
                    {
                        continue;
                    }
                    // Two bodies are two definitions however alike they look:
                    // the object that holds one is what it is, and a document
                    // may give two of them one name.
                    let key = built.result_key(object.id);
                    let cached = sink.cached_body(object.id, key);
                    let solids = match &cached {
                        Some(body) => Some(body.solids),
                        None => built
                            .shape(object.id)
                            .map(|shape| kernel.solid_count(shape))
                            .transpose()?
                            .map(u32::try_from)
                            .transpose()
                            .map_err(|_| CadError::kernel("solid count exceeds scene capacity"))?,
                    };
                    let (definition, first) = registry.register(
                        SceneItem::Body(object.id),
                        Seen {
                            name: object.name.clone(),
                            solids,
                            ..Seen::default()
                        },
                    )?;
                    let degraded = built
                        .report()
                        .degraded_bodies
                        .into_iter()
                        .find(|b| b.id == object.id);
                    let shape = built.shape(object.id);
                    if first {
                        if (sink.exports_geometry() && degraded.is_some()) || shape.is_none() {
                            let reason = format!(
                                "body {} ({}) has no fully built tip{}",
                                object.name.as_deref().unwrap_or("unnamed"),
                                object.id,
                                degraded
                                    .map(|b| format!("; caused by {}", b.cause))
                                    .unwrap_or_default()
                            );
                            registry.omit(
                                definition,
                                GeometryOmission {
                                    diagnostic: Diagnostic {
                                        stage: Stage::Validation,
                                        severity: Severity::Fail,
                                        entity: object.id.to_string(),
                                        message: reason.clone(),
                                    },
                                    reason,
                                },
                            )?;
                            sink.definition(
                                definition,
                                Geometry::Omitted(TessellationRefusal::UnbuiltBody),
                            )?;
                        } else if let Some(shape) = shape {
                            let mesh = match cached {
                                Some(drawing) => BodyMesh::Reused(drawing),
                                None => BodyMesh::build(
                                    kernel,
                                    shape,
                                    params,
                                    &scoped,
                                    sink.exports_geometry(),
                                )?,
                            };
                            registry.meshed(definition)?;
                            sink.draw_body(
                                definition,
                                object.id,
                                key,
                                solids.expect("counted body shape"),
                                mesh,
                            )?;
                        }
                    }
                    sink.node(&PreparedNode {
                        definition,
                        parent: None,
                        local: Transform::IDENTITY,
                        world: Transform::IDENTITY,
                        structural: false,
                        name: object.name.clone(),
                        // The object that holds the body, and no second
                        // identifier over it. An `OccurrenceId` minted here
                        // would be a new value every export, which is the one
                        // thing a durable identity must never be; and a stored
                        // one beside the object identifier would be two names
                        // for one thing that nothing could later be sure were
                        // the same. A body is placed exactly once, so the
                        // object is already the place.
                        identity: NodeIdentity::Object(object.id),
                        colour_source: if usage.colour(object.id).is_some() {
                            ColourSource::Definition
                        } else {
                            ColourSource::None
                        },
                        colour: usage.colour(object.id).unwrap_or_default(),
                    })?;
                    nodes += 1;
                }

                ObjectPayload::ImportedStep(stored) => {
                    if claimed_steps.contains(&object.id) {
                        continue;
                    }
                    let remaining = usage.remaining(object.id, stored);
                    let visible = remaining.as_ref().unwrap_or(&stored.scene);
                    if remaining.is_some() && visible.instances.is_empty() {
                        continue;
                    }
                    // A filtered drawing cannot serve a later Undo of promotion.
                    let previous = sink
                        .import_drawings()
                        .filter(|_| remaining.is_none())
                        .and_then(|(old, next)| {
                            next.imports
                                .get(&stored.source_hash)
                                .or_else(|| old.imports.get(&stored.source_hash))
                                .cloned()
                        });
                    let fresh = if let Some(previous) = &previous {
                        stored.scene.require_same_reading(&previous.scene)?;
                        None
                    } else {
                        let mut reader = Reader {
                            kernel: &mut *kernel,
                            read: &mut read_step,
                        };
                        let reopened = document.reopen_step_import(object.id, &mut reader)?;
                        imported.extend(reopened.scene.shapes());
                        Some(reopened)
                    };
                    let occurrences = match &fresh {
                        _ if remaining.is_some() => Cow::Owned(visible.occurrences()),
                        Some(reopened) => Cow::Borrowed(reopened.occurrences()),
                        None => Cow::Owned(
                            stored
                                .scene
                                .instances
                                .iter()
                                .map(|i| i.occurrence)
                                .collect(),
                        ),
                    };
                    let now = match (&previous, &fresh) {
                        (Some(previous), _) => &previous.diagnostics,
                        (_, Some(fresh)) => &fresh.diagnostics_now,
                        _ => unreachable!("a bound source reading"),
                    };
                    let omittable = stored
                        .diagnostics_at_import
                        .iter()
                        .filter(|d| {
                            is_topology_failure(d)
                                && now.iter().any(|current| {
                                    is_topology_failure(current) && current.entity == d.entity
                                })
                        })
                        .map(|d| (d.entity.clone(), d.clone()))
                        .collect();
                    let shapes: BTreeMap<_, _> = fresh
                        .iter()
                        .flat_map(|f| &f.scene.definitions)
                        .map(|d| (d.key.as_str(), d.shape))
                        .collect();
                    let cache = remaining.is_none() && sink.import_drawings().is_some();
                    let mut drawings = BTreeMap::new();
                    read_imported(
                        &mut registry,
                        &mut sink,
                        &mut nodes,
                        Reading {
                            source: stored.source,
                            occurrences: &occurrences,
                            file: file_name_of(stored.source_name.as_deref()),
                            omittable: &omittable,
                            scene: visible,
                            context: &scoped,
                        },
                        |key, context| {
                            if let Some(old) = &previous {
                                return old
                                    .definitions
                                    .get(key)
                                    .ok_or_else(|| {
                                        CadError::topology("missing cached STEP definition")
                                    })?
                                    .mesh();
                            }
                            let shape = shapes.get(key).ok_or_else(|| {
                                CadError::topology(
                                    "the STEP reading has no shape for its definition",
                                )
                            })?;
                            let mesh = kernel.tessellate(*shape, params, context).map(Arc::new);
                            if cache {
                                match &mesh {
                                    Ok(mesh) => {
                                        drawings.insert(
                                            key.to_owned(),
                                            StepMesh::Drawn(Arc::clone(mesh)),
                                        );
                                    }
                                    Err(CadError::Kernel { message, .. }) => {
                                        if let Some(reason) =
                                            mesh.as_ref().err().and_then(face_tessellation_refusal)
                                        {
                                            drawings.insert(
                                                key.to_owned(),
                                                StepMesh::Omitted(reason, message.clone()),
                                            );
                                        }
                                    }
                                    Err(_) => {}
                                }
                            }
                            mesh
                        },
                    )?;
                    if cache && let Some((_, next)) = sink.import_drawings() {
                        let drawing = previous.unwrap_or_else(|| {
                            Arc::new(StepDrawing {
                                scene: stored.scene.clone(),
                                diagnostics: fresh.expect("freshly bound STEP").diagnostics_now,
                                definitions: drawings,
                            })
                        });
                        next.imports.insert(stored.source_hash, drawing);
                    }
                }

                _ => continue,
            }
        }

        if let (Some(asm), Some(eval_asm)) = (&assembly, built.assembly()) {
            let step_by_id: BTreeMap<ObjectId, &ferritecad_document::ImportedStep> = objects
                .iter()
                .filter_map(|o| match &o.payload {
                    ObjectPayload::ImportedStep(step) => Some((o.id, step)),
                    _ => None,
                })
                .collect();
            let mut comp_defs: BTreeMap<ObjectId, usize> = BTreeMap::new();
            for comp in &asm.components {
                if !used_assembly_components.contains(&comp.id) {
                    continue;
                }
                context.check_cancelled()?;
                let scoped = phase(
                    describing,
                    done as f64 / holds_geometry.max(1) as f64,
                    (done + 1) as f64 / holds_geometry.max(1) as f64,
                );
                done += 1;

                let eval_comp = eval_asm.components.get(&comp.id).ok_or_else(|| {
                    CadError::topology(format!(
                        "assembly component '{}' ({}) was not evaluated",
                        comp.name, comp.id
                    ))
                })?;
                let cached = sink.cached_body(comp.id, eval_comp.key);
                let solids = match &cached {
                    Some(drawing) => Some(drawing.solids),
                    None => eval_comp
                        .shape
                        .map(|shape| kernel.solid_count(shape))
                        .transpose()?
                        .map(u32::try_from)
                        .transpose()
                        .map_err(|_| CadError::kernel("solid count exceeds scene capacity"))?,
                };
                let (item, seen) = match &comp.source {
                    ferritecad_document::ComponentSource::LocalBody { body } => (
                        SceneItem::Body(*body),
                        Seen {
                            name: Some(comp.name.clone()),
                            solids,
                            ..Seen::default()
                        },
                    ),
                    ferritecad_document::ComponentSource::StepDefinition {
                        import,
                        definition_key,
                        ..
                    } => {
                        let step = step_by_id.get(import).ok_or_else(|| {
                            CadError::topology(format!(
                                "assembly component '{}' references missing STEP import {import}",
                                comp.name
                            ))
                        })?;
                        (
                            SceneItem::Imported(ImportedDefinitionRef::new(
                                step.source,
                                definition_key.clone(),
                            )?),
                            Seen {
                                name: Some(comp.name.clone()),
                                source_file: file_name_of(step.source_name.as_deref()),
                                solids,
                                source_unit: Some(step.scene.source_unit.clone()),
                                schema: Some(step.scene.schema.clone()),
                            },
                        )
                    }
                    ferritecad_document::ComponentSource::ExternalPart {
                        source,
                        source_name,
                        body,
                        ..
                    } => (
                        SceneItem::Imported(ImportedDefinitionRef::new(
                            *source,
                            format!("fcad.body.{body}"),
                        )?),
                        Seen {
                            name: Some(comp.name.clone()),
                            source_file: file_name_of(source_name.as_deref()),
                            solids,
                            ..Seen::default()
                        },
                    ),
                };
                let (definition, first) = registry.register(item, seen)?;
                comp_defs.insert(comp.id, definition);

                if first {
                    let degraded = match comp.source {
                        ferritecad_document::ComponentSource::LocalBody { body } => built
                            .report()
                            .degraded_bodies
                            .into_iter()
                            .find(|b| b.id == body),
                        _ => None,
                    };
                    if eval_comp.error.is_some()
                        || (sink.exports_geometry() && degraded.is_some())
                        || eval_comp.shape.is_none()
                    {
                        let reason = eval_comp.error.clone().unwrap_or_else(|| {
                            format!(
                                "component {} ({}) has no built solid{}",
                                comp.name,
                                comp.id,
                                degraded
                                    .map(|b| format!("; caused by {}", b.cause))
                                    .unwrap_or_default()
                            )
                        });
                        registry.omit(
                            definition,
                            GeometryOmission {
                                diagnostic: Diagnostic {
                                    stage: Stage::Validation,
                                    severity: Severity::Fail,
                                    entity: comp.id.to_string(),
                                    message: reason.clone(),
                                },
                                reason,
                            },
                        )?;
                        sink.definition(
                            definition,
                            Geometry::Omitted(TessellationRefusal::UnbuiltBody),
                        )?;
                    } else if let Some(shape) = eval_comp.shape {
                        let mesh = match cached {
                            Some(drawing) => BodyMesh::Reused(drawing),
                            None => BodyMesh::build(
                                kernel,
                                shape,
                                params,
                                &scoped,
                                sink.exports_geometry(),
                            )?,
                        };
                        registry.meshed(definition)?;
                        sink.draw_body(
                            definition,
                            comp.id,
                            eval_comp.key,
                            solids.expect("counted component shape"),
                            mesh,
                        )?;
                    }
                }
            }

            for inst_id in &eval_asm.instance_order {
                let Some(inst) = eval_asm.instances.get(inst_id) else {
                    continue;
                };
                if !inst.visible {
                    continue;
                }
                let definition = *comp_defs.get(&inst.component).ok_or_else(|| {
                    CadError::topology(format!(
                        "assembly instance '{}' references unregistered component {}",
                        inst.name, inst.component
                    ))
                })?;
                let comp = asm.component(inst.component).ok_or_else(|| {
                    CadError::topology(format!(
                        "assembly instance '{}' references unknown component {}",
                        inst.name, inst.component
                    ))
                })?;
                let eval_comp = &eval_asm.components[&inst.component];
                let colour = match comp.source {
                    ferritecad_document::ComponentSource::LocalBody { body } => usage.colour(body),
                    _ => eval_comp.colour,
                };
                sink.node(&PreparedNode {
                    definition,
                    parent: None,
                    local: inst.world,
                    world: inst.world,
                    structural: false,
                    name: Some(inst.name.clone()),
                    identity: NodeIdentity::Occurrence(inst.id),
                    colour_source: if colour.is_some() {
                        ColourSource::Definition
                    } else {
                        ColourSource::None
                    },
                    colour: colour.unwrap_or_default(),
                })?;
            }
        }

        sink.finish(&registry.finish())
    })();

    for shape in imported.into_iter().rev() {
        kernel.release(shape);
    }
    output
}

/// One stored imported scene, and everything needed to read it.
#[derive(Debug)]
pub(crate) struct StepDrawing {
    scene: PersistedScene,
    diagnostics: Vec<Diagnostic>,
    definitions: BTreeMap<String, StepMesh>,
}

#[derive(Debug)]
enum StepMesh {
    Drawn(Arc<Mesh>),
    Omitted(TessellationRefusal, String),
}

impl StepMesh {
    fn mesh(&self) -> Result<Arc<Mesh>> {
        match self {
            Self::Drawn(mesh) => Ok(Arc::clone(mesh)),
            Self::Omitted(kind, message) => Err(CadError::kernel_because(message, *kind)),
        }
    }
}

struct Reading<'a> {
    /// The bytes this reading was verified against.
    source: ImportedSourceId,
    /// Current stored placement identities, aligned with the bound catalogue.
    occurrences: &'a [OccurrenceId],
    /// What to call the file it came from. A name to read, never a path to
    /// open: the bytes in the document are the source, and the place they were
    /// read from years ago may hold something else entirely by now.
    file: Option<String>,
    /// Persisted validation failures confirmed by the current reader.
    omittable: &'a BTreeMap<String, Diagnostic>,
    scene: &'a PersistedScene,
    /// This object's slice of the whole load.
    context: &'a OperationContext,
}

/// Reports one stored imported scene.
///
/// # Only some instances carry geometry
///
/// An assembly arrives as both: a definition whose shape is the whole
/// assembly, and separate instances of the parts inside it. Building every
/// instance would build the same solids twice — once through the assembly's
/// own compound and once through each component — so an instance that has
/// children is structure and is not meshed. Its placement still counts: it is
/// what its children sit in.
fn read_imported<S: LoadSink>(
    registry: &mut Registry,
    sink: &mut S,
    nodes: &mut usize,
    from: Reading<'_>,
    mut tessellate: impl FnMut(&str, &OperationContext) -> Result<Arc<Mesh>>,
) -> Result<()> {
    let Reading { scene, context, .. } = from;
    let mut structural = vec![false; scene.instances.len()];
    for (index, instance) in scene.instances.iter().enumerate() {
        let Some(parent) = instance.parent else {
            continue;
        };
        let holds = structural.get_mut(parent as usize).ok_or_else(|| {
            CadError::input(format!(
                "instance {index} sits inside {parent}, which this scene does not have"
            ))
        })?;
        *holds = true;
    }

    let world = world_placements(scene)?;

    // Which definitions of this scene anything asks for geometry from. A
    // definition every one of whose instances holds other instances is an
    // assembly frame and is never meshed.
    let wants_geometry: BTreeSet<&str> = scene
        .instances
        .iter()
        .enumerate()
        .filter(|(index, _)| !structural[*index])
        .map(|(_, instance)| instance.definition.as_str())
        .collect();

    // The caller gives this object one slice of the load; divide that slice
    // among the unique definitions it meshes. A definition another object
    // already meshed is not meshed again. Reusing the object's context for
    // every definition would make progress run from the beginning to the end
    // of the same slice once per part, going backwards between parts and
    // announcing completion more than once. If canonicalisation skips some or
    // all meshes, the explicit report at the end closes the part of this
    // object's slice no kernel call could report.
    let definitions_to_mesh = wants_geometry.len();
    let mut definitions_meshed = 0usize;

    // Registry indices for this scene's definitions, assigned in the order the
    // instances first mention them, so the export's order is the source's.
    let mut registered: BTreeMap<&str, usize> = BTreeMap::new();
    let definitions: BTreeMap<_, _> = scene
        .definitions
        .iter()
        .map(|def| (def.key.as_str(), def))
        .collect();
    for (index, instance) in scene.instances.iter().enumerate() {
        context.check_cancelled()?;
        let definition = definitions
            .get(instance.definition.as_str())
            .ok_or_else(|| {
                CadError::input(format!(
                    "instance {index} names definition {}, which this scene does not have",
                    instance.definition
                ))
            })?;

        // The file's own name for this definition, kept beside the source it
        // belongs to. `#31` in one file is not `#31` in another, which is why
        // neither half travels alone — and why two objects storing the same
        // bytes name the same definition when they use the same key.
        let item = SceneItem::Imported(ImportedDefinitionRef::new(
            from.source,
            definition.key.clone(),
        )?);
        let seen = Seen {
            name: Some(definition.name.clone()),
            source_file: from.file.clone(),
            solids: Some(definition.solids),
            source_unit: Some(scene.source_unit.clone()),
            schema: Some(scene.schema.clone()),
        };
        let (registry_index, _) = registry.register(item, seen)?;
        registered.insert(instance.definition.as_str(), registry_index);
        if registry.is_reported(registry_index) {
            continue;
        }

        if !wants_geometry.contains(instance.definition.as_str()) {
            registry.structural(registry_index)?;
            sink.definition(registry_index, Geometry::Structural)?;
            continue;
        }
        if structural[index] {
            // This definition does carry geometry, but not here. It is settled
            // at the first instance that actually asks for it, which is where
            // the meshing order of a picture has always been decided.
            continue;
        }

        let scoped = phase(
            context,
            definitions_meshed as f64 / definitions_to_mesh.max(1) as f64,
            (definitions_meshed + 1) as f64 / definitions_to_mesh.max(1) as f64,
        );
        match tessellate(&definition.key, &scoped) {
            Ok(mesh) => {
                definitions_meshed += 1;
                registry.meshed(registry_index)?;
                sink.definition(registry_index, Geometry::Mesh(&mesh))?;
            }
            Err(reason) => {
                let (Some(refusal), Some(diagnostic)) = (
                    face_tessellation_refusal(&reason),
                    from.omittable.get(&definition.key),
                ) else {
                    return Err(reason);
                };
                registry.omit(
                    registry_index,
                    GeometryOmission {
                        diagnostic: diagnostic.clone(),
                        reason: reason.to_string(),
                    },
                )?;
                definitions_meshed += 1;
                sink.definition(registry_index, Geometry::Omitted(refusal))?;
            }
        }
    }

    let base = *nodes;
    for (index, instance) in scene.instances.iter().enumerate() {
        let definition = *registered
            .get(instance.definition.as_str())
            .ok_or_else(|| {
                CadError::topology(format!(
                    "instance {index} places definition {}, which this load never settled",
                    instance.definition
                ))
            })?;
        // Read out of the stored payload, positionally, and derived from
        // nothing. There is no arm here that falls back to the index, the
        // parent, the name or the key.
        let identity = NodeIdentity::Occurrence(from.occurrences[index]);
        sink.node(&PreparedNode {
            definition,
            parent: instance.parent.map(|parent| base + parent as usize),
            local: placement_of(&instance.placement)?,
            world: world[index],
            structural: structural[index],
            name: Some(instance.name.clone()).filter(|name| !name.trim().is_empty()),
            identity,
            colour_source: instance.colour_source,
            colour: instance.colour,
        })?;
    }
    *nodes += scene.instances.len();

    if definitions_to_mesh == 0 || definitions_meshed < definitions_to_mesh {
        context.progress().report(1.0);
    }
    Ok(())
}

fn is_topology_failure(diagnostic: &Diagnostic) -> bool {
    diagnostic.stage == Stage::Validation && diagnostic.severity == Severity::Fail
}

/// The narrow failure an invalid retained definition may turn into an
/// explicit empty definition, when there is one.
///
/// Cancellation, allocation, malformed mesh data and every other loader error
/// still refuse the load. No healing, sewing, tolerance change or topology
/// edit is attempted here.
fn face_tessellation_refusal(reason: &CadError) -> Option<TessellationRefusal> {
    // Named rather than passed through, so a refusal this policy has not been
    // measured against cannot become a silent omission by having been added to
    // the vocabulary.
    match TessellationRefusal::of(reason)? {
        TessellationRefusal::IncompleteFace => Some(TessellationRefusal::IncompleteFace),
        _ => None,
    }
}

/// Whether this object holds geometry at all.
///
/// A body with nothing built into it yet holds none, and neither does
/// anything that is not geometry to begin with.
fn draws(object: &ObjectRecord) -> bool {
    match &object.payload {
        ObjectPayload::Body(body) => body.shown_feature().is_some(),
        ObjectPayload::ImportedStep(_) => true,
        ObjectPayload::KeepSolids(_) => false, // Its Body presents the complete result.
        _ => false,
    }
}

/// A slice of the whole load, as its own `0..1`.
///
/// The phases below report how far through themselves they are; a caller
/// wants to know how far through the load it is. Composing that here means
/// neither phase has to know what else the load does.
pub(crate) fn phase(context: &OperationContext, from: f64, to: f64) -> OperationContext {
    let outer = context.progress().clone();
    OperationContext::new(context.tolerance())
        .with_cancel(context.cancel().clone())
        .with_progress(ProgressSink::new(move |fraction| {
            outer.report(from + fraction * (to - from));
        }))
}

/// Turns a scene's row-major 3x4 placement into a transform.
fn placement_of(placement: &[f64; 12]) -> Result<Transform> {
    Transform::from_rows([
        [placement[0], placement[1], placement[2], placement[3]],
        [placement[4], placement[5], placement[6], placement[7]],
        [placement[8], placement[9], placement[10], placement[11]],
    ])
}

/// The last component of whatever provenance the document recorded.
///
/// The field is a hint for a person and nothing opens it, but a document
/// written elsewhere may hold a whole path in it, and neither a viewport nor
/// an exported file is the place to repeat one.
pub(crate) fn file_name_of(recorded: Option<&str>) -> Option<String> {
    let recorded = recorded?.trim();
    if recorded.is_empty() {
        return None;
    }
    let name = recorded
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(recorded)
        .trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// A kernel, behind the contract the document uses to re-read a STEP file.
///
/// Holds the kernel for exactly as long as one reopening takes. Identity and
/// release come from the kernel itself, so the only thing a caller has to
/// supply is how this particular kernel reads STEP bytes.
struct Reader<'a, K: ?Sized, F> {
    kernel: &'a mut K,
    read: F,
}

impl<K, F> StepImporter for Reader<'_, K, F>
where
    K: GeometryKernel + ?Sized,
    F: FnMut(&mut K, &[u8]) -> Result<Import>,
{
    fn identity(&self) -> &KernelIdentity {
        self.kernel.identity()
    }

    fn import(&mut self, source: &[u8]) -> Result<Import> {
        (self.read)(self.kernel, source)
    }

    fn release(&mut self, shape: ShapeHandle) {
        self.kernel.release(shape);
    }
}

pub fn world_placements(scene: &PersistedScene) -> Result<Vec<Transform>> {
    // Parents come before children, so one pass composes the whole tree.
    let mut world: Vec<Transform> = Vec::with_capacity(scene.instances.len());
    for (index, instance) in scene.instances.iter().enumerate() {
        let local = placement_of(&instance.placement)?;
        let placed = match instance.parent {
            None => local,
            Some(parent) => {
                let outer = world.get(parent as usize).ok_or_else(|| {
                    CadError::input(format!(
                        "instance {index} sits inside {parent}, which the scene lists after it"
                    ))
                })?;
                local.then(outer)?
            }
        };
        world.push(placed);
    }

    Ok(world)
}

pub(crate) mod between;
