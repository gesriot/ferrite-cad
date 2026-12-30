// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_eval::{RebuildResult, rebuild_cold};
use ferritecad_fixtures::result_sets::{extrusion, rectangle};
use ferritecad_kernel::{GeometryKernel, OperationContext, SubShapeHandle, SubShapeKind as Kind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ObjectId, Result, StableEntityId, Unit};
use std::path::Path;

#[path = "../../../ferritecad-fixtures/tests/support/hole_model.rs"]
pub mod stock;
use stock::*;

pub fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

pub fn build(doc: &Document, k: &mut OcctKernel) -> Result<RebuildResult> {
    let b = rebuild_cold(doc, k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    Ok(b)
}

pub fn reference(b: &RebuildResult, at: ObjectId, h: SubShapeHandle) -> EntityReference {
    let digest = b.topology().features[&at].entities[&h].digest;
    EntityReference::new(ReferenceMeaning {
        producer: b.topology().producer(&digest).expect("producer"),
        digest,
        kind: match h.kind() {
            Kind::Face => EntityKind::Face,
            Kind::Edge => EntityKind::Edge,
            _ => unreachable!(),
        },
        selection: Selection::One,
    })
}

pub fn append(n: usize, feature: FeatureAddition) -> EditChange {
    EditChange::AddFeature {
        object: id(n),
        name: None,
        body: id(2),
        feature,
    }
}

pub fn edge_at(
    b: &RebuildResult,
    k: &mut OcctKernel,
    at: ObjectId,
    axes: [usize; 2],
    coords: [f64; 2],
) -> EntityReference {
    let f = &b.topology().features[&at];
    let edge = f
        .topology
        .entities(Kind::Edge)
        .find(|e| {
            let faces = &f.topology.adjacent_faces[e];
            let vertices = f
                .topology
                .entities(Kind::Vertex)
                .filter(|v| faces.is_subset(&f.topology.adjacent_faces[v]))
                .collect::<Vec<_>>();
            faces.len() == 2
                && vertices.len() == 2
                && vertices.iter().all(|v| {
                    let p = k.vertex_point(*v).expect("vertex");
                    axes.into_iter()
                        .zip(coords)
                        .all(|(i, d)| ([p.x, p.y, p.z][i] - d).abs() < 1e-7)
                })
        })
        .expect("edge");
    reference(b, at, edge)
}

pub fn part(path: &Path, k: &mut OcctKernel, case: &str) -> Result<(Document, ObjectId)> {
    let mut doc = plate(path, Unit::Millimeter, 10., vec![centre(0, 30., 20.)?])?;
    match case {
        "plate" => return Ok((doc, id(3))),
        "pocket" | "boss" => {
            let mut profile = rectangle(id(5), [20., 15.], [40., 25.])?;
            for (i, c) in profile.curves.iter_mut().enumerate() {
                c.id = StableEntityId::from_bytes(id(200 + i).to_bytes())?;
            }
            let mut feature = extrusion(id(9), SolidOperation::Add, 3.)?;
            if case == "pocket" {
                let FeatureAddition::Extrude {
                    operation,
                    reversed,
                    ..
                } = &mut feature
                else {
                    unreachable!()
                };
                *operation = SolidOperation::Cut;
                *reversed = true;
            }
            doc.write_changes(&[
                EditChange::AddSketch {
                    object: id(9),
                    name: None,
                    sketch: profile,
                },
                add(feature),
            ])?;
        }
        "round" | "chain" | "chamfer" | "stacked" => {
            let b = build(&doc, k)?;
            let edges = if case == "chain" {
                [(0, 0.), (0, 60.), (1, 0.), (1, 40.)]
                    .map(|(i, x)| edge_at(&b, k, id(3), [i, 2], [x, 10.]))
                    .to_vec()
            } else {
                vec![edge_at(&b, k, id(3), [0, 1], [60., 0.])]
            };
            b.release_all(k);
            doc.write_changes(&[add(if case == "chamfer" {
                FeatureAddition::Chamfer {
                    edges,
                    distance_mm: number(2.),
                }
            } else {
                FeatureAddition::Fillet {
                    edges,
                    radius_mm: number(2.),
                    variable: None,
                }
            })])?;
            if case == "stacked" {
                let b = build(&doc, k)?;
                let edge = edge_at(&b, k, id(7), [1, 2], [0., 10.]);
                b.release_all(k);
                doc.write_changes(&[append(
                    8,
                    FeatureAddition::Fillet {
                        edges: vec![edge],
                        radius_mm: number(1.),
                        variable: None,
                    },
                )])?;
                return Ok((doc, id(8)));
            }
        }
        _ => doc.write_changes(&[add(hole(case))])?,
    }
    Ok((doc, id(7)))
}

pub fn detail(b: &RebuildResult, at: ObjectId) -> Vec<EntityReference> {
    b.topology().features[&at]
        .topology
        .entities(Kind::Face)
        .map(|face| reference(b, at, face))
        .filter(|r| r.meaning.producer != id(3))
        .collect()
}
