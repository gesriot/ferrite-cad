// SPDX-License-Identifier: MIT
//! A versioned drilling profile. Only dimensions of the selected profile participate in Apply.
use crate::sketch_facts::Source;
use ferritecad_document::{
    DocumentVersion, EditChange, ExpressionSlot, FeatureAddition, Fit, Hole, HoleExtent, HoleHead,
    HoleTip, METRIC, MetricSize, ObjectPayload, ObjectRecord, Recess as Head, Screw,
};
use ferritecad_jobs::EditRequest;
use ferritecad_types::{CadError, ObjectId, Result};
use ferritecad_ui::ModelKey;
use std::path::{Path, PathBuf};

mod draw;

fn centres(object: &ObjectRecord) -> usize {
    match &object.payload {
        ObjectPayload::Sketch(sketch) => sketch.hole_points().count(),
        _ => 0,
    }
}

use crate::feature_field::{Field, targets};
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

#[derive(Clone, Copy, Debug, PartialEq)]
struct Profile {
    screw: Option<Screw>,
    blind: bool,
    drill: bool,
    head: Head,
    reversed: bool,
}

impl Profile {
    fn from_hole(hole: &Hole) -> Self {
        Self {
            screw: hole.screw,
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
struct Form {
    new_feature: ObjectId,
    path: PathBuf,
    version: DocumentVersion,
    saved: Option<(ObjectId, Profile)>,
    name: String,
    sketch: ObjectId,
    drawing: String,
    support: Option<ObjectId>,
    count: usize,
    bodies: Vec<(ObjectId, String)>,
    body: Option<ObjectId>,
    profile: Profile,
    initial: (Option<ObjectId>, Profile),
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
        if let Some(screw) = p.screw {
            screw.dimensions(p.head)?;
        }
        let Some((object, original)) = self.saved else {
            return Ok(vec![EditChange::AddFeature {
                object: self.new_feature,
                body: self
                    .body
                    .ok_or_else(|| CadError::input("Choose a body for the hole."))?,
                name: Some(self.name.clone()),
                feature: if let Some(screw) = p.screw {
                    FeatureAddition::ScrewHole {
                        sketch: self.sketch,
                        reversed: p.reversed,
                        extent: self.extent()?,
                        screw,
                        recess: p.head,
                    }
                } else {
                    FeatureAddition::Hole {
                        sketch: self.sketch,
                        diameter: self.diameter.expression()?,
                        reversed: p.reversed,
                        extent: self.extent()?,
                        head: self.head()?,
                    }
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
        if p.screw != original.screw || (p.screw.is_some() && p.head != original.head) {
            changes.push(EditChange::SetHoleScrew {
                object,
                screw: p.screw,
                recess: p.head,
            });
        }
        if p.screw.is_none() && p.head != original.head {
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
            (&self.diameter, p.screw.is_none()),
            (&self.depth, p.blind),
            (&self.tip_angle, p.blind && p.drill),
            (
                &self.head_diameter,
                p.screw.is_none() && p.head != Head::Simple,
            ),
            (
                &self.head_depth,
                p.screw.is_none() && p.head == Head::Counterbore,
            ),
            (
                &self.head_angle,
                p.screw.is_none() && p.head == Head::Countersink,
            ),
        ] {
            if applies && let Some(old) = &field.saved {
                let new = field.expression()?;
                if &new != old {
                    changes.push(crate::quantity::change(object, field.slot, old, new));
                }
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
    pub(crate) fn direction_only(&self) -> Option<crate::size_handles::Anchor> {
        let f = self.form.as_ref()?;
        (!f.profile.blind).then_some(crate::size_handles::Anchor::Axial(
            f.sketch,
            if f.profile.reversed { 1. } else { -1. },
        ))
    }

    pub(crate) fn size(&mut self, slot: usize) -> Option<crate::size_handles::Field<'_>> {
        use crate::size_handles::{Anchor, Field};
        let f = self.form.as_mut()?;
        match slot {
            0 => Some(Field::length(
                "Diameter",
                &mut f.diameter,
                Anchor::Diameter(f.sketch),
                &mut f.refusal,
            )),
            1 if f.profile.blind => Some(Field::length(
                "Depth",
                &mut f.depth,
                Anchor::Axial(f.sketch, if f.profile.reversed { 1. } else { -1. }),
                &mut f.refusal,
            )),
            _ => None,
        }
    }

    pub(crate) fn active(&self) -> bool {
        self.form.is_some()
    }
    pub(crate) fn has_input(&self) -> bool {
        self.form.as_ref().is_some_and(|f| {
            (f.body, f.profile) != f.initial
                || f.diameter.changed()
                || f.depth.changed()
                || f.tip_angle.changed()
                || f.head_diameter.changed()
                || f.head_depth.changed()
                || f.head_angle.changed()
        })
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

    pub(crate) fn begin_on(
        &mut self,
        path: &Path,
        source: &Source,
        sketch: ObjectId,
        body: ObjectId,
    ) -> bool {
        if !targets(source).any(|id| id == body) || !self.begin(path, source, sketch) {
            return false;
        }
        let form = self.form.as_mut().expect("opened hole");
        form.body = Some(body);
        form.initial.0 = Some(body);
        true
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
        let label = |id| source.object_name(id).to_owned();
        let (name, bodies, body, profile) = if let Some((row, profile)) = edit {
            let bodies = row
                .1
                .into_iter()
                .map(|id| (id, source.object_name(id).to_owned()))
                .collect();
            (label(row.0), bodies, row.1, profile)
        } else {
            let bodies: Vec<_> = targets(source)
                .map(|id| (id, source.object_name(id).to_owned()))
                .collect();
            let body = source
                .face_body(sketch)
                .filter(|id| bodies.iter().any(|b| b.0 == *id))
                .or_else(|| (bodies.len() == 1).then(|| bodies[0].0));
            (
                crate::object_names::next(&source.objects, "Hole"),
                bodies,
                body,
                Profile {
                    screw: None,
                    blind: false,
                    drill: false,
                    head: Head::Simple,
                    reversed: false,
                },
            )
        };
        let saved = edit.map(|(row, p)| (row.0, p));
        let inputs = source.inputs();
        let field = |slot, default| Field::new(&inputs, source, saved.map(|s| s.0), slot, default);
        self.form = Some(Box::new(Form {
            new_feature: ObjectId::new(),
            path: path.into(),
            version: source.version,
            saved,
            name,
            sketch,
            drawing: label(sketch),
            support: source.face_body(sketch),
            count: centres(drawing),
            bodies,
            body,
            profile,
            initial: (body, profile),
            diameter: field(ExpressionSlot::HoleDiameter, 6.),
            depth: field(ExpressionSlot::HoleDepth, 8.),
            tip_angle: field(ExpressionSlot::HoleTipAngle, 118.),
            head_diameter: field(ExpressionSlot::HoleHeadDiameter, 11.),
            head_depth: field(ExpressionSlot::HoleHeadDepth, 4.),
            head_angle: field(ExpressionSlot::HoleHeadAngle, 90.),
            refusal: None,
            dismissed: None,
        }));
        true
    }
}

#[cfg(test)]
#[path = "../../ferritecad-occt/tests/support/direct.rs"]
pub(super) mod direct;
#[cfg(test)]
pub(super) use direct::stock as hole_model;
#[cfg(test)]
#[allow(clippy::panic)]
mod tests;
