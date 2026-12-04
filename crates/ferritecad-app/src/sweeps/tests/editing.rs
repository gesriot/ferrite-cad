// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::{
    EntityKind, EntityReference, Extrude, ReferenceMeaning, Revolve, Selection,
};
use ferritecad_types::ContentHash;

fn number(value: f64) -> Expression {
    Expression::constant(value).expect("finite fixture")
}

fn object(payload: ObjectPayload) -> ObjectRecord {
    let f = Drawing::new(rectangle(), true);
    let mut feature = f.doc.object(f.feature).expect("read").expect("feature");
    feature.payload = payload;
    feature
}

fn extrude(condition: EndCondition) -> ObjectRecord {
    object(ObjectPayload::Extrude(Extrude {
        profile: ObjectId::new(),
        regions: vec![StableEntityId::new()],
        end_condition: condition,
        reversed: true,
        operation: SolidOperation::Add,
        previous: Some(ObjectId::new()),
    }))
}

fn revolve(axis: RevolveAxis, extent: RevolveExtent) -> ObjectRecord {
    object(ObjectPayload::Revolve(Revolve {
        profile: ObjectId::new(),
        regions: vec![],
        axis,
        extent,
        operation: SolidOperation::NewBody,
        previous: None,
    }))
}

fn draft(feature: &ObjectRecord) -> Draft {
    Draft::edit(feature, Some(ObjectId::new())).expect("stored sweep")
}

fn reference(kind: EntityKind, result: ObjectId) -> EntityReference {
    EntityReference::new(ReferenceMeaning {
        producer: result,
        digest: ContentHash::of_bytes(b"saved end"),
        kind,
        selection: Selection::One,
    })
}

#[test]
fn every_saved_end_opens_at_its_value_and_returning_to_it_keeps_the_exact_end() {
    let result = ObjectId::new();
    for (condition, end, distance) in [
        (
            EndCondition::Blind {
                distance: number(4.5),
            },
            End::Blind,
            "4.5",
        ),
        (
            EndCondition::Symmetric {
                distance: number(2.),
            },
            End::Symmetric,
            "2",
        ),
        (EndCondition::ThroughAll, End::ThroughAll, "10"),
        (EndCondition::UpToNext, End::UpToNext, "10"),
        (
            EndCondition::UpToFace {
                result,
                face: reference(EntityKind::Face, result),
                offset_mm: number(3.25),
            },
            End::SavedFace,
            "10",
        ),
        (
            EndCondition::UpToVertex {
                result,
                vertex: reference(EntityKind::Vertex, result),
            },
            End::SavedVertex,
            "10",
        ),
    ] {
        let feature = extrude(condition);
        let mut d = draft(&feature);
        assert_eq!(d.kind, Kind::Extrude);
        assert_eq!(d.operation, SolidOperation::Add);
        assert_eq!(d.end, end);
        assert_eq!(d.distance, distance);
        assert!(d.reversed);
        assert_eq!(d.saved.as_ref().expect("saved").regions, 1);
        assert_eq!(d.changes(&[]).expect("unchanged"), []);
        d.end = if end == End::Symmetric {
            End::Blind
        } else {
            End::Symmetric
        };
        assert!(matches!(
            d.changes(&[]).expect("different end").as_slice(),
            [EditChange::SetEndCondition { .. }]
        ));
        d.end = end;
        d.reversed = false;
        assert_eq!(
            d.changes(&[]).expect("only direction"),
            [EditChange::SetReversed {
                object: feature.id,
                reversed: false
            }]
        );
    }
}

#[test]
fn retyped_distance_is_a_change_and_all_extrude_fields_follow_transaction_order() {
    let feature = extrude(EndCondition::Blind {
        distance: number(4.),
    });
    let mut d = draft(&feature);
    d.distance = "4.0".into();
    let end = EditChange::SetEndCondition {
        object: feature.id,
        end_condition: EndCondition::Blind {
            distance: number(4.),
        },
    };
    assert_eq!(
        d.changes(&[]).expect("changed text"),
        std::slice::from_ref(&end)
    );
    d.operation = SolidOperation::Cut;
    d.reversed = false;
    assert_eq!(
        d.changes(&[]).expect("ordered fields"),
        [
            EditChange::SetOperation {
                object: feature.id,
                operation: SolidOperation::Cut
            },
            end,
            EditChange::SetReversed {
                object: feature.id,
                reversed: false
            },
        ]
    );
}

#[test]
fn distance_formula_moves_to_symmetric_without_changing_its_source_or_value() {
    let distance = Expression::new("width * 2", 16.).expect("expression");
    let feature = extrude(EndCondition::Blind {
        distance: distance.clone(),
    });
    let mut d = draft(&feature);
    assert_eq!(
        d.saved.as_ref().expect("saved").formula(),
        Some("width * 2")
    );
    d.end = End::Symmetric;
    assert_eq!(
        d.changes(&[]).expect("symmetric"),
        [EditChange::SetEndCondition {
            object: feature.id,
            end_condition: EndCondition::Symmetric { distance }
        }]
    );
}

#[test]
fn editing_only_the_axis_preserves_partial_radians_and_the_by_angle_variant() {
    let line = RevolveAxis::Line(StableEntityId::new());
    for axis in [RevolveAxis::SketchX, RevolveAxis::SketchY, line] {
        for extent in [
            RevolveExtent::FullTurn,
            RevolveExtent::Partial { angle: number(2.4) },
            RevolveExtent::ByAngle { angle: number(2.4) },
            RevolveExtent::ByAngle {
                angle: Expression::new("swing * 2", 2.4).expect("angle"),
            },
        ] {
            let full = matches!(extent, RevolveExtent::FullTurn);
            let formula = match &extent {
                RevolveExtent::ByAngle { angle } if angle.source == "swing * 2" => {
                    Some("swing * 2")
                }
                _ => None,
            };
            let feature = revolve(axis, extent);
            let mut d = draft(&feature);
            assert_eq!(d.axis, axis);
            assert_eq!(d.full_turn, full);
            assert_eq!(
                d.angle,
                if full {
                    "90".to_owned()
                } else {
                    ferritecad_types::display_degrees(2.4).to_string()
                }
            );
            assert_eq!(d.operation, SolidOperation::NewBody);
            let saved = d.saved.as_ref().expect("saved");
            assert_eq!(saved.regions, 0);
            assert_eq!(saved.formula(), formula);
            assert_eq!(d.changes(&[]).expect("unchanged"), []);
            d.axis = if axis == line {
                RevolveAxis::SketchX
            } else {
                line
            };
            assert_eq!(
                d.changes(&[]).expect("axis only"),
                [EditChange::SetRevolveAxis {
                    object: feature.id,
                    axis: d.axis
                }]
            );
            d.axis = axis;
            assert_eq!(d.changes(&[]).expect("restored axis"), []);
        }
    }
}

#[test]
fn changed_axis_precedes_extent_and_a_saved_angle_can_switch_to_full() {
    let feature = revolve(RevolveAxis::SketchY, RevolveExtent::FullTurn);
    let mut d = draft(&feature);
    d.axis = RevolveAxis::SketchX;
    d.full_turn = false;
    assert_eq!(
        d.changes(&[]).expect("two changes"),
        [
            EditChange::SetRevolveAxis {
                object: feature.id,
                axis: RevolveAxis::SketchX
            },
            EditChange::SetRevolveExtent {
                object: feature.id,
                extent: RevolveExtent::Partial {
                    angle: number(std::f64::consts::FRAC_PI_2)
                }
            },
        ]
    );
    let feature = revolve(
        RevolveAxis::SketchY,
        RevolveExtent::ByAngle { angle: number(2.4) },
    );
    let mut d = draft(&feature);
    d.full_turn = true;
    assert_eq!(
        d.changes(&[]).expect("full turn"),
        [EditChange::SetRevolveExtent {
            object: feature.id,
            extent: RevolveExtent::FullTurn
        }]
    );
}
