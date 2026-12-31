// SPDX-License-Identifier: MIT
//! Presentation of a rejected candidate. Never infer acceptance from diagnostic text.
use super::{FailedFeature, RebuildRefusal, RebuildReport};
use ferritecad_document::{
    Document, EndCondition, ObjectLabels, ObjectPayload as Payload, ObjectRecord, PatternTransform,
    RevolveExtent, SketchUnits,
};
use ferritecad_types::{CadError, ObjectId};

#[derive(Debug)]
pub(super) struct Presentation {
    objects: Vec<ObjectRecord>,
    labels: ObjectLabels,
    units: SketchUnits,
    size: Option<String>,
}

impl RebuildRefusal {
    pub(crate) fn new(
        document: &Document,
        report: RebuildReport,
        presentation: Option<(Vec<ObjectRecord>, ObjectLabels)>,
        errors: std::collections::BTreeMap<ObjectId, CadError>,
    ) -> Self {
        // A rejected candidate never reaches the reader. Capture its names and units
        // here, before the copy is discarded. A read failure cannot replace the error.
        Self {
            report,
            errors,
            presentation: presentation.map(|(objects, labels)| Presentation {
                objects,
                labels,
                units: document.meta().into(),
                size: document.sizes().ok().flatten().map(|t| t.active),
            }),
        }
    }

    fn describe(&self, window: bool, diagnostic: bool) -> Option<String> {
        let Presentation {
            objects,
            labels,
            units,
            size,
        } = self.presentation.as_ref()?;
        // Only direct edits had topology labels in the original JSON envelope.
        let labels = if diagnostic
            && !self
                .report
                .failed
                .iter()
                .any(|f| direct_edit(objects, f.id))
        {
            ObjectLabels::diagnostic_rows(
                objects
                    .iter()
                    .map(|o| (o.id, o.name.as_deref(), &o.payload)),
            )
        } else {
            labels.clone()
        };
        let message = Candidate {
            objects,
            labels,
            units: *units,
            window,
        }
        .message(&self.report);
        Some(match size {
            Some(name) => format!("Size ‘{name}’: {message}"),
            None => message,
        })
    }

    pub fn window(error: &CadError, units: SketchUnits) -> String {
        Self::from_error(error)
            .and_then(|r| r.describe(true, false))
            .unwrap_or_else(|| units.error(error))
    }

    /// Text for a person. Display and the source chain keep the original diagnostics.
    pub fn message(error: &CadError) -> String {
        Self::from_error(error)
            .and_then(|r| r.describe(false, false))
            .unwrap_or_else(|| error.to_string())
    }

    /// Stable response for clients that compare the JSON error envelope.
    pub fn diagnostic(error: &CadError) -> String {
        Self::from_error(error)
            .and_then(|r| r.describe(false, true))
            .unwrap_or_else(|| error.to_string())
    }

    /// Show original diagnostics once and link each skipped object to its root.
    pub fn details(error: &CadError) -> Option<String> {
        let report = &Self::from_error(error)?.report;
        let failed = report
            .failed
            .iter()
            .map(|f| format!("{}: {}", f.id, f.message));
        let skipped = report
            .skipped
            .iter()
            .map(|s| format!("{}: depends on {}", s.id, s.cause));
        Some(failed.chain(skipped).collect::<Vec<_>>().join("\n"))
    }
}

impl RebuildReport {
    /// Describe a failed rebuild using the candidate's names and display units.
    /// The text report and the edit clients use this same projection.
    pub fn summary(&self, objects: &[ObjectRecord], units: SketchUnits) -> String {
        self.summary_with_labels(objects, units, ObjectLabels::new(objects))
    }

    pub fn summary_with_labels(
        &self,
        objects: &[ObjectRecord],
        units: SketchUnits,
        labels: ObjectLabels,
    ) -> String {
        Candidate {
            window: false,
            objects,
            units,
            labels,
        }
        .message(self)
    }
}

pub(crate) fn contains_identifier(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_hexdigit() && c != '-')
        .any(|word| word.parse::<ObjectId>().is_ok() || word.len() == 64)
}

fn direct_edit(objects: &[ObjectRecord], id: ObjectId) -> bool {
    objects
        .iter()
        .any(|o| o.id == id && matches!(o.payload, Payload::DeleteFaces(_) | Payload::MoveFaces(_)))
}

impl FailedFeature {
    fn in_document(
        &self,
        objects: &[ObjectRecord],
        labels: &ObjectLabels,
        units: SketchUnits,
    ) -> Option<String> {
        let reason = self.reason.as_ref()?;
        let reason = reason.report().unwrap_or(reason);
        let inputs = objects
            .iter()
            .find(|o| o.id == self.id)?
            .payload
            .model_inputs();
        Some(reason.with_labels(
            units.length_unit(),
            units.angle_unit(),
            |id| Some(labels.get(id).to_owned()),
            |id| {
                inputs
                    .iter()
                    .find(|(_, r)| r.id == id)
                    .map(|(_, r)| labels.reference(*r))
            },
        ))
    }

    /// Keep concise diagnostics verbatim unless a reference needs translating.
    pub fn display_reason(
        &self,
        objects: &[ObjectRecord],
        labels: &ObjectLabels,
        units: SketchUnits,
    ) -> String {
        if let Some(o) = objects.iter().find(|o| o.id == self.id) {
            let missing = labels.missing_inputs(&o.payload);
            if !missing.is_empty() {
                return missing.join(", ");
            }
        }
        if let Some(note) = labels.failure(self.id) {
            return note.to_owned();
        }
        if let Some(reason) = self.in_document(objects, labels, units) {
            return reason;
        }
        if contains_identifier(&self.message) || direct_edit(objects, self.id) {
            return Candidate {
                window: true,
                objects,
                units,
                labels: labels.clone(),
            }
            .failure(self);
        }
        self.message.clone()
    }
}

struct Candidate<'a> {
    window: bool,
    labels: ObjectLabels,
    objects: &'a [ObjectRecord],
    units: SketchUnits,
}

impl Candidate<'_> {
    fn name(&self, id: ObjectId) -> String {
        self.labels.get(id).to_owned()
    }

    fn message(&self, report: &RebuildReport) -> String {
        let mut lines = report
            .failed
            .iter()
            .map(|f| self.failure(f))
            .collect::<Vec<_>>();
        // A failed tip already explains why its owning Body rolls back.
        // Keep the full graph in Details, and still report any other dependents.
        if let [failure] = report.failed.as_slice()
            && self.objects.iter().any(|o| {
                o.id == failure.id
                    && matches!(
                        o.payload,
                        Payload::StepBody(_)
                            | Payload::MoveFaces(_)
                            | Payload::DeleteFaces(_)
                            | Payload::MoveBody(_)
                            | Payload::CopyBody(_)
                            | Payload::SplitBody(_)
                    )
            })
            && report.skipped.iter().all(|s| {
                self.objects.iter().any(|o| {
                    o.id == s.id
                        && matches!(&o.payload, Payload::Body(b)
                        if b.shown_feature() == Some(failure.id))
                })
            })
        {
            return lines.remove(0);
        }
        if !report.skipped.is_empty() {
            let skipped = report
                .skipped
                .iter()
                .map(|s| self.name(s.id))
                .collect::<Vec<_>>();
            if lines.is_empty() {
                let cause = self.name(report.skipped[0].cause);
                lines.push(format!("{} needs {cause}, which is not built.", skipped[0]));
                if skipped.len() == 1 {
                    return lines.remove(0);
                }
            }
            let start = usize::from(report.failed.is_empty());
            lines.push(format!("Also not built: {}.", skipped[start..].join(", ")));
        }
        lines.join("\n")
    }

    fn failure(&self, f: &FailedFeature) -> String {
        let Some(o) = self.objects.iter().find(|o| o.id == f.id) else {
            if f.message.starts_with("Mate ")
                || f.message.starts_with("Assembly ")
                || f.message.starts_with("Component ")
                || f.message.starts_with("Closed mate loop")
                || f.message.starts_with("Grounded instances")
            {
                return f.message.clone();
            }
            return "An operation could not be built. See Details.".into();
        };
        if matches!(o.payload, Payload::StepBody(_)) && f.message.starts_with("STEP part ‘") {
            return f.message.clone();
        }
        if matches!(o.payload, Payload::Sketch(_)) && f.kind == "constraint" {
            return f.message.clone();
        }
        let mut name = self.name(f.id);
        let operation = o.payload.display_kind();
        if !name.starts_with(operation) {
            name = format!("{operation} ‘{name}’");
        }
        let value = if f.message.contains("depends on parameter") {
            String::new()
        } else {
            self.settings(&o.payload)
        };
        let missing = self.labels.missing_inputs(&o.payload);
        let why = if let Some(note) = self.labels.failure(o.id) {
            note.trim_end_matches('.').to_owned()
        } else if (self.window || f.reason.as_ref().is_some_and(|r| r.report().is_some()))
            && missing.is_empty()
            && let Some(reason) = f.in_document(self.objects, &self.labels, self.units)
        {
            reason
        } else if missing.is_empty() {
            self.reason(o, &f.message)
        } else {
            format!("{} – pick a replacement", missing.join(", "))
        };
        format!("{name}{value}: {why}.")
    }

    fn settings(&self, payload: &Payload) -> String {
        let length = |v: &ferritecad_document::Expression| self.units.length(v.value());
        let angle = |v: &ferritecad_document::Expression| self.units.angle(v.value());
        let value = match payload {
            Payload::Fillet(f) => match &f.variable {
                None => format!("radius {}", length(&f.radius_mm)),
                Some(v) => format!(
                    "radii {} to {}",
                    length(&f.radius_mm),
                    length(&v.end_radius_mm)
                ),
            },
            Payload::Chamfer(c) => format!("distance {}", length(&c.distance_mm)),
            Payload::Shell(s) => format!("wall {}", length(&s.thickness_mm)),
            Payload::Thread(t) => t.spec.to_string(),
            Payload::MoveFaces(m) => format!("offset {}", length(&m.distance_mm)),
            Payload::Draft(d) => angle(&d.angle),
            Payload::Hole(h) => format!("diameter {}", length(&h.diameter)),
            Payload::Loft(l) => format!("{} sections", l.profiles.len()),
            Payload::Helix(h) => {
                let n = h.turns.value();
                let unit = if n == 1. { "turn" } else { "turns" };
                format!("pitch {}, {n} {unit}", length(&h.pitch))
            }
            Payload::Extrude(e) => match &e.end_condition {
                EndCondition::Blind { distance } | EndCondition::Symmetric { distance } => {
                    length(distance)
                }
                EndCondition::ThroughAll => "through all".into(),
                EndCondition::UpToNext => "up to next".into(),
                EndCondition::UpToFace { offset_mm, .. } => format!("offset {}", length(offset_mm)),
                EndCondition::UpToVertex { .. } => "up to vertex".into(),
                _ => return String::new(),
            },
            Payload::Revolve(r) => match &r.extent {
                RevolveExtent::FullTurn => "full turn".into(),
                RevolveExtent::Partial { angle: v } | RevolveExtent::ByAngle { angle: v } => {
                    angle(v)
                }
                _ => return String::new(),
            },
            Payload::Pattern(p) => match &p.transform {
                PatternTransform::Linear {
                    count, spacing_mm, ..
                } => format!(
                    "{} instances, spacing {}",
                    count.value(),
                    length(spacing_mm)
                ),
                PatternTransform::Circular {
                    count, angle: v, ..
                } => format!("{} instances, {}", count.value(), angle(v)),
                PatternTransform::AlongCurve(c) => {
                    format!("along curve, offset {}", length(&c.offset_mm))
                }
                PatternTransform::Mirror { .. } => "mirror".into(),
            },
            _ => return String::new(),
        };
        format!(" ({value})")
    }

    fn reason(&self, o: &ObjectRecord, m: &str) -> String {
        if let Payload::DeleteFaces(edit) = &o.payload
            && m.starts_with("geometry kernel failure: ")
        {
            let names = edit
                .faces
                .iter()
                .map(|r| self.labels.reference(*r))
                .collect::<Vec<_>>()
                .join(", ");
            return format!("cannot close the gap left by {names}");
        }
        if m.ends_with("result is empty and contains no solid") {
            return "the result would contain no solid".into();
        }
        if m.contains("gives no profile") || m.contains("has multiple regions") {
            let why = if m.contains("has multiple regions") {
                "each region needs its own sketch"
            } else if m.ends_with("a line segment needs two distinct endpoints") {
                "a line segment needs two distinct endpoints"
            } else if m.contains("does not close") {
                "the profile is open"
            } else if m.contains("intersect or touch") {
                "the profile curves intersect or touch"
            } else if m.contains("no main Line") {
                "there is no main line, arc, circle or spline"
            } else {
                "the drawing gives no usable profile"
            };
            for input in self.objects {
                let id = input.id;
                if matches!(input.payload, Payload::Sketch(_)) && m.contains(&id.to_string()) {
                    return format!("in {}, {why}", self.name(id));
                }
            }
            return why.into();
        }
        if m.ends_with("is not built")
            || m.ends_with("has no solid result")
            || m.contains("consumes an unavailable result")
        {
            for input in self.objects {
                let id = input.id;
                if id != o.id && m.contains(&id.to_string()) {
                    return format!("the required input {} is not built", self.name(id));
                }
            }
        }
        if m.ends_with("removed no material") || m.contains("the tool removed no material") {
            return "the cut removes no material".into();
        }
        if let Some((_, cause)) = m.split_once("depends on parameter ") {
            return format!("depends on parameter {cause}");
        }
        if m.contains("region curve") && m.contains("construction geometry") {
            return "a selected boundary is missing or marked as construction geometry".into();
        }
        if m.ends_with("edge deleted from the consumed result") {
            return "the selected edge was deleted from the earlier result".into();
        }
        if m.contains("unknown name:") {
            return "the saved selection is missing – select it again on the earlier result".into();
        }
        if m.contains("reference") && m.contains("matches") {
            return "the saved selection does not match the required geometry".into();
        }
        if let Payload::Pattern(_) = &o.payload
            && m.ends_with("in the result")
            && let Some((_, instances)) = m.rsplit_once(": ")
            && instances.starts_with("instance")
        {
            return instances.to_owned();
        }
        let why = match &o.payload {
            Payload::Fillet(_) if m.contains("could not round the selected edges at radius") => {
                "the selected edges could not be rounded – try a smaller radius"
            }
            Payload::Chamfer(_)
                if m.contains("could not chamfer the selected edges at distance") =>
            {
                "the selected edges could not be chamfered – try a smaller distance"
            }
            Payload::Shell(_) if m.contains("did not reduce the volume") => {
                "hollowing did not reduce the volume – try a thinner wall"
            }
            Payload::Shell(_) if m.ends_with("could not build the inward wall") => {
                "the inward offset could not be built"
            }
            Payload::Shell(_) if m.ends_with("could not build the outward wall") => {
                "the outward offset could not be built"
            }
            Payload::Shell(_) if m.contains("cavity") => {
                "the offset does not enclose a valid cavity"
            }
            Payload::Hole(_) if m.ends_with("leaves no face in the result") => {
                "a drill point produced no hole face – check its position and drilling direction"
            }
            Payload::Draft(_) if m.contains("invalid solid") || m.contains("not a valid solid") => {
                "this angle does not produce a valid solid"
            }
            Payload::Draft(_) if m.contains("could not recompute a face") => {
                "a face could not be rebuilt at this angle"
            }
            Payload::Draft(_) if m.contains("could not recompute an edge") => {
                "an edge could not be rebuilt at this angle"
            }
            Payload::Loft(_) if m.ends_with("solid volume must be finite and positive") => {
                "the sections do not enclose a solid of positive volume"
            }
            Payload::Loft(_) if m.contains("lie in the same plane") => {
                "two adjacent sections lie in the same plane"
            }
            Payload::Helix(_) if m.ends_with("could not build the helical path") => {
                "the helical path could not be built"
            }
            Payload::Helix(_) if m.contains("span less than one pitch") => {
                "the section spans at least one pitch along the axis – try a larger pitch"
            }
            Payload::Helix(_) if m.contains("touches or crosses the axis") => {
                "the profile touches or crosses the axis – move it entirely to one side"
            }
            Payload::Revolve(_) if m.contains("may cross the axis") => {
                "the revolution failed – check whether the profile crosses the axis"
            }
            _ => return self.fallback(o, m),
        };
        why.into()
    }

    fn fallback(&self, o: &ObjectRecord, m: &str) -> String {
        let mut reason = m;
        for prefix in [
            "invalid input: ",
            "splitting a body: ",
            "unresolved topology reference: ",
            "geometry kernel failure: ",
            "rounding the selected edges: ",
        ] {
            reason = reason.strip_prefix(prefix).unwrap_or(reason);
        }
        let prefix = format!("{} {} ", o.payload.display_kind(), o.id);
        reason = reason.strip_prefix(&prefix).unwrap_or(reason);
        // Unknown bridge diagnostics and persistent identifiers belong in Details.
        if reason.contains("Open CASCADE")
            || reason.contains("kernel")
            || reason.contains('\n')
            || contains_identifier(reason)
        {
            return "the requested geometry could not be built".into();
        }
        reason.trim_end_matches('.').to_owned()
    }
}
