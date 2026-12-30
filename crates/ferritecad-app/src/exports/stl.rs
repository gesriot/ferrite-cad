// SPDX-License-Identifier: MIT
//! STL-specific form and adapter over the existing export lifecycle.

use super::*;
use ferritecad_jobs::{
    BodySelection, STL_SOURCE_IS_DESTINATION, StlBody, StlExport, StlExportRequest,
    export_selected_stl,
};
use ferritecad_types::{CadError, ObjectId};
use ferritecad_ui::{StlBodyRow, StlExportForm};

/// Captured together, from the accepted scene/form, before the Save dialog.
#[derive(Debug, Clone)]
pub(crate) struct StlIntent {
    /// What is read: the file the accepted model lives in.
    pub document: PathBuf,
    /// What the user calls the document: the dialog's suggested name and folder, and
    /// the file an export must never be written over. The same as `document`
    /// unless an open document session keeps the model in a private file.
    pub alias: PathBuf,
    pub bodies: Vec<ObjectId>,
    pub separate: bool,
    pub params: TessellationParams,
    /// Keeps the working copy `document` names alive for as long as this intent, or
    /// any worker started from a clone of it, exists.
    pub lease: Option<std::sync::Arc<ferritecad_jobs::Snapshot>>,
}

pub(super) struct StlForm {
    document: PathBuf,
    alias: PathBuf,
    lease: Option<std::sync::Arc<ferritecad_jobs::Snapshot>>,
    shown: StlExportForm,
}

impl Exports {
    pub(crate) fn hovered_body(&self) -> Option<ObjectId> {
        self.stl_form.as_ref()?.shown.hovered
    }

    pub(crate) fn configuring_stl(&self) -> bool {
        self.stl_form.is_some()
    }

    pub(crate) fn pending_stl(&self) -> Option<&StlIntent> {
        self.pending_stl.as_ref()
    }

    pub(crate) fn presentation(&mut self) -> (&ExportStatus, Option<&mut StlExportForm>) {
        (
            &self.status,
            self.stl_form.as_mut().map(|form| &mut form.shown),
        )
    }

    #[cfg(test)]
    pub(crate) fn ask_stl(
        &mut self,
        document: &Path,
        bodies: Vec<StlBody>,
        input: &mut ViewportInput,
    ) -> bool {
        self.ask_stl_for(document, document, None, bodies, Default::default(), input)
    }

    /// As [`Self::ask_stl`], for a document whose model is read from `document` but
    /// which the user knows by `alias`.
    pub(crate) fn ask_stl_for(
        &mut self,
        document: &Path,
        alias: &Path,
        lease: Option<std::sync::Arc<ferritecad_jobs::Snapshot>>,
        bodies: Vec<StlBody>,
        units: ferritecad_document::SketchUnits,
        input: &mut ViewportInput,
    ) -> bool {
        if bodies.is_empty() {
            return false;
        }
        super::leave_document(self, input);
        self.stl_form = Some(StlForm {
            document: document.to_path_buf(),
            alias: alias.to_path_buf(),
            lease,
            shown: StlExportForm {
                length_unit: units.length_unit(),
                angle_unit: units.angle_unit(),
                selected: if bodies.len() == 1 {
                    vec![bodies[0].id]
                } else {
                    Vec::new()
                },
                hovered: None,
                separate: true,
                bodies: bodies
                    .iter()
                    .enumerate()
                    .map(|(i, body)| {
                        let label = match &body.name {
                            Some(name) if !name.is_empty() && name.parse::<ObjectId>().is_err() => {
                                if bodies.iter().filter(|b| b.name == body.name).count() > 1 {
                                    format!("{name} · {}", i + 1)
                                } else {
                                    name.clone()
                                }
                            }
                            _ => format!("Body {}", i + 1),
                        };
                        StlBodyRow { id: body.id, label }
                    })
                    .collect(),
                linear_mm: crate::quantity::shown(
                    TessellationParams::DEFAULT_LINEAR,
                    units.length_unit(),
                ),
                angular_rad: crate::quantity::shown(
                    TessellationParams::DEFAULT_ANGULAR,
                    units.angle_unit(),
                ),
                error: None,
            },
        });
        true
    }

    pub(crate) fn stl_intent(&mut self) -> Option<StlIntent> {
        let form = self.stl_form.as_mut()?;
        let parsed: Result<_> = (|| {
            let bodies = &form.shown.selected;
            if bodies.is_empty()
                || bodies
                    .iter()
                    .any(|id| !form.shown.bodies.iter().any(|b| b.id == *id))
            {
                return Err(CadError::input("Choose at least one body."));
            }
            let read = |s: &str, u, default| {
                if crate::quantity::shown(default, u) == s {
                    Ok(default)
                } else {
                    crate::quantity::number(s, u)
                }
            };
            let linear = read(
                &form.shown.linear_mm,
                form.shown.length_unit,
                TessellationParams::DEFAULT_LINEAR,
            )?;
            let angular = read(
                &form.shown.angular_rad,
                form.shown.angle_unit,
                TessellationParams::DEFAULT_ANGULAR,
            )?;
            Ok(StlIntent {
                document: form.document.clone(),
                alias: form.alias.clone(),
                bodies: bodies.clone(),
                separate: bodies.len() > 1 && form.shown.separate,
                params: TessellationParams::new(linear, angular, false)?,
                lease: form.lease.clone(),
            })
        })();
        match parsed {
            Ok(intent) => {
                form.shown.error = None;
                Some(intent)
            }
            Err(error) => {
                form.shown.error = Some(error.to_string());
                None
            }
        }
    }
}

pub(crate) fn begin_stl_export(
    exports: &mut Exports,
    input: &mut ViewportInput,
    intent: &StlIntent,
    chosen: Option<PathBuf>,
    spawn: impl FnOnce(&Path, bool, ExportGeneration, &CancelToken) -> JoinHandle<()>,
) -> Option<ExportGeneration> {
    if let (Some(lease), Some(destination)) = (&intent.lease, &chosen)
        && super::inside_working_copy(lease, destination)
    {
        super::refuse_working_folder(exports, input, destination);
        return None;
    }
    if intent.separate {
        let folder = chosen?;
        let generation = exports.start(&folder, false, spawn);
        input.request_redraw();
        return Some(generation);
    }
    let was_chosen = chosen.is_some();
    let started = begin_export_for(
        exports,
        input,
        Some(&intent.alias),
        chosen,
        STL_SOURCE_IS_DESTINATION,
        spawn,
    );
    if was_chosen && exports.pending.is_some() {
        exports.pending_stl = Some(intent.clone());
    }
    started
}

pub(crate) fn confirm_stl_export(
    exports: &mut Exports,
    input: &mut ViewportInput,
    choice: ReplaceChoice,
    spawn: impl FnOnce(&Path, bool, ExportGeneration, &CancelToken) -> JoinHandle<()>,
) -> Option<ExportGeneration> {
    let intent = exports.pending_stl.clone()?;
    confirm_export_for(
        exports,
        input,
        Some(&intent.alias),
        choice,
        STL_SOURCE_IS_DESTINATION,
        spawn,
    )
}

pub(crate) fn finish_stl_export(
    exports: &mut Exports,
    input: &mut ViewportInput,
    generation: ExportGeneration,
    result: Result<StlExport>,
) -> bool {
    finish_outcome(
        exports,
        input,
        generation,
        result.map(|exported| ExportStatus::WroteStl {
            complete: exported.complete,
            destination: display(&exported.destination),
            body: if exported.bodies.len() > 1 {
                format!(
                    "{} bodies · {} files",
                    exported.bodies.len(),
                    exported.files.len()
                )
            } else {
                exported.body.name.unwrap_or_else(|| "Body".into())
            },
            triangles: exported.triangles,
            bytes: exported.bytes,
        }),
    )
}

pub(crate) fn run_stl_export(
    intent: &StlIntent,
    destination: &Path,
    replace: bool,
    context: &OperationContext,
) -> Result<StlExport> {
    let (first, rest) = intent
        .bodies
        .split_first()
        .ok_or_else(|| CadError::input("Choose at least one body."))?;
    let additional: Vec<_> = rest.iter().copied().map(BodySelection::Id).collect();
    export_selected_stl(
        StlExportRequest {
            document: &intent.document,
            destination,
            body: BodySelection::Id(*first),
            params: intent.params,
            existing: existing(replace),
        },
        &additional,
        intent.separate,
        OcctKernel::new,
        context,
    )
}

#[cfg(test)]
mod tests;
