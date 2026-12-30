// SPDX-License-Identifier: MIT
pub(crate) use refusal::contains_identifier;
mod refusal;
use ferritecad_types::{CadError, ObjectId};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

/// Outcome of evaluating one plan object.
#[derive(Debug)]
pub enum RebuildStatus {
    Built,
    Suppressed,
    Failed { error: CadError },
    Skipped { cause: ObjectId },
}

impl RebuildStatus {
    pub fn root_failure(&self, id: ObjectId) -> Option<ObjectId> {
        match self {
            Self::Built | Self::Suppressed => None,
            Self::Failed { .. } => Some(id),
            Self::Skipped { cause } => Some(*cause),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FailedFeature {
    pub id: ObjectId,
    pub kind: String,
    pub message: String,
    /// Quantities of the original failure, independent of the v1 JSON text.
    #[serde(skip)]
    pub reason: Option<ferritecad_types::Refusal>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkippedFeature {
    pub id: ObjectId,
    pub cause: ObjectId,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DegradedBody {
    pub id: ObjectId,
    pub rolled_back_to: Option<ObjectId>,
    pub cause: ObjectId,
}
/// Portable rebuild facts, without session-owned handles.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct RebuildReport {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub suppressed: Vec<ObjectId>,
    pub failed: Vec<FailedFeature>,
    pub skipped: Vec<SkippedFeature>,
    pub degraded_bodies: Vec<DegradedBody>,
}
impl RebuildReport {
    pub fn all_built(&self) -> bool {
        self.failed.is_empty() && self.skipped.is_empty()
    }
    pub fn unbuilt(&self) -> BTreeSet<ObjectId> {
        self.failed
            .iter()
            .map(|f| f.id)
            .chain(self.skipped.iter().map(|s| s.id))
            .collect()
    }
}

/// Carries the complete refusal and retains the original evaluation errors.
#[derive(Debug)]
pub struct RebuildRefusal {
    presentation: Option<refusal::Presentation>,
    pub report: RebuildReport,
    pub errors: BTreeMap<ObjectId, CadError>,
}
impl std::fmt::Display for RebuildRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // A solver diagnosis already names the sketch and each operand. The report
        // retains the IDs of all downstream features for inspection.
        if self.only_sketch_diagnoses() {
            for failure in &self.report.failed {
                writeln!(f, "{}", failure.message)?;
            }
            if !self.report.skipped.is_empty() {
                writeln!(
                    f,
                    "Dependent features skipped: {}",
                    self.report.skipped.len()
                )?;
            }
            return Ok(());
        }
        for failure in &self.report.failed {
            writeln!(f, "{}: {}", failure.id, failure.message)?;
        }
        for skipped in &self.report.skipped {
            let reason = self
                .report
                .failed
                .iter()
                .find(|failure| failure.id == skipped.cause);
            writeln!(
                f,
                "{}: not built: depends on {}{}",
                skipped.id,
                skipped.cause,
                reason
                    .map(|r| format!(": {}", r.message))
                    .unwrap_or_default()
            )?;
        }
        Ok(())
    }
}
impl std::error::Error for RebuildRefusal {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        self.errors
            .values()
            .next()
            .map(|e| e as &dyn std::error::Error)
    }
}
impl RebuildRefusal {
    pub fn only_sketch_diagnoses(&self) -> bool {
        !self.report.failed.is_empty()
            && self.report.failed.iter().all(|failure| {
                self.errors.get(&failure.id).is_some_and(|error| {
                    crate::SketchConflict::of(error).is_some()
                        || std::error::Error::source(error)
                            .is_some_and(|cause| cause.is::<crate::solve::SketchDiagnosis>())
                })
            })
    }
    pub fn from_error(error: &CadError) -> Option<&Self> {
        let mut source = std::error::Error::source(error);
        while let Some(cause) = source {
            if let Some(report) = cause.downcast_ref::<Self>() {
                return Some(report);
            }
            source = cause.source();
        }
        None
    }
}
