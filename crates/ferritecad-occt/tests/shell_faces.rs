// SPDX-License-Identifier: MIT
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

use ferritecad_document::{
    CacheStore, Document, EditChange, EntityKind, EntityReference, Expression, FeatureAddition,
    Selection, SolidOperation,
};
use ferritecad_eval::{CacheOutcome, RebuildResult, rebuild_cached, rebuild_cold};
use ferritecad_fixtures::{datum_planes::circle, result_sets::extrusion};
use ferritecad_kernel::{
    GeometryKernel, NamingInput, NamingRelation, OperationContext, SubShapeKind,
};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ErrorKind, ObjectId, Result};

#[path = "../../ferritecad-fixtures/tests/support/shell_model.rs"]
mod shell_model;
use shell_model::{Blank, Model};

impl Model {
    fn hollow(&mut self, faces: Vec<EntityReference>, thickness: f64) -> Result<ObjectId> {
        let id = ObjectId::new();
        self.document.write_changes(&[EditChange::AddFeature {
            object: id,
            body: self.body,
            name: Some("Shell".into()),
            feature: FeatureAddition::Shell {
                direction: ferritecad_document::ShellDirection::Inward,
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

/// A corner notch opens the cavity of a hollow box. A second shell then finds
/// nothing to remove. Open CASCADE returns the same solid, and the last digit
/// of its volume varies between runs.
#[test]
fn a_second_shell_that_removes_nothing_is_refused_every_time() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let mut kernel = OcctKernel::new()?;
    for face in 0..3 {
        let root = tempfile::tempdir()?;
        let mut m = Model::new(&root.path().join("model.fcad"), &mut kernel, Blank::Box)?;
        m.hollow(vec![], 1.)?;
        let sketch = ObjectId::new();
        let plane = m.document.objects()?[0].id;
        m.document.write_changes(&[
            EditChange::AddSketch {
                object: sketch,
                name: None,
                sketch: circle(plane, [0.5, 0.5], 3.)?,
            },
            EditChange::AddFeature {
                object: ObjectId::new(),
                body: m.body,
                name: None,
                feature: extrusion(sketch, SolidOperation::Cut, 20.)?,
            },
        ])?;
        let again = m.hollow(vec![[m.top, m.side, m.bottom][face]], 1.)?;
        for turn in 0..12 {
            let built = rebuild_cold(&m.document, &mut kernel, &OperationContext::default())?;
            let report = built.report();
            built.release_all(&mut kernel);
            assert!(
                report
                    .failed
                    .iter()
                    .any(|f| f.id == again && f.message.contains("did not reduce the volume")),
                "face {face} turn {turn}: {report:?}"
            );
        }
    }
    Ok(())
}

#[test]
fn a_fillet_consumes_the_named_inner_edge_between_floor_and_wall_after_reopening() -> Result<()> {
    round_offset_edge(false)
}

#[test]
fn a_fillet_follows_the_outer_wall_of_a_closed_shell_after_reopening() -> Result<()> {
    round_offset_edge(true)
}

fn round_offset_edge(closed_outward: bool) -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("inside.fcad");
    let mut kernel = OcctKernel::new()?;
    let mut m = Model::new(&path, &mut kernel, Blank::Box)?;
    let shell = if closed_outward {
        shell_offsets::add(&mut m, ferritecad_document::ShellDirection::Outward, 0, 2.)?;
        shell_model::id(20)
    } else {
        m.hollow(vec![m.top], 2.)?
    };
    let ctx = OperationContext::default();
    let b = rebuild_cold(&m.document, &mut kernel, &ctx)?;
    let history = kernel.naming_history(b.shape(shell).expect("shell"))?;
    let topology = b.topology();
    let offset = |face| -> Result<_> {
        let original = topology.resolve(EntityKind::Face, shell, m.base, &[face])?[0];
        let generated: Vec<_> = history
            .relations
            .iter()
            .filter_map(|(source, rel, dest)| {
                (*source == NamingInput::SubShape(original) && *rel == NamingRelation::Generated)
                    .then_some(*dest)
                    .flatten()
                    .filter(|h| h.kind() == SubShapeKind::Face)
            })
            .collect();
        assert_eq!(generated.len(), 1);
        Ok(generated[0])
    };
    let floor = offset(m.bottom)?;
    let wall = offset(m.side)?;
    let names = &topology.features[&shell];
    let edges: Vec<_> = names
        .topology
        .entities(SubShapeKind::Edge)
        .filter(|edge| {
            let sides = &names.topology.adjacent_faces[edge];
            sides.contains(&wall) && sides.contains(&floor)
        })
        .collect();
    assert_eq!(edges.len(), 1);
    let digest = names.entities[&edges[0]].digest;
    assert_eq!(topology.producer(&digest), Some(shell));
    let edge = EntityReference::new(ferritecad_document::ReferenceMeaning {
        producer: shell,
        kind: EntityKind::Edge,
        digest,
        selection: Selection::One,
    });
    b.release_all(&mut kernel);
    let fillet = ObjectId::new();
    m.document.write_changes(&[EditChange::AddFeature {
        object: fillet,
        body: m.body,
        name: None,
        feature: FeatureAddition::Fillet {
            variable: None,
            edges: vec![edge],
            radius_mm: Expression::constant(1.)?,
        },
    }])?;
    m.document.close()?;
    let doc = Document::open_read_only(&path)?;
    let b = rebuild_cold(&doc, &mut kernel, &ctx)?;
    assert!(b.all_built(), "{:?}", b.report());
    let tip = b.shape(fillet).expect("rounded offset edge");
    assert!(kernel.is_valid(tip)?);
    let (faces, volume) = kernel.shape_stats(tip)?;
    if closed_outward {
        assert_eq!(faces, 13);
        close_to(
            volume,
            44. * 34. * 24. - 40. * 30. * 20. - 44. * (1. - PI / 4.),
        );
    } else {
        assert_eq!(faces, 12);
        close_to(volume, 7152. + 36. * (1. - PI / 4.));
    }
    b.release_all(&mut kernel);
    Ok(())
}

#[test]
fn a_shell_in_a_two_member_body_leaves_the_other_cube_and_its_names_intact() -> Result<()> {
    use ferritecad_document::SolidOperation;
    use ferritecad_fixtures::result_sets::{extrusion, rectangle};
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut kernel = OcctKernel::new()?;
    let mut m = Model::new(&root.path().join("two.fcad"), &mut kernel, Blank::Box)?;
    let sketch = ObjectId::new();
    let add = ObjectId::new();
    m.document.write_changes(&[
        EditChange::AddSketch {
            object: sketch,
            name: None,
            sketch: rectangle(shell_model::id(1), [50., 0.], [55., 5.])?,
        },
        EditChange::AddFeature {
            object: add,
            body: m.body,
            name: None,
            feature: extrusion(sketch, SolidOperation::Add, 5.)?,
        },
    ])?;
    let shell = m.hollow(vec![m.top], 2.)?;
    let b = rebuild_cold(&m.document, &mut kernel, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    let shape = b.shape(shell).expect("two solids");
    assert!(kernel.is_valid(shape)?);
    assert_eq!(kernel.solid_count(shape)?, 2);
    let (faces, volume) = kernel.shape_stats(shape)?;
    assert_eq!(faces, 17);
    close_to(volume, 7152. + 125.);
    let names = b.topology();
    let before = &names.features[&add];
    let after = &names.features[&shell];
    let history = kernel.naming_history(shape)?;
    for (kind, expected) in [
        (SubShapeKind::Vertex, 8),
        (SubShapeKind::Edge, 12),
        (SubShapeKind::Face, 6),
    ] {
        let cube: Vec<_> = before
            .topology
            .entities(kind)
            .filter(|e| names.producer(&before.entities[e].digest) == Some(add))
            .collect();
        assert_eq!(cube.len(), expected);
        for e in cube {
            let name = before.entities[&e];
            let out = after.resolve(name)?;
            assert_eq!(after.entities[&out], name);
            assert!(history.relations.contains(&(
                NamingInput::SubShape(e),
                NamingRelation::Kept,
                Some(out)
            )));
        }
    }
    b.release_all(&mut kernel);
    Ok(())
}

#[path = "support/measurement.rs"]
mod measurement;
#[path = "support/shell_measurements.rs"]
mod shell_measurements;
#[path = "support/shell_offsets.rs"]
mod shell_offsets;

#[test]
fn cancellation_during_shell_releases_any_unpublished_result() -> Result<()> {
    use ferritecad_kernel::{CancelToken, ProgressSink, ShellRequest};
    if !available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let mut kernel = OcctKernel::new()?;
    let model = Model::new(&dir.path().join("base.fcad"), &mut kernel, Blank::Box)?;
    let b = rebuild_cold(&model.document, &mut kernel, &OperationContext::default())?;
    let face = b.topology().resolve(
        EntityKind::Face,
        shell_model::id(20),
        model.base,
        &[model.top],
    )?;
    let target = b.shape(model.base).expect("base");
    let request = ShellRequest::new(target, &face, 2.)?;
    for t in [0., -1., f64::NAN, f64::INFINITY] {
        assert_eq!(
            ShellRequest::new(target, &face, t)
                .expect_err("invalid wall")
                .kind(),
            ErrorKind::Input
        );
    }
    let before = kernel.live_shape_count();
    for at in [0., 1.] {
        let token = CancelToken::new();
        let signal = token.clone();
        let ctx = OperationContext::default()
            .with_cancel(token)
            .with_progress(ProgressSink::new(move |fraction| {
                if fraction == at {
                    signal.cancel()
                }
            }));
        assert_eq!(
            kernel
                .shell_faces(&request, &ctx)
                .expect_err("cancelled")
                .kind(),
            ErrorKind::Cancellation
        );
        assert_eq!(kernel.live_shape_count(), before);
    }
    b.release_all(&mut kernel);
    Ok(())
}
