// SPDX-License-Identifier: MIT
//! Preserve the stored diagnostic and its witnesses independently.
use ferritecad_document::{Sketch, SketchLabels, SketchUnits};
use ferritecad_types::{CadError, StableEntityId};
use std::{error::Error, fmt};

#[derive(Debug)]
pub struct ProfileIssue {
    pub curves: Vec<StableEntityId>,
    reason: String,
}

impl ProfileIssue {
    pub(crate) fn error(
        diagnostic: String,
        curves: Vec<StableEntityId>,
        reason: impl Into<String>,
    ) -> CadError {
        CadError::input_because(
            diagnostic,
            Self {
                curves,
                reason: reason.into(),
            },
        )
    }

    pub fn of(error: &CadError) -> Option<&Self> {
        error.source()?.downcast_ref()
    }

    pub fn message(&self, sketch: &Sketch, units: SketchUnits) -> String {
        let labels = SketchLabels::new(sketch, units);
        let mut names: Vec<_> = self.curves.iter().map(|id| labels.curve(*id)).collect();
        names.sort();
        format!("{} {}", names.join(" and "), self.reason)
    }
}

impl fmt::Display for ProfileIssue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.reason)
    }
}
impl Error for ProfileIssue {}
