// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_eval::rebuild_cold;
use ferritecad_fixtures::{
    datum_planes::{circle, sweep_face},
    result_sets::{extrusion, rectangle},
};
use ferritecad_kernel::{GeometryKernel, NamingInput, OperationContext, SubShapeKind as Kind};
use ferritecad_occt::OcctKernel;
use ferritecad_topology::generative::Name;
use ferritecad_types::{ObjectId, Result, StableEntityId, Transform, Unit};
use std::{f64::consts::PI, path::Path};

pub fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}
pub fn id(n: usize) -> ObjectId {
    format!("01980000-0000-7000-8000-{n:012x}")
        .parse()
        .expect("fixture id")
}

pub fn removed(length: f64, a: f64, b: f64) -> f64 {
    (1. - PI / 4.) * length * (a * a + a * b + b * b) / 3.
}

pub struct Stock {
    pub doc: Document,
    pub edge: EntityReference,
    pub start: EntityReference,
    pub end: EntityReference,
}

pub fn variable(start: EntityReference, b: f64) -> VariableFillet {
    VariableFillet {
        start,
        end_radius_mm: Expression::constant(b).expect("finite endpoint"),
    }
}
pub fn add(edge: EntityReference, a: f64, variable: Option<VariableFillet>) -> EditChange {
    EditChange::AddFeature {
        object: id(7),
        body: id(2),
        name: Some("Round".into()),
        feature: FeatureAddition::Fillet {
            edges: vec![edge],
            radius_mm: Expression::constant(a).expect("finite radius"),
            variable,
        },
    }
}

fn profile(case: &str) -> Result<Sketch> {
    if case == "ring" {
        return circle(id(1), [0., 0.], 10.);
    }
    let mut s = rectangle(id(1), [0., 0.], [60., 40.])?;
    if case == "arc" {
        s.curves.truncate(2);
        s.curves[0].geometry = SketchGeometry::Arc {
            center: Point2::new(0., 0.)?,
            radius: 10.,
            start_angle: -PI / 2.,
            end_angle: PI / 2.,
        };
        s.curves[1].geometry = SketchGeometry::Line {
            start: Point2::new(0., 10.)?,
            end: Point2::new(0., -10.)?,
        };
    }
    if case == "tangent" {
        s.curves[1].geometry = SketchGeometry::Arc {
            center: Point2::new(60., 20.)?,
            radius: 20.,
            start_angle: -PI / 2.,
            end_angle: PI / 2.,
        };
        s.curves[3].geometry = SketchGeometry::Arc {
            center: Point2::new(0., 20.)?,
            radius: 20.,
            start_angle: PI / 2.,
            end_angle: 3. * PI / 2.,
        };
    }
    Ok(s)
}
pub fn stock(path: &Path, unit: Unit, case: &str) -> Result<Stock> {
    let mut doc = Document::create_with(path, unit, Unit::Degree)?;
    let mut s = profile(case)?;
    for (i, c) in s.curves.iter_mut().enumerate() {
        c.id = StableEntityId::from_bytes(id(20 + i).to_bytes())?;
    }
    let curve = s.curves[if case == "B" { 3 } else { 0 }].id;
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: id(1),
            name: None,
            plane: DatumPlane::Fixed {
                placement: Transform::IDENTITY,
            },
        },
        EditChange::AddSketch {
            object: id(4),
            name: None,
            sketch: s,
        },
        EditChange::AddBody {
            object: id(2),
            name: None,
            feature_object: id(3),
            feature_name: None,
            feature: extrusion(id(4), SolidOperation::NewBody, 10.)?,
        },
    ])?;
    let mut k = OcctKernel::new()?;
    let built = rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let n = &built.topology().features[&id(3)];
    let mut faces = std::collections::BTreeSet::new();
    for input in [NamingInput::Cap { end: true }, NamingInput::Curve(curve)] {
        let face = sweep_face(&built, &mut k, id(3), input)?;
        faces.insert(n.resolve(Name {
            kind: Kind::Face,
            digest: face.meaning.digest,
        })?);
    }
    let refs = |h, kind| {
        EntityReference::new(ReferenceMeaning {
            producer: id(3),
            digest: n.entities[&h].digest,
            kind,
            selection: Selection::One,
        })
    };
    let rim: Vec<_> = n
        .topology
        .entities(Kind::Edge)
        .filter(|h| n.topology.adjacent_faces[h] == faces)
        .collect();
    assert_eq!(rim.len(), 1);
    let edge = refs(rim[0], EntityKind::Edge);
    let mut ends = vec![];
    for v in n.topology.entities(Kind::Vertex) {
        if faces.is_subset(&n.topology.adjacent_faces[&v]) {
            let p = k.vertex_point(v)?;
            ends.push((p.x + p.y, refs(v, EntityKind::Vertex)));
        }
    }
    ends.sort_by(|x, y| x.0.total_cmp(&y.0));
    assert_eq!(ends.len(), if case == "ring" { 1 } else { 2 });
    built.release_all(&mut k);
    Ok(Stock {
        doc,
        edge,
        start: ends[0].1,
        end: ends.last().expect("end").1,
    })
}
