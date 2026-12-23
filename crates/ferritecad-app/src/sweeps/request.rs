// SPDX-License-Identifier: MIT
//! Saved sweep intent and its single transaction, independent of widgets.
use ferritecad_document::{
    EditChange, EndCondition, Expression, ExpressionSlot, FeatureAddition, ObjectPayload,
    ObjectRecord, RevolveAngle, RevolveAxis, RevolveExtent, SketchGeometry, SolidOperation,
};
use ferritecad_scene::SketchPresentation;
use ferritecad_types::{CadError, ObjectId, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Loft,
    Sweep,
    Extrude,
    Revolve,
    Helix,
}
impl Kind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Sweep => "Sweep",
            Self::Loft => "Loft",
            Self::Extrude => "Extrude",
            Self::Revolve => "Revolve",
            Self::Helix => "Helix",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum End {
    Blind,
    Symmetric,
    ThroughAll,
    UpToNext,
    SavedFace,
    SavedVertex,
}
impl End {
    pub fn label(self) -> &'static str {
        match self {
            Self::Blind => "Blind",
            Self::Symmetric => "Symmetric",
            Self::ThroughAll => "Through all",
            Self::UpToNext => "Up to next",
            Self::SavedFace => "Up to face (saved)",
            Self::SavedVertex => "Up to vertex (saved)",
        }
    }
}

/// The immutable sweep fields against which editable text and choices are compared.
#[derive(Debug)]
pub(super) struct Saved {
    id: ObjectId,
    pub operation: SolidOperation,
    pub regions: usize,
    number: SavedNumber,
    fields: Fields,
}

#[derive(Debug)]
enum Fields {
    Sweep {
        profile: ObjectId,
        path: ObjectId,
        reversed: bool,
    },
    Loft {
        sections: Vec<ObjectId>,
        ruled: bool,
    },
    Extrude {
        end: End,
        reversed: bool,
    },
    Revolve {
        axis: RevolveAxis,
        full: bool,
    },
    Helix {
        axis: RevolveAxis,
        turns: SavedNumber,
        left_handed: bool,
        reversed: bool,
    },
}

/// Original text and expression in a numeric field of a saved feature.
#[derive(Debug)]
pub(crate) struct SavedNumber {
    expression: Option<Expression>,
    text: String,
}

impl SavedNumber {
    pub(crate) fn new(expression: Option<&Expression>, text: String) -> Self {
        Self {
            expression: expression.cloned(),
            text,
        }
    }

    pub(crate) fn expression(&self) -> Option<&Expression> {
        self.expression.as_ref()
    }

    pub(crate) fn matches(&self, text: &str, to_document: impl FnOnce(f64) -> f64) -> bool {
        if text == self.text {
            return true;
        }
        let (Some(saved), Ok(value)) = (&self.expression, text.trim().parse::<f64>()) else {
            return false;
        };
        to_document(value).to_bits() == saved.value().to_bits()
    }

    pub(crate) fn formula(&self) -> Option<&str> {
        self.expression
            .as_ref()
            .filter(|e| e.numeric_form_refusal().is_some())
            .map(|e| e.source.as_str())
    }
}

impl Saved {
    pub fn formula(&self) -> Option<&str> {
        self.number.formula()
    }

    pub fn turns_formula(&self) -> Option<&str> {
        match &self.fields {
            Fields::Helix { turns, .. } => turns.formula(),
            _ => None,
        }
    }

    pub fn referenced_end(&self) -> Option<End> {
        match self.fields {
            Fields::Extrude {
                end: end @ (End::SavedFace | End::SavedVertex),
                ..
            } => Some(end),
            _ => None,
        }
    }
}
#[derive(Debug)]
pub(super) struct Draft {
    // A new operation has one identity throughout editing, preview and Apply.
    new_body: ObjectId,
    new_feature: ObjectId,
    pub saved: Option<Box<Saved>>,
    pub kind: Kind,
    pub sketch: ObjectId,
    pub path: Option<ObjectId>,
    pub operation: SolidOperation,
    pub body: Option<ObjectId>,
    pub sections: Vec<ObjectId>,
    pub ruled: bool,
    pub end: End,
    pub distance: String,
    pub reversed: bool,
    pub axis: RevolveAxis,
    pub full_turn: bool,
    pub angle: String,
    pub pitch: String,
    pub turns: String,
    pub left_handed: bool,
}
impl Draft {
    pub fn new(kind: Kind, sketch: ObjectId, body: Option<ObjectId>) -> Self {
        Self {
            saved: None,
            new_body: ObjectId::new(),
            new_feature: ObjectId::new(),
            kind,
            sketch,
            path: None,
            operation: SolidOperation::NewBody,
            body,
            sections: if kind == Kind::Loft {
                vec![sketch]
            } else {
                Vec::new()
            },
            ruled: false,
            end: End::Blind,
            distance: "10".into(),
            reversed: false,
            axis: RevolveAxis::SketchY,
            full_turn: true,
            angle: "90".into(),
            pitch: "5".into(),
            turns: "1".into(),
            left_handed: false,
        }
    }

    pub fn edit(object: &ObjectRecord, body: Option<ObjectId>) -> Option<Self> {
        let (mut draft, fields, operation, regions, value) = match &object.payload {
            ObjectPayload::Sweep(s) => {
                let mut draft = Self::new(Kind::Sweep, s.profile, body);
                draft.path = Some(s.path);
                draft.reversed = s.reversed;
                let fields = Fields::Sweep {
                    profile: s.profile,
                    path: s.path,
                    reversed: s.reversed,
                };
                (draft, fields, s.operation, 0, None)
            }
            ObjectPayload::Loft(loft) => {
                let mut draft = Self::new(Kind::Loft, *loft.profiles.first()?, body);
                draft.sections.clone_from(&loft.profiles);
                draft.ruled = loft.ruled;
                let fields = Fields::Loft {
                    sections: loft.profiles.clone(),
                    ruled: loft.ruled,
                };
                (draft, fields, loft.operation, 0, None)
            }
            ObjectPayload::Extrude(e) => {
                let mut draft = Self::new(Kind::Extrude, e.profile, body);
                let (end, value) = match &e.end_condition {
                    EndCondition::Blind { distance } => (End::Blind, Some(distance)),
                    EndCondition::Symmetric { distance } => (End::Symmetric, Some(distance)),
                    EndCondition::ThroughAll => (End::ThroughAll, None),
                    EndCondition::UpToNext => (End::UpToNext, None),
                    EndCondition::UpToFace { .. } => (End::SavedFace, None),
                    EndCondition::UpToVertex { .. } => (End::SavedVertex, None),
                    _ => return None,
                };
                draft.end = end;
                draft.reversed = e.reversed;
                if let Some(distance) = value {
                    draft.distance = distance.value().to_string();
                }
                let fields = Fields::Extrude {
                    end,
                    reversed: e.reversed,
                };
                (draft, fields, e.operation, e.regions.len(), value)
            }
            ObjectPayload::Helix(h) => {
                let mut draft = Self::new(Kind::Helix, h.profile, body);
                draft.axis = h.axis;
                draft.pitch = h.pitch.value().to_string();
                draft.turns = h.turns.value().to_string();
                draft.left_handed = h.left_handed;
                draft.reversed = h.reversed;
                let fields = Fields::Helix {
                    axis: h.axis,
                    turns: SavedNumber::new(Some(&h.turns), draft.turns.clone()),
                    left_handed: h.left_handed,
                    reversed: h.reversed,
                };
                (draft, fields, h.operation, 0, Some(&h.pitch))
            }
            ObjectPayload::Revolve(r) => {
                let mut draft = Self::new(Kind::Revolve, r.profile, body);
                draft.axis = r.axis;
                let value = match &r.extent {
                    RevolveExtent::FullTurn => None,
                    RevolveExtent::Partial { angle } | RevolveExtent::ByAngle { angle } => {
                        Some(angle)
                    }
                    _ => return None,
                };
                draft.full_turn = value.is_none();
                if let Some(angle) = value {
                    draft.angle = ferritecad_types::display_degrees(angle.value()).to_string();
                }
                let fields = Fields::Revolve {
                    axis: r.axis,
                    full: draft.full_turn,
                };
                (draft, fields, r.operation, r.regions.len(), value)
            }
            _ => return None,
        };
        draft.operation = operation;
        draft.saved = Some(Box::new(Saved {
            id: object.id,
            fields,
            operation,
            regions,
            number: SavedNumber::new(
                value,
                match draft.kind {
                    Kind::Sweep | Kind::Loft => String::new(),
                    Kind::Extrude => draft.distance.clone(),
                    Kind::Revolve => draft.angle.clone(),
                    Kind::Helix => draft.pitch.clone(),
                },
            ),
        }));
        Some(draft)
    }

    fn end_condition(&self, retained: Option<&Expression>) -> Result<EndCondition> {
        let distance = || match retained {
            Some(value) => Ok(value.clone()),
            None => Expression::constant(
                self.distance
                    .trim()
                    .parse()
                    .map_err(|_| CadError::input("enter a finite distance in mm"))?,
            ),
        };
        Ok(match self.end {
            End::Blind => EndCondition::Blind {
                distance: distance()?,
            },
            End::Symmetric => EndCondition::Symmetric {
                distance: distance()?,
            },
            End::ThroughAll => EndCondition::ThroughAll,
            End::UpToNext => EndCondition::UpToNext,
            End::SavedFace | End::SavedVertex => unreachable!("saved end stays in the document"),
        })
    }

    fn extent(&self) -> Result<RevolveExtent> {
        if self.full_turn {
            return Ok(RevolveExtent::FullTurn);
        }
        // Validate the converted radians against the document’s partial-angle bounds.
        let angle = Expression::constant(crate::sketch::number(&self.angle)?.to_radians())?;
        RevolveAngle::new(angle.value())?;
        Ok(RevolveExtent::Partial { angle })
    }

    fn edit_changes(&self, saved: &Saved) -> Result<Vec<EditChange>> {
        let mut changes = Vec::new();
        let object = saved.id;
        if self.operation != saved.operation {
            changes.push(EditChange::SetOperation {
                object,
                operation: self.operation,
            });
        }
        match &saved.fields {
            Fields::Sweep {
                profile,
                path,
                reversed,
            } => {
                if self.sketch != *profile {
                    changes.push(EditChange::SetSweepProfile {
                        object,
                        profile: self.sketch,
                    });
                }
                let selected = self.sweep_path()?;
                if selected != *path {
                    changes.push(EditChange::SetSweepPath {
                        object,
                        path: selected,
                    });
                }
                if self.reversed != *reversed {
                    changes.push(EditChange::SetReversed {
                        object,
                        reversed: self.reversed,
                    });
                }
            }
            Fields::Loft { sections, ruled } => {
                if self.sections != *sections {
                    changes.push(EditChange::SetLoftProfiles {
                        object,
                        profiles: self.sections.clone(),
                    });
                }
                if self.ruled != *ruled {
                    changes.push(EditChange::SetLoftRuled {
                        object,
                        ruled: self.ruled,
                    });
                }
            }
            Fields::Extrude { end, reversed } => {
                let distance_changed = matches!(self.end, End::Blind | End::Symmetric)
                    && !saved.number.matches(&self.distance, |mm| mm);
                if self.end != *end || distance_changed {
                    let retained = saved
                        .number
                        .expression
                        .as_ref()
                        .filter(|_| !distance_changed);
                    changes.push(EditChange::SetEndCondition {
                        object,
                        end_condition: self.end_condition(retained)?,
                    });
                }
                if self.reversed != *reversed {
                    changes.push(EditChange::SetReversed {
                        object,
                        reversed: self.reversed,
                    });
                }
            }
            Fields::Helix {
                axis,
                turns,
                left_handed,
                reversed,
            } => {
                if self.axis != *axis {
                    changes.push(EditChange::SetHelixAxis {
                        object,
                        axis: self.axis,
                    });
                }
                for (slot, saved, text) in [
                    (ExpressionSlot::HelixPitch, &saved.number, &self.pitch),
                    (ExpressionSlot::HelixTurns, turns, &self.turns),
                ] {
                    if !saved.matches(text, |n| n) {
                        changes.push(EditChange::constant(
                            object,
                            slot,
                            crate::sketch::number(text)?,
                        )?);
                    }
                }
                if self.left_handed != *left_handed {
                    changes.push(EditChange::SetHelixHandedness {
                        object,
                        left_handed: self.left_handed,
                    });
                }
                if self.reversed != *reversed {
                    changes.push(EditChange::SetReversed {
                        object,
                        reversed: self.reversed,
                    });
                }
            }
            Fields::Revolve { axis, full } => {
                if self.axis != *axis {
                    changes.push(EditChange::SetRevolveAxis {
                        object,
                        axis: self.axis,
                    });
                }
                if self.full_turn != *full
                    || (!self.full_turn && !saved.number.matches(&self.angle, f64::to_radians))
                {
                    changes.push(EditChange::SetRevolveExtent {
                        object,
                        extent: self.extent()?,
                    });
                }
            }
        }
        Ok(changes)
    }

    fn sweep_path(&self) -> Result<ObjectId> {
        self.path
            .ok_or_else(|| CadError::input("Choose a path sketch."))
    }

    pub fn changes(&self, objects: &[ObjectRecord]) -> Result<Vec<EditChange>> {
        if let Some(saved) = &self.saved {
            return self.edit_changes(saved);
        }
        let feature = match self.kind {
            Kind::Sweep => FeatureAddition::Sweep {
                profile: self.sketch,
                path: self.sweep_path()?,
                reversed: self.reversed,
                operation: self.operation,
            },
            Kind::Loft => FeatureAddition::Loft {
                profiles: self.sections.clone(),
                ruled: self.ruled,
                operation: self.operation,
            },
            Kind::Extrude => FeatureAddition::Extrude {
                profile: self.sketch,
                regions: Vec::new(),
                operation: self.operation,
                reversed: self.reversed,
                end_condition: self.end_condition(None)?,
            },
            Kind::Helix => FeatureAddition::Helix {
                profile: self.sketch,
                axis: self.axis,
                pitch: Expression::constant(crate::sketch::number(&self.pitch)?)?,
                turns: Expression::constant(crate::sketch::number(&self.turns)?)?,
                operation: self.operation,
                left_handed: self.left_handed,
                reversed: self.reversed,
            },
            Kind::Revolve => FeatureAddition::Revolve {
                profile: self.sketch,
                regions: Vec::new(),
                operation: self.operation,
                axis: self.axis,
                extent: self.extent()?,
            },
        };
        let name = Some(crate::object_names::next(objects, self.kind.label()));
        Ok(vec![match self.operation {
            SolidOperation::NewBody => EditChange::AddBody {
                object: self.new_body,
                name: Some(crate::object_names::next(objects, "Body")),
                feature_object: self.new_feature,
                feature_name: name,
                feature,
            },
            SolidOperation::Add | SolidOperation::Cut | SolidOperation::Intersect => {
                EditChange::AddFeature {
                    object: self.new_feature,
                    body: self
                        .body
                        .ok_or_else(|| CadError::input("The document has no body to change."))?,
                    name,
                    feature,
                }
            }
            _ => {
                return Err(CadError::unsupported(
                    "This sweep operation is not supported.",
                ));
            }
        }])
    }
}

pub(super) fn has_spline(presentation: &SketchPresentation) -> bool {
    presentation
        .curves()
        .iter()
        .any(|c| matches!(c.geometry(), SketchGeometry::Spline { .. }))
}

pub(super) fn axes(presentation: &SketchPresentation) -> Vec<(RevolveAxis, String)> {
    let mut axes = vec![
        (RevolveAxis::SketchX, "Sketch X".into()),
        (RevolveAxis::SketchY, "Sketch Y".into()),
    ];
    for curve in presentation.curves() {
        if let SketchGeometry::Line { start, end } = curve.geometry() {
            let k = axes.len() - 1;
            axes.push((
                RevolveAxis::Line(curve.id()),
                format!(
                    "Line {k}: ({}, {}) → ({}, {}) mm",
                    crate::numeric::mm(start.x),
                    crate::numeric::mm(start.y),
                    crate::numeric::mm(end.x),
                    crate::numeric::mm(end.y),
                ),
            ));
        }
    }
    axes
}

#[cfg(test)]
impl super::Editor {
    /// The selected saved extrusion and its field exactly as left in the tab.
    pub(crate) fn distance_draft(&self) -> Option<(ObjectId, &str)> {
        let draft = &self.form.as_ref()?.draft;
        (draft.kind == Kind::Extrude).then_some((draft.saved.as_ref()?.id, &draft.distance))
    }

    pub(crate) fn type_distance(&mut self, id: ObjectId, text: &str) {
        assert_eq!(self.distance_draft().map(|(object, _)| object), Some(id));
        text.clone_into(&mut self.form.as_mut().expect("extrusion form").draft.distance);
    }
}
