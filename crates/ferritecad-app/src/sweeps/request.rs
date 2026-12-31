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

    pub(crate) fn display(self, lang: ferritecad_ui::Language) -> &'static str {
        crate::language::phrases::object_prefix(lang, self.label())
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
    pub fn display(self, lang: ferritecad_ui::Language) -> &'static str {
        use crate::language::tr;
        match self {
            Self::Blind => tr!(lang, "Blind"),
            Self::Symmetric => tr!(lang, "Symmetric"),
            Self::ThroughAll => tr!(lang, "Through all"),
            Self::UpToNext => tr!(lang, "Up to next"),
            Self::SavedFace => tr!(lang, "Up to face (saved)"),
            Self::SavedVertex => tr!(lang, "Up to vertex (saved)"),
        }
    }
}

/// The immutable sweep fields against which editable text and choices are compared.
#[derive(Debug)]
pub(super) struct Saved {
    id: ObjectId,
    pub operation: SolidOperation,
    pub regions: usize,
    pub(super) number: SavedNumber,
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

    pub(crate) fn matches(&self, text: &str, unit: ferritecad_types::Unit) -> bool {
        if text == self.text {
            return true;
        }
        self.expression.as_ref().is_some_and(|e| {
            e.numeric_form_refusal().is_none()
                && crate::quantity::number(text, unit).is_ok_and(|v| v == e.value())
        })
    }
}

impl Saved {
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
    pub inputs: crate::quantity::Inputs,
    // A new operation has one identity throughout editing, preview and Apply.
    new_body: ObjectId,
    new_feature: ObjectId,
    pub saved: Option<Box<Saved>>,
    pub kind: Kind,
    pub sketch: ObjectId,
    pub region: Option<ferritecad_types::StableEntityId>,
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
    #[cfg(test)]
    pub fn new(kind: Kind, sketch: ObjectId, body: Option<ObjectId>) -> Self {
        Self::create(Default::default(), kind, sketch, body)
    }
    pub fn create(
        inputs: crate::quantity::Inputs,
        kind: Kind,
        sketch: ObjectId,
        body: Option<ObjectId>,
    ) -> Self {
        Self {
            saved: None,
            region: None,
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
            distance: crate::quantity::shown(10., inputs.length()),
            reversed: false,
            axis: RevolveAxis::SketchY,
            full_turn: true,
            angle: crate::quantity::shown(90f64.to_radians(), inputs.angle()),
            pitch: crate::quantity::shown(5., inputs.length()),
            inputs,
            turns: "1".into(),
            left_handed: false,
        }
    }

    #[cfg(test)]
    pub fn edit(object: &ObjectRecord, body: Option<ObjectId>) -> Option<Self> {
        Self::open(Default::default(), object, body)
    }
    pub fn open(
        inputs: crate::quantity::Inputs,
        object: &ObjectRecord,
        body: Option<ObjectId>,
    ) -> Option<Self> {
        let (mut draft, fields, operation, regions, value) = match &object.payload {
            ObjectPayload::Sweep(s) => {
                let mut draft = Self::create(inputs, Kind::Sweep, s.profile, body);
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
                let mut draft = Self::create(inputs, Kind::Loft, *loft.profiles.first()?, body);
                draft.sections.clone_from(&loft.profiles);
                draft.ruled = loft.ruled;
                let fields = Fields::Loft {
                    sections: loft.profiles.clone(),
                    ruled: loft.ruled,
                };
                (draft, fields, loft.operation, 0, None)
            }
            ObjectPayload::Extrude(e) => {
                let mut draft = Self::create(inputs, Kind::Extrude, e.profile, body);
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
                    draft.distance = crate::quantity::text(distance, draft.inputs.length());
                }
                let fields = Fields::Extrude {
                    end,
                    reversed: e.reversed,
                };
                (draft, fields, e.operation, e.regions.len(), value)
            }
            ObjectPayload::Helix(h) => {
                let mut draft = Self::create(inputs, Kind::Helix, h.profile, body);
                draft.axis = h.axis;
                draft.pitch = crate::quantity::text(&h.pitch, draft.inputs.length());
                draft.turns = crate::quantity::text(&h.turns, ferritecad_types::Unit::Unitless);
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
                let mut draft = Self::create(inputs, Kind::Revolve, r.profile, body);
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
                    draft.angle = crate::quantity::text(angle, draft.inputs.angle());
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
            None => self
                .inputs
                .value(&self.distance, self.inputs.length(), None),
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
        let angle = self.inputs.value(&self.angle, self.inputs.angle(), None)?;
        RevolveAngle::new(angle.value())?;
        Ok(RevolveExtent::Partial { angle })
    }

    fn edit_changes(
        &self,
        saved: &Saved,
        lang: ferritecad_ui::Language,
    ) -> Result<Vec<EditChange>> {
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
                let selected = self.sweep_path(lang)?;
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
                    && !saved.number.matches(&self.distance, self.inputs.length());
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
                    let unit = crate::quantity::unit(self.inputs.units, slot.dimension());
                    if !saved.matches(text, unit) {
                        changes.push(crate::quantity::change(
                            object,
                            slot,
                            saved.expression().expect("saved helix"),
                            self.inputs.value(text, unit, None)?,
                        ));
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
                    || (!self.full_turn && !saved.number.matches(&self.angle, self.inputs.angle()))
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

    fn sweep_path(&self, lang: ferritecad_ui::Language) -> Result<ObjectId> {
        self.path
            .ok_or_else(|| CadError::input(crate::language::tr!(lang, "Choose a path sketch.")))
    }

    pub fn changes(
        &self,
        objects: &[ObjectRecord],
        lang: ferritecad_ui::Language,
    ) -> Result<Vec<EditChange>> {
        if let Some(saved) = &self.saved {
            return self.edit_changes(saved, lang);
        }
        let feature = match self.kind {
            Kind::Sweep => FeatureAddition::Sweep {
                profile: self.sketch,
                path: self.sweep_path(lang)?,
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
                regions: self.region.into_iter().collect(),
                operation: self.operation,
                reversed: self.reversed,
                end_condition: self.end_condition(None)?,
            },
            Kind::Helix => FeatureAddition::Helix {
                profile: self.sketch,
                axis: self.axis,
                pitch: self.inputs.value(&self.pitch, self.inputs.length(), None)?,
                turns: self
                    .inputs
                    .value(&self.turns, ferritecad_types::Unit::Unitless, None)?,
                operation: self.operation,
                left_handed: self.left_handed,
                reversed: self.reversed,
            },
            Kind::Revolve => FeatureAddition::Revolve {
                profile: self.sketch,
                regions: self.region.into_iter().collect(),
                operation: self.operation,
                axis: self.axis,
                extent: self.extent()?,
            },
        };
        let name = Some(crate::object_names::next(objects, self.kind.label(), lang));
        Ok(vec![match self.operation {
            SolidOperation::NewBody => EditChange::AddBody {
                object: self.new_body,
                name: Some(crate::object_names::next(objects, "Body", lang)),
                feature_object: self.new_feature,
                feature_name: name,
                feature,
            },
            SolidOperation::Add | SolidOperation::Cut | SolidOperation::Intersect => {
                EditChange::AddFeature {
                    object: self.new_feature,
                    body: self.body.ok_or_else(|| {
                        CadError::input(crate::language::tr!(
                            lang,
                            "The document has no body to change."
                        ))
                    })?,
                    name,
                    feature,
                }
            }
            _ => {
                return Err(CadError::unsupported(crate::language::tr!(
                    lang,
                    "This sweep operation is not supported."
                )));
            }
        }])
    }
}

#[derive(Debug)]
pub(super) enum AxisChoice {
    SketchX,
    SketchY,
    Line(RevolveAxis, usize, String),
    Datum(RevolveAxis, String),
}

impl AxisChoice {
    pub(super) fn axis(&self) -> RevolveAxis {
        match self {
            Self::SketchX => RevolveAxis::SketchX,
            Self::SketchY => RevolveAxis::SketchY,
            Self::Line(axis, _, _) | Self::Datum(axis, _) => *axis,
        }
    }

    pub(super) fn display(&self, lang: ferritecad_ui::Language) -> String {
        match self {
            Self::SketchX => crate::language::tr!(lang, "Sketch X").into(),
            Self::SketchY => crate::language::tr!(lang, "Sketch Y").into(),
            Self::Line(_, k, coords) => {
                format!("{} {k}: {coords}", crate::language::tr!(lang, "Line"))
            }
            Self::Datum(_, name) => name.clone(),
        }
    }
}

pub(super) fn has_spline(presentation: &SketchPresentation) -> bool {
    presentation
        .curves()
        .iter()
        .any(|c| matches!(c.geometry(), SketchGeometry::Spline { .. }))
}

pub(super) fn axes_in(
    presentation: &SketchPresentation,
    unit: ferritecad_types::Unit,
) -> Vec<AxisChoice> {
    let mut axes = vec![AxisChoice::SketchX, AxisChoice::SketchY];
    for curve in presentation.curves() {
        if let SketchGeometry::Line { start, end } = curve.geometry() {
            let k = axes.len() - 1;
            axes.push(AxisChoice::Line(
                RevolveAxis::Line(curve.id()),
                k,
                format!(
                    "({}, {}) → ({}, {}) {unit}",
                    crate::quantity::shown(start.x, unit),
                    crate::quantity::shown(start.y, unit),
                    crate::quantity::shown(end.x, unit),
                    crate::quantity::shown(end.y, unit),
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
