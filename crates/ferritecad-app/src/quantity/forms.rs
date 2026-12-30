// SPDX-License-Identifier: MIT
//! Edit the saved model through the same widgets in both display systems.
//! The CLI peer always receives an independent value in mm or radians.
use crate::{
    feature_parity::{cli, native},
    sessions::tests::tabs::Drawn,
    shells::shell_model::{Blank, Model, id},
    sketch_mode::tests::{
        widgets::{Ui, text},
        window::{apply, enter, open},
    },
};
use ferritecad_document::*;
use ferritecad_fixtures::{
    datum_planes::circle, feature_changes::plate_edge, result_sets::rectangle,
};
use ferritecad_jobs::SaveTarget;
use ferritecad_types::{Dimension, ObjectId, Point3, Result, Transform, Unit, Vec3};
use ferritecad_ui::ModelEdit;
use std::path::Path;

fn number(value: f64) -> Expression {
    Expression::constant(value).expect("fixture")
}

fn model(
    path: &Path,
    length: Unit,
    angle: Unit,
    slot: ExpressionSlot,
    edit: ModelEdit,
) -> Result<ObjectId> {
    use ExpressionSlot::*;
    let mut doc = Document::create_with(path, length, angle)?;
    let object = id(7);
    let add = |feature| EditChange::AddFeature {
        object,
        body: id(2),
        name: None,
        feature,
    };
    let plane = EditChange::AddDatumPlane {
        object: id(1),
        name: None,
        plane: DatumPlane::Fixed {
            placement: Transform::IDENTITY,
        },
    };
    if matches!(slot, HelixPitch | RevolveAngle) {
        let profile = id(4);
        let operation = SolidOperation::NewBody;
        let axis = RevolveAxis::SketchY;
        let feature = if slot == HelixPitch {
            FeatureAddition::Helix {
                profile,
                axis,
                pitch: number(5.),
                turns: number(1.),
                reversed: false,
                left_handed: false,
                operation,
            }
        } else {
            FeatureAddition::Revolve {
                profile,
                axis,
                regions: vec![],
                extent: RevolveExtent::Partial { angle: number(1.) },
                operation,
            }
        };
        doc.write_changes(&[
            plane,
            EditChange::AddSketch {
                object: profile,
                name: None,
                sketch: rectangle(id(1), [9., 0.], [11., 2.])?,
            },
            EditChange::AddBody {
                object: id(2),
                name: None,
                feature_object: object,
                feature_name: None,
                feature,
            },
        ])?;
    } else {
        let Model {
            document,
            side,
            top,
            ..
        } = Model::with_document(doc, &mut ferritecad_occt::OcctKernel::new()?, Blank::Box)?;
        doc = document;
        let change = match slot {
            ExtrudeDistance if edit == ModelEdit::Cut => {
                let tool = ferritecad_fixtures::feature_changes::circular_tool(
                    &doc,
                    id(2),
                    [10., 15.],
                    2.,
                    EndCondition::Blind {
                        distance: number(5.),
                    },
                )?;
                doc.write_changes(&tool.changes)?;
                doc.close()?;
                return Ok(tool.feature);
            }
            HoleDiameter => {
                doc.write_changes(&[
                    EditChange::AddDatumPlane {
                        object: id(5),
                        name: None,
                        plane: DatumPlane::Offset {
                            from: id(1),
                            distance_mm: number(20.),
                        },
                    },
                    EditChange::AddSketch {
                        object: id(6),
                        name: None,
                        sketch: Sketch {
                            plane: id(5),
                            curves: vec![crate::holes::hole_model::centre(0, 10., 15.)?],
                            constraints: vec![],
                        },
                    },
                ])?;
                add(FeatureAddition::Hole {
                    sketch: id(6),
                    diameter: number(5.),
                    reversed: false,
                    extent: HoleExtent::ThroughAll,
                    head: HoleHead::Simple,
                })
            }
            ExtrudeDistance => {
                doc.close()?;
                return Ok(id(3));
            }
            DatumOffset => EditChange::AddDatumPlane {
                object,
                name: None,
                plane: DatumPlane::Offset {
                    from: id(1),
                    distance_mm: number(5.),
                },
            },
            ShellThickness => add(FeatureAddition::Shell {
                direction: ShellDirection::Inward,
                faces: vec![top],
                thickness_mm: number(2.),
            }),
            DraftAngle => add(FeatureAddition::Draft {
                faces: vec![side],
                plane: id(1),
                reversed: false,
                angle: number(5f64.to_radians()),
            }),
            FilletRadius | ChamferDistance => {
                let edges = vec![plate_edge(&doc, id(2), 0)?];
                if slot == FilletRadius {
                    add(FeatureAddition::Fillet {
                        edges,
                        radius_mm: number(2.),
                        variable: None,
                    })
                } else {
                    add(FeatureAddition::Chamfer {
                        edges,
                        distance_mm: number(2.),
                    })
                }
            }
            MoveX => {
                let motion = Motion::Translate {
                    x: number(5.),
                    y: number(0.),
                    z: number(0.),
                };
                if edit == ModelEdit::EditMove {
                    add(FeatureAddition::MoveBody { motion })
                } else {
                    EditChange::AddBody {
                        object: id(8),
                        name: None,
                        feature_object: object,
                        feature_name: None,
                        feature: FeatureAddition::CopyBody {
                            source: CopySource::Body(id(2)),
                            motion,
                        },
                    }
                }
            }
            PatternSpacing | PatternAngle => {
                doc.write_changes(&[
                    EditChange::AddSketch {
                        object: id(5),
                        name: None,
                        sketch: circle(id(1), [10., 15.], 2.)?,
                    },
                    EditChange::AddFeature {
                        object: id(6),
                        body: id(2),
                        name: None,
                        feature: FeatureAddition::Extrude {
                            profile: id(5),
                            regions: vec![],
                            operation: SolidOperation::Cut,
                            reversed: false,
                            end_condition: EndCondition::ThroughAll,
                        },
                    },
                ])?;
                let count = number(2.);
                let transform = if slot == PatternSpacing {
                    PatternTransform::Linear {
                        second: None,
                        direction: PatternDirection::Vector {
                            x: 1.,
                            y: 0.,
                            z: 0.,
                        },
                        reversed: false,
                        count,
                        spacing_mm: number(10.),
                    }
                } else {
                    PatternTransform::Circular {
                        axis: PatternAxis::Axis {
                            origin: Point3::new(20., 15., 0.)?,
                            direction: Vec3::new(0., 0., 1.)?,
                        },
                        reversed: false,
                        count,
                        angle: number(1.),
                    }
                };
                add(FeatureAddition::Pattern {
                    source: PatternSource::Features {
                        features: vec![id(6)],
                    },
                    transform,
                })
            }
            _ => unreachable!(),
        };
        doc.write_changes(&[change])?;
    }
    doc.close()?;
    Ok(object)
}

fn check(edit: ModelEdit, slot: ExpressionSlot, new: f64) -> Result<()> {
    if !native() {
        return Ok(());
    }
    for (length, angle) in [(Unit::Inch, Unit::Degree), (Unit::Millimeter, Unit::Radian)] {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("before.fcad");
        let object = model(&path, length, angle, slot, edit)?;
        let bytes = std::fs::read(&path)?;
        let mut w = open(&path, Drawn::Native);
        let original = w
            .scene
            .edit_source
            .as_ref()
            .expect("source")
            .expression_slot(object, slot)
            .expect("slot")
            .expression
            .value();
        let unit = if slot.dimension() == Dimension::Angle {
            angle
        } else {
            length
        };
        let before = ferritecad_types::display_value(original, unit).to_string();
        enter(&mut w, object, edit);
        let mut ui = Ui::new(&mut w);
        ui.press(&mut w, "Cancel", true);
        assert!(!w.sessions.dirty());
        assert_eq!(std::fs::read(&path)?, bytes);
        enter(&mut w, object, edit);
        // The event loop forwards the idle session state to these editors.
        w.creates.sketch.cuts.set_session(true, true);
        w.creates.sketch.fillets.set_session(true, true);
        w.creates.sketch.chamfers.set_session(true, true);
        let typed = (new / unit.per_base_unit()).to_string().replace('.', ",");
        ui.type_value(&mut w, &before, &typed);
        ui.press(&mut w, "Apply", true);
        let forms = &mut w.creates.sketch;
        let request = forms
            .take_model_request()
            .or_else(|| forms.cuts.take_apply_request())
            .or_else(|| forms.fillets.take_apply_request())
            .or_else(|| forms.chamfers.take_apply_request());
        assert!(
            request.is_some(),
            "{edit:?} {unit}: {:?}",
            text(&ui.settle(&mut w))
        );
        let req = request.expect("Apply");
        assert!(apply(&mut w, req), "{}", w.sessions.status);
        let after = dir.path().join("after.fcad");
        let peer = dir.path().join("peer.fcad");
        assert!(w.save(SaveTarget::As(after.clone())).published);
        cli(&path, &peer, &[EditChange::constant(object, slot, new)?], 0)?;
        assert_eq!(
            Document::open_read_only(after)?.objects()?,
            Document::open_read_only(peer)?.objects()?
        );
    }
    Ok(())
}

macro_rules! cases {
    ($($name:ident: $edit:ident, $slot:ident, $value:expr;)*) => {$(
        #[test]
        fn $name()->Result<()>{check(ModelEdit::$edit,ExpressionSlot::$slot,$value)}
    )*}
}
cases! {
    cut: Cut, ExtrudeDistance, 6.35;
    hole: EditHole, HoleDiameter, 6.35;
    extrude: EditExtrude, ExtrudeDistance, 6.35;
    revolve: EditRevolve, RevolveAngle, std::f64::consts::FRAC_PI_2;
    helix: EditHelix, HelixPitch, 6.35;
    plane: EditPlane, DatumOffset, 6.35;
    fillet: Fillet, FilletRadius, 1.27;
    chamfer: Chamfer, ChamferDistance, 1.27;
    shell: EditShell, ShellThickness, 1.27;
    draft: EditDraft, DraftAngle, 3f64.to_radians();
    linear: EditPattern, PatternSpacing, 6.35;
    circular: EditPattern, PatternAngle, std::f64::consts::FRAC_PI_2;
    translation: EditMove, MoveX, 6.35;
    copy: EditCopy, MoveX, 6.35;
}

#[test]
fn refused_dimensions_reach_apply_in_document_units() -> Result<()> {
    use ExpressionSlot::*;
    use ModelEdit::*;
    if !native() {
        return Ok(());
    }
    for (length, angle) in [(Unit::Inch, Unit::Degree), (Unit::Millimeter, Unit::Radian)] {
        let amount = if length == Unit::Inch {
            "-0.25 in"
        } else {
            "-6.35 mm"
        };
        let quarter = if angle == Unit::Degree {
            "90 degrees"
        } else {
            "1.5707963267948966 rad"
        };
        let turn = if angle == Unit::Degree {
            "360 degrees"
        } else {
            "6.283185307179586 rad"
        };
        for (edit, slot, expected) in [
            (Cut, ExtrudeDistance, amount),
            (EditExtrude, ExtrudeDistance, amount),
            (EditHelix, HelixPitch, amount),
            (Fillet, FilletRadius, amount),
            (Chamfer, ChamferDistance, amount),
            (EditShell, ShellThickness, amount),
            (EditDraft, DraftAngle, quarter),
            (EditPattern, PatternAngle, turn),
            (EditPattern, PatternSpacing, "spacing must be positive"),
            (EditHole, HoleDiameter, "diameter must be positive"),
            (EditRevolve, RevolveAngle, "angle is not positive"),
        ] {
            let dir = tempfile::tempdir()?;
            let path = dir.path().join("before.fcad");
            let object = model(&path, length, angle, slot, edit)?;
            if slot == DraftAngle {
                let mut doc = Document::open(&path)?;
                doc.write_changes(&[EditChange::RenameObject {
                    object,
                    name: "Plate 25 mm".into(),
                }])?;
                doc.close()?;
            }
            let bytes = std::fs::read(&path)?;
            let mut w = open(&path, Drawn::Native);
            let request = ferritecad_jobs::EditRequest {
                source: path.clone(),
                expected: crate::sketch_mode::tests::window::version(&w),
                destination: Default::default(),
                changes: vec![EditChange::constant(object, slot, -6.35)?],
            };
            assert!(!apply(&mut w, request));
            assert!(
                w.sessions.status.contains(expected),
                "{edit:?} {slot:?} {length}: {}",
                w.sessions.status
            );
            if slot == DraftAngle {
                assert!(
                    w.sessions.status.contains("Plate 25 mm"),
                    "{}",
                    w.sessions.status
                );
            }
            assert!(!w.sessions.dirty());
            assert_eq!(std::fs::read(&path)?, bytes);
        }
    }
    Ok(())
}
