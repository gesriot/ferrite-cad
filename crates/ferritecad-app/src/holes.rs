// SPDX-License-Identifier: MIT
//! A versioned drilling profile. Only dimensions of the selected profile participate in Apply.
use crate::{sketch_facts::Source, sweeps::SavedNumber};
use ferritecad_document::{
    DocumentVersion, EditChange, Expression, ExpressionSlot, FeatureAddition, Hole, HoleExtent,
    HoleHead, HoleTip, ObjectPayload, ObjectRecord,
};
use ferritecad_jobs::EditRequest;
use ferritecad_types::{CadError, ObjectId, Result, display_degrees};
use ferritecad_ui::ModelKey;
use std::path::{Path, PathBuf};

mod draw;

fn centres(object: &ObjectRecord) -> usize {
    match &object.payload {
        ObjectPayload::Sketch(sketch) => sketch.hole_points().count(),
        _ => 0,
    }
}

fn targets(source: &Source) -> impl Iterator<Item = ObjectId> + '_ {
    source.model_tree.rows.iter().filter_map(|row| {
        (row.solid_count.is_some_and(|n| n > 0) && row.id.1.is_none()).then_some(row.id.0)
    })
}

pub(crate) fn available(source: &Source, object: &ObjectRecord) -> std::result::Result<(), String> {
    match centres(object) {
        0 => Err("Select a sketch with a non-construction point.".into()),
        1001.. => Err("A Hole can use at most 1000 non-construction points.".into()),
        _ if targets(source).next().is_none() => {
            Err("Hole needs a body with a built solid.".into())
        }
        _ => Ok(()),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Head {
    Simple,
    Counterbore,
    Countersink,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Profile {
    blind: bool,
    drill: bool,
    head: Head,
    reversed: bool,
}

impl Profile {
    fn from_hole(hole: &Hole) -> Self {
        Self {
            blind: matches!(hole.extent, HoleExtent::Blind { .. }),
            drill: matches!(
                hole.extent,
                HoleExtent::Blind {
                    tip: HoleTip::Drill { .. },
                    ..
                }
            ),
            head: match hole.head {
                HoleHead::Simple => Head::Simple,
                HoleHead::Counterbore { .. } => Head::Counterbore,
                HoleHead::Countersink { .. } => Head::Countersink,
            },
            reversed: hole.reversed,
        }
    }
}

#[derive(Debug)]
struct Field {
    slot: ExpressionSlot,
    text: String,
    saved: SavedNumber,
    angle: bool,
}

impl Field {
    fn new(source: &Source, id: Option<ObjectId>, slot: ExpressionSlot, default: &str) -> Self {
        let angle = matches!(
            slot,
            ExpressionSlot::HoleTipAngle | ExpressionSlot::HoleHeadAngle
        );
        let expression = id
            .and_then(|id| source.expression_slot(id, slot))
            .map(|s| &s.expression);
        let text = match expression {
            Some(e) if angle => display_degrees(e.value()).to_string(),
            Some(e) => e.value().to_string(),
            None => default.into(),
        };
        Self {
            slot,
            saved: SavedNumber::new(expression, text.clone()),
            text,
            angle,
        }
    }

    fn internal(&self, x: f64) -> f64 {
        if self.angle { x.to_radians() } else { x }
    }

    fn changed(&self) -> bool {
        !self.saved.matches(&self.text, |x| self.internal(x))
    }

    fn expression(&self) -> Result<Expression> {
        if let Some(expression) = self.saved.expression()
            && !self.changed()
        {
            return Ok(expression.clone());
        }
        Expression::constant(self.internal(crate::sketch::number(&self.text)?))
    }
}

#[derive(Debug)]
struct Form {
    new_feature: ObjectId,
    path: PathBuf,
    version: DocumentVersion,
    saved: Option<(ObjectId, Profile)>,
    name: String,
    sketch: ObjectId,
    drawing: String,
    count: usize,
    bodies: Vec<(ObjectId, String)>,
    body: Option<ObjectId>,
    profile: Profile,
    diameter: Field,
    depth: Field,
    tip_angle: Field,
    head_diameter: Field,
    head_depth: Field,
    head_angle: Field,
    refusal: Option<String>,
    dismissed: Option<String>,
}

impl Form {
    fn extent(&self) -> Result<HoleExtent> {
        if !self.profile.blind {
            return Ok(HoleExtent::ThroughAll);
        }
        Ok(HoleExtent::Blind {
            depth: self.depth.expression()?,
            tip: if self.profile.drill {
                HoleTip::Drill {
                    angle: self.tip_angle.expression()?,
                }
            } else {
                HoleTip::Flat
            },
        })
    }

    fn head(&self) -> Result<HoleHead> {
        Ok(match self.profile.head {
            Head::Simple => HoleHead::Simple,
            Head::Counterbore => HoleHead::Counterbore {
                diameter: self.head_diameter.expression()?,
                depth: self.head_depth.expression()?,
            },
            Head::Countersink => HoleHead::Countersink {
                diameter: self.head_diameter.expression()?,
                angle: self.head_angle.expression()?,
            },
        })
    }

    fn changes(&self) -> Result<Vec<EditChange>> {
        let p = self.profile;
        let Some((object, original)) = self.saved else {
            return Ok(vec![EditChange::AddFeature {
                object: self.new_feature,
                body: self
                    .body
                    .ok_or_else(|| CadError::input("Choose a body for the hole."))?,
                name: Some(self.name.clone()),
                feature: FeatureAddition::Hole {
                    sketch: self.sketch,
                    diameter: self.diameter.expression()?,
                    reversed: p.reversed,
                    extent: self.extent()?,
                    head: self.head()?,
                },
            }]);
        };
        let mut changes = Vec::new();
        if p.blind != original.blind || (p.blind && p.drill != original.drill) {
            changes.push(EditChange::SetHoleExtent {
                object,
                extent: self.extent()?,
            });
        }
        if p.head != original.head {
            changes.push(EditChange::SetHoleHead {
                object,
                head: self.head()?,
            });
        }
        if p.reversed != original.reversed {
            changes.push(EditChange::SetHoleDirection {
                object,
                reversed: p.reversed,
            });
        }
        // A variant change supplies new slots but deliberately retains shared ones.
        for (field, applies) in [
            (&self.diameter, true),
            (&self.depth, p.blind),
            (&self.tip_angle, p.blind && p.drill),
            (&self.head_diameter, p.head != Head::Simple),
            (&self.head_depth, p.head == Head::Counterbore),
            (&self.head_angle, p.head == Head::Countersink),
        ] {
            if applies && field.saved.expression().is_some() && field.changed() {
                changes.push(EditChange::constant(
                    object,
                    field.slot,
                    field.expression()?.value(),
                )?);
            }
        }
        Ok(changes)
    }
}

#[derive(Debug, Default)]
pub(crate) struct Editor {
    form: Option<Box<Form>>,
    pending: Option<EditRequest>,
    can_apply: bool,
}

impl Editor {
    pub(crate) fn preview(&self) -> Option<Result<crate::sessions::preview::Request>> {
        let form = self.form.as_ref()?;
        Some(
            form.changes()
                .map(|changes| crate::sessions::preview::Request {
                    expected: form.version,
                    changes,
                }),
        )
    }
    pub(crate) fn active(&self) -> bool {
        self.form.is_some()
    }
    pub(crate) fn set_apply(&mut self, available: bool) {
        self.can_apply = available;
    }
    pub(crate) fn take_request(&mut self) -> Option<EditRequest> {
        self.pending.take()
    }

    pub(crate) fn begin(&mut self, path: &Path, source: &Source, sketch: ObjectId) -> bool {
        self.open(path, source, sketch, None)
    }

    pub(crate) fn edit(&mut self, path: &Path, source: &Source, row: ModelKey) -> bool {
        let Some(record) = source.objects.iter().find(|o| o.id == row.0) else {
            return false;
        };
        let ObjectPayload::Hole(hole) = &record.payload else {
            return false;
        };
        self.open(
            path,
            source,
            hole.sketch,
            Some((row, Profile::from_hole(hole))),
        )
    }

    fn open(
        &mut self,
        path: &Path,
        source: &Source,
        sketch: ObjectId,
        edit: Option<(ModelKey, Profile)>,
    ) -> bool {
        if self.active() || source.refusal.is_some() {
            return false;
        }
        let Some(drawing) = source.objects.iter().find(|o| o.id == sketch) else {
            return false;
        };
        let label = |id| {
            source
                .model_tree
                .rows
                .iter()
                .find(|r| r.id.0 == id)
                .map(|r| r.name.clone())
                .unwrap_or_else(|| "Unnamed".into())
        };
        let (name, bodies, body, profile) = if let Some((row, profile)) = edit {
            let bodies = row
                .1
                .into_iter()
                .map(|id| (id, source.body_label(id)))
                .collect();
            (label(row.0), bodies, row.1, profile)
        } else {
            let bodies: Vec<_> = targets(source)
                .map(|id| (id, source.body_label(id)))
                .collect();
            let body = (bodies.len() == 1).then(|| bodies[0].0);
            (
                crate::object_names::next(&source.objects, "Hole"),
                bodies,
                body,
                Profile {
                    blind: false,
                    drill: false,
                    head: Head::Simple,
                    reversed: false,
                },
            )
        };
        let saved = edit.map(|(row, p)| (row.0, p));
        let field = |slot, default| Field::new(source, saved.map(|s| s.0), slot, default);
        self.form = Some(Box::new(Form {
            new_feature: ObjectId::new(),
            path: path.into(),
            version: source.version,
            saved,
            name,
            sketch,
            drawing: label(sketch),
            count: centres(drawing),
            bodies,
            body,
            profile,
            diameter: field(ExpressionSlot::HoleDiameter, "6"),
            depth: field(ExpressionSlot::HoleDepth, "8"),
            tip_angle: field(ExpressionSlot::HoleTipAngle, "118"),
            head_diameter: field(ExpressionSlot::HoleHeadDiameter, "11"),
            head_depth: field(ExpressionSlot::HoleHeadDepth, "4"),
            head_angle: field(ExpressionSlot::HoleHeadAngle, "90"),
            refusal: None,
            dismissed: None,
        }));
        true
    }
}

#[cfg(test)]
#[path = "../../ferritecad-fixtures/tests/support/hole_model.rs"]
pub(super) mod hole_model;
#[cfg(test)]
#[allow(clippy::panic)]
mod tests;
