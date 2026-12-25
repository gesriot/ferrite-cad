// SPDX-License-Identifier: MIT
use ferritecad_document::*;
use ferritecad_types::{ContentHash, ObjectId, Transform};

#[test]
fn definitions_round_trip_and_dependency_rows_are_exact() {
    let root = tempfile::tempdir().expect("directory");
    let mut doc = Document::create(root.path().join("planes.fcad")).expect("document");
    let fixed = ObjectId::new();
    let offset = ObjectId::new();
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: fixed,
            name: None,
            plane: DatumPlane::Fixed {
                placement: Transform::IDENTITY,
            },
        },
        EditChange::AddDatumPlane {
            object: offset,
            name: None,
            plane: DatumPlane::Offset {
                from: fixed,
                distance_mm: Expression::constant(-10.).expect("negative distance"),
            },
        },
    ])
    .expect("planes");
    assert!(doc.validate().expect("validate").is_ok());
    let mut face = EntityReference::new(ReferenceMeaning {
        producer: ObjectId::new(),
        kind: EntityKind::Face,
        digest: ContentHash::of_bytes(b"face"),
        selection: Selection::One,
    });
    let definition = DatumPlane::Face {
        result: face.meaning.producer,
        face,
        offset_mm: Expression::constant(0.).expect("zero"),
    };
    let payload = ObjectPayload::DatumPlane(definition);
    assert_eq!(
        ObjectPayload::from_storage_bytes(&payload.to_storage_bytes().expect("encode"))
            .expect("decode"),
        payload
    );
    assert!(
        doc.expression_slots()
            .expect("slots")
            .iter()
            .any(|slot| slot.object == offset && slot.slot == ExpressionSlot::DatumOffset)
    );
    doc.write_changes(&[
        EditChange::constant(offset, ExpressionSlot::DatumOffset, 0.).expect("zero"),
    ])
    .expect("zero offset");
    let dependency = Dependency {
        dependent: offset,
        dependency: fixed,
        role: DependencyRole::Plane,
    };
    doc.write(|w| w.remove_dependency(dependency))
        .expect("missing dependency");
    assert!(!doc.validate().expect("missing").is_ok());
    doc.write(|w| {
        w.add_dependency(dependency)?;
        w.add_dependency(Dependency {
            dependent: fixed,
            dependency: offset,
            role: DependencyRole::Plane,
        })
    })
    .expect("extra");
    let report = doc.validate().expect("cycle validation");
    assert!(report.errors().any(|e| e.message.contains("cycle")));
    assert!(
        report
            .errors()
            .any(|e| e.code == "reference.unexpected-edge")
    );
    face.meaning.kind = EntityKind::Edge;
    assert!(
        ObjectPayload::DatumPlane(DatumPlane::Face {
            result: face.meaning.producer,
            face,
            offset_mm: Expression::constant(0.).expect("zero")
        })
        .to_storage_bytes()
        .is_err()
    );
}

#[test]
fn geometric_inputs_round_trip_and_replacement_removes_obsolete_dependencies()
-> ferritecad_types::Result<()> {
    use DatumReference as R;
    use ferritecad_types::StableEntityId;
    let tmp = tempfile::tempdir()?;
    let mut d = Document::create(tmp.path().join("axes.fcad"))?;
    let base = ObjectId::new();
    let sketch = ObjectId::new();
    let plane = ObjectId::new();
    let points = [[0., 0.], [5., 0.], [3., 4.]].map(|[x, y]| SketchCurve {
        id: StableEntityId::new(),
        construction: false,
        projection: None,
        geometry: SketchGeometry::Point {
            at: Point2::new(x, y).expect("point"),
        },
    });
    let datum = R::Plane { object: base };
    let definition = DatumPlane::Points {
        points: Box::new(points.each_ref().map(|c| R::Point {
            sketch,
            point: SketchPointRef {
                curve: c.id,
                at: SketchPointSelector::At,
            },
        })),
    };
    d.write_changes(&[
        EditChange::AddDatumPlane {
            object: base,
            name: None,
            plane: DatumPlane::Fixed {
                placement: Transform::IDENTITY,
            },
        },
        EditChange::AddSketch {
            object: sketch,
            name: None,
            sketch: Sketch {
                plane: base,
                curves: points.to_vec(),
                constraints: vec![],
            },
        },
        EditChange::AddDatumPlane {
            object: plane,
            name: Some("Through points".into()),
            plane: definition.clone(),
        },
    ])?;
    let read = d.object(plane)?.expect("datum");
    assert_eq!(read.payload, ObjectPayload::DatumPlane(definition));
    assert!(d.validate()?.is_ok());
    assert!(d.dependent_closure(sketch)?.contains(&plane));
    let dependencies = |d: &Document| -> ferritecad_types::Result<Vec<_>> {
        Ok(d.dependencies()?
            .into_iter()
            .filter(|e| e.dependent == plane)
            .collect())
    };
    let dependency = Dependency {
        dependent: plane,
        dependency: sketch,
        role: DependencyRole::Profile,
    };
    assert_eq!(dependencies(&d)?, vec![dependency]);
    d.write(|w| w.remove_dependency(dependency))?;
    assert!(!d.validate()?.is_ok());
    d.write(|w| w.add_dependency(dependency))?;
    d.write_changes(&[EditChange::SetDatumPlane {
        object: plane,
        plane: DatumPlane::Midplane {
            first: datum,
            second: datum,
        },
    }])?;
    assert!(!d.dependent_closure(sketch)?.contains(&plane));
    assert_eq!(
        dependencies(&d)?,
        vec![Dependency {
            dependent: plane,
            dependency: base,
            role: DependencyRole::Plane
        }]
    );
    assert!(d.validate()?.is_ok());
    Ok(())
}

#[test]
fn an_edge_for_a_normal_plane_must_resolve_to_one_edge() {
    let result = ObjectId::new();
    let mut meaning = ReferenceMeaning {
        producer: result,
        kind: EntityKind::Edge,
        digest: ContentHash::of_bytes(b"ridge"),
        selection: Selection::AllDescendants,
    };
    let payload = |meaning| {
        ObjectPayload::DatumPlane(DatumPlane::Normal {
            curve: DatumReference::Model {
                result,
                entity: EntityReference::new(meaning),
            },
            end: DatumEnd::End,
        })
    };
    assert!(payload(meaning).to_storage_bytes().is_err());
    meaning.selection = Selection::One;
    assert!(payload(meaning).to_storage_bytes().is_ok());
    meaning.kind = EntityKind::Vertex;
    assert!(payload(meaning).to_storage_bytes().is_err());
}
