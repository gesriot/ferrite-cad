// SPDX-License-Identifier: MIT
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use ferritecad_document::{
    CacheStore, DatumPlane, Document, EditChange, EntityKind, EntityReference, Expression,
    FeatureAddition, Selection, SolidOperation,
};
use ferritecad_eval::{CacheOutcome, RebuildResult, rebuild_cached, rebuild_cold};
use ferritecad_fixtures::datum_planes::{circle, sweep_face};
use ferritecad_fixtures::result_sets::{extrusion, rectangle};
use ferritecad_kernel::{
    GeometryKernel, NamingInput, NamingRelation, OperationContext, SubShapeKind,
};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ErrorKind, ObjectId, Result, Transform};

#[derive(Clone, Copy)]
enum Blank {
    Box,
    Cylinder,
}

struct Model {
    document: Document,
    body: ObjectId,
    base: ObjectId,
    top: EntityReference,
    side: EntityReference,
    bottom: EntityReference,
}

impl Model {
    fn new(path: &std::path::Path, kernel: &mut OcctKernel, blank: Blank) -> Result<Self> {
        let mut document = Document::create(path)?;
        let plane = ObjectId::new();
        let body = ObjectId::new();
        let base = ObjectId::new();
        let sketch = ObjectId::new();
        let profile = match blank {
            Blank::Cylinder => circle(plane, [0., 0.], 10.)?,
            Blank::Box => rectangle(plane, [0., 0.], [40., 30.])?,
        };
        let curve = profile.curves[0].id;
        document.write_changes(&[
            EditChange::AddDatumPlane {
                object: plane,
                name: None,
                plane: DatumPlane::Fixed {
                    placement: Transform::IDENTITY,
                },
            },
            EditChange::AddSketch {
                object: sketch,
                name: None,
                sketch: profile,
            },
            EditChange::AddBody {
                object: body,
                name: None,
                feature_object: base,
                feature_name: None,
                feature: extrusion(sketch, SolidOperation::NewBody, 20.)?,
            },
        ])?;
        let initial = rebuild_cold(&document, kernel, &OperationContext::default())?;
        let top = sweep_face(&initial, kernel, base, NamingInput::Cap { end: true })?;
        let bottom = sweep_face(&initial, kernel, base, NamingInput::Cap { end: false })?;
        let side = sweep_face(&initial, kernel, base, NamingInput::Curve(curve))?;
        initial.release_all(kernel);
        Ok(Self {
            document,
            body,
            base,
            top,
            side,
            bottom,
        })
    }

    fn hollow(&mut self, faces: Vec<EntityReference>, thickness: f64) -> Result<ObjectId> {
        let id = ObjectId::new();
        self.document.write_changes(&[EditChange::AddFeature {
            object: id,
            body: self.body,
            name: Some("Shell".into()),
            feature: FeatureAddition::Shell {
                faces,
                thickness_mm: Expression::constant(thickness)?,
            },
        }])?;
        Ok(id)
    }
}

fn available() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

fn close_to(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-7,
        "{actual} versus {expected}"
    );
}

fn geometry(
    built: &RebuildResult,
    kernel: &mut OcctKernel,
    id: ObjectId,
    faces: usize,
    volume: f64,
) -> Result<()> {
    assert!(built.all_built(), "{:?}", built.report());
    let shape = built.shape(id).expect("shell result");
    assert_eq!(kernel.solid_count(shape)?, 1);
    assert!(kernel.is_valid(shape)?);
    let (count, actual) = kernel.shape_stats(shape)?;
    assert_eq!(count as usize, faces);
    close_to(actual, volume);
    Ok(())
}

fn cap_history(blank: Blank, count: usize, volume: f64, rim_area: f64) -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut kernel = OcctKernel::new()?;
    let mut m = Model::new(&root.path().join("model.fcad"), &mut kernel, blank)?;
    let shell = m.hollow(
        vec![m.top],
        if matches!(blank, Blank::Box) { 2. } else { 1. },
    )?;
    let built = rebuild_cold(&m.document, &mut kernel, &OperationContext::default())?;
    geometry(&built, &mut kernel, shell, count, volume)?;
    let model = built.topology();
    let top = model.resolve(EntityKind::Face, shell, m.base, &[m.top])?[0];
    let rim = model.resolve(EntityKind::Face, shell, shell, &[m.top])?[0];
    close_to(kernel.face_plane(rim)?.2, rim_area);
    let old = &model.features[&m.base];
    let current = &model.features[&shell];
    let history = kernel.naming_history(built.shape(shell).expect("built"))?;
    let mut inner_faces = BTreeSet::new();
    for face in old.topology.entities(SubShapeKind::Face) {
        let relations = history
            .relations
            .iter()
            .filter(|(source, _, _)| *source == NamingInput::SubShape(face))
            .map(|(_, rel, out)| (*rel, *out))
            .collect::<Vec<_>>();
        if face == top {
            assert_eq!(relations, [(NamingRelation::Modified, Some(rim))]);
            continue;
        }
        let kept = current.resolve(old.entities[&face])?;
        assert!(relations.contains(&(NamingRelation::Kept, Some(kept))));
        let generated: Vec<_> = relations
            .iter()
            .filter(|(rel, _)| *rel == NamingRelation::Generated)
            .collect();
        assert_eq!(relations.len(), 2);
        assert_eq!(generated.len(), 1);
        let inner = generated[0].1.expect("inner face");
        assert_eq!(inner.kind(), SubShapeKind::Face);
        assert!(inner_faces.insert(inner));
        assert_eq!(
            model.producer(&current.entities[&inner].digest),
            Some(shell)
        );
    }
    assert_eq!(inner_faces.len(), (count - 1) / 2);
    let mut opening_edges = 0;
    for edge in old.topology.entities(SubShapeKind::Edge) {
        let generated: Vec<_> = history
            .relations
            .iter()
            .filter_map(|(source, rel, out)| {
                (*source == NamingInput::SubShape(edge) && *rel == NamingRelation::Generated)
                    .then_some(*out)
                    .flatten()
            })
            .collect();
        assert!(generated.iter().all(|out| out.kind() != SubShapeKind::Face));
        if old.topology.adjacent_faces[&edge].contains(&top) {
            opening_edges += 1;
            let kept = current.resolve(old.entities[&edge])?;
            assert!(history.relations.contains(&(
                NamingInput::SubShape(edge),
                NamingRelation::Kept,
                Some(kept)
            )));
            assert_eq!(generated.len(), 1);
            assert_eq!(generated[0].kind(), SubShapeKind::Edge);
        }
    }
    assert_eq!(
        opening_edges,
        if matches!(blank, Blank::Box) { 4 } else { 1 }
    );
    built.release_all(&mut kernel);
    Ok(())
}

#[test]
fn box_top_keeps_its_name_on_the_planar_rim() -> Result<()> {
    cap_history(Blank::Box, 11, 7152., 264.)
}
#[test]
fn cylinder_top_keeps_its_name_on_the_annular_rim() -> Result<()> {
    cap_history(Blank::Cylinder, 5, 461. * PI, 19. * PI)
}

fn adjacent(blank: Blank, count: usize, volume: f64) -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("model.fcad");
    let mut kernel = OcctKernel::new()?;
    let mut m = Model::new(&path, &mut kernel, blank)?;
    let shell = m.hollow(
        vec![m.top, m.side],
        if matches!(blank, Blank::Box) { 2. } else { 1. },
    )?;
    m.document.close()?;
    let doc = Document::open(&path)?;
    let context = OperationContext::default();
    let built = rebuild_cold(&doc, &mut kernel, &context)?;
    geometry(&built, &mut kernel, shell, count, volume)?;
    let model = built.topology();
    let top = model.resolve(EntityKind::Face, shell, m.base, &[m.top])?[0];
    let side = model.resolve(EntityKind::Face, shell, m.base, &[m.side])?[0];
    let pred = &model.features[&m.base];
    let cur = &model.features[&shell];
    let common = pred
        .topology
        .entities(SubShapeKind::Edge)
        .filter(|e| {
            let adjacent = &pred.topology.adjacent_faces[e];
            adjacent.contains(&top) && adjacent.contains(&side)
        })
        .collect::<Vec<_>>();
    assert_eq!(common.len(), 1);
    let edge = pred.entities[&common[0]];
    assert_eq!(
        cur.resolve_set(edge, Selection::One)
            .expect_err("removed shared edge")
            .kind(),
        ErrorKind::Topology
    );
    let face = model.resolve(EntityKind::Face, shell, shell, &[m.top]);
    if matches!(blank, Blank::Cylinder) {
        assert_eq!(face.expect_err("removed lid").kind(), ErrorKind::Topology);
    } else {
        assert_eq!(cur.entities[&face?[0]], pred.entities[&top]);
    }
    assert_eq!(
        cur.entities[&model.resolve(EntityKind::Face, shell, shell, &[m.side])?[0]],
        pred.entities[&side]
    );
    let signature = |b: &RebuildResult| {
        b.topology().features[&shell]
            .bindings
            .iter()
            .map(|(name, bindings)| (*name, bindings.len()))
            .collect::<BTreeMap<_, _>>()
    };
    let names = signature(&built);
    built.release_all(&mut kernel);
    let mut cache = CacheStore::open(
        root.path().join("cache.sqlite"),
        doc.meta().document_id,
        kernel.identity().id(),
        kernel.identity().version(),
    )?;
    for outcome in [CacheOutcome::Miss, CacheOutcome::Hit] {
        let (warm, events) = rebuild_cached(&doc, &mut kernel, &mut cache, &context)?;
        geometry(&warm, &mut kernel, shell, count, volume)?;
        assert_eq!(signature(&warm), names);
        assert!(
            events
                .iter()
                .any(|e| e.feature == shell && e.outcome == outcome)
        );
        warm.release_all(&mut kernel);
    }
    Ok(())
}
#[test]
fn adjacent_box_openings_keep_both_faces_and_lose_the_shared_edge() -> Result<()> {
    adjacent(Blank::Box, 10, 5856.)
}
#[test]
fn adjacent_cylinder_openings_lose_the_lid_and_circle_across_a_cold_open_and_cache_hit()
-> Result<()> {
    adjacent(Blank::Cylinder, 3, 100. * PI)
}
#[test]
fn opposing_box_openings_leave_a_through_wall() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut kernel = OcctKernel::new()?;
    let mut model = Model::new(&root.path().join("model.fcad"), &mut kernel, Blank::Box)?;
    let shell = model.hollow(vec![model.top, model.bottom], 2.)?;
    let built = rebuild_cold(&model.document, &mut kernel, &OperationContext::default())?;
    geometry(&built, &mut kernel, shell, 10, 5280.)?;
    built.release_all(&mut kernel);
    Ok(())
}

#[test]
fn a_wall_that_does_not_fit_is_a_kernel_failure() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut kernel = OcctKernel::new()?;
    let mut model = Model::new(&root.path().join("model.fcad"), &mut kernel, Blank::Box)?;
    let shell = model.hollow(vec![model.top], 16.)?;
    let built = rebuild_cold(&model.document, &mut kernel, &OperationContext::default())?;
    let report = built.report();
    assert_eq!(report.failed.len(), 1, "{report:?}");
    assert_eq!(report.failed[0].id, shell);
    assert_eq!(report.failed[0].kind, "kernel");
    assert!(report.failed[0].message.contains("wall thickness 16 mm"));
    assert!(built.shape(shell).is_none());
    built.release_all(&mut kernel);
    Ok(())
}
