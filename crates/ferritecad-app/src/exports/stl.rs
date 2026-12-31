// SPDX-License-Identifier: MIT
//! STL-specific form and adapter over the existing export lifecycle.

use super::*;
use ferritecad_jobs::three_mf;
mod print;
use ferritecad_jobs::{
    BodySelection, STL_SOURCE_IS_DESTINATION, StlBody, StlExport, StlExportRequest,
    export_selected_stl,
};
use ferritecad_types::{CadError, ObjectId};
use ferritecad_ui::{StlBodyRow, StlExportForm};
pub(crate) use print::{finish_print, open_in_default_app, run_print};

/// Captured together, from the accepted scene/form, before the Save dialog.
#[derive(Debug, Clone)]
pub(crate) struct StlIntent {
    pub print: Option<PrintOptions>,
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

#[derive(Debug, Clone)]
pub(crate) struct PrintOptions {
    imports: Vec<ExportSource>,
    pub open_in_slicer: bool,
}

impl StlIntent {
    fn same_source(&self) -> &'static str {
        if self.print.is_some() {
            three_mf::SAME
        } else {
            STL_SOURCE_IS_DESTINATION
        }
    }
    fn sources(&self) -> Vec<ExportSource> {
        let mut sources: Vec<_> = self
            .bodies
            .iter()
            .map(|&object| ExportSource::Body { object })
            .collect();
        if let Some(print) = &self.print {
            sources.extend_from_slice(&print.imports);
        }
        sources
    }
}

pub(super) struct StlForm {
    preview: print::Preview,
    imports: Vec<ExportSource>,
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
        self.ask_stl_for(
            document,
            document,
            None,
            (bodies, None),
            Default::default(),
            input,
            ferritecad_ui::Language::English,
        )
    }

    /// As [`Self::ask_stl`], for a document whose model is read from `document` but
    /// which the user knows by `alias`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ask_stl_for(
        &mut self,
        document: &Path,
        alias: &Path,
        lease: Option<std::sync::Arc<ferritecad_jobs::Snapshot>>,
        (bodies, catalogue): (Vec<StlBody>, Option<&[ferritecad_scene::CatalogueEntry]>),
        units: ferritecad_document::SketchUnits,
        input: &mut ViewportInput,
        lang: ferritecad_ui::Language,
    ) -> bool {
        let three_mf = catalogue.is_some();
        let mut imports = Vec::new();
        let mut rows = Vec::new();
        for entry in catalogue.unwrap_or_default() {
            if let crate::SceneItem::Imported(reference) = &entry.item {
                let key = reference.definition_key();
                let label = entry
                    .name
                    .as_ref()
                    .map_or_else(|| key.to_owned(), |name| format!("{name} · {key}"));
                imports.push(ExportSource::Imported {
                    source: reference.source(),
                    definition_key: key.to_owned(),
                });
                rows.push((label, true));
            }
        }
        if bodies.is_empty() && !three_mf {
            return false;
        }
        super::leave_document(self, input);
        self.stl_form = Some(StlForm {
            preview: Default::default(),
            imports,
            document: document.to_path_buf(),
            alias: alias.to_path_buf(),
            lease,
            shown: StlExportForm {
                three_mf,
                open_in_slicer: false,
                imports: rows,
                count: String::new(),
                length_unit: units.length_unit(),
                angle_unit: units.angle_unit(),
                selected: if three_mf {
                    bodies.iter().map(|b| b.id).collect()
                } else if bodies.len() == 1 {
                    vec![bodies[0].id]
                } else {
                    Vec::new()
                },
                hovered: None,
                separate: !three_mf,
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
                            _ => format!(
                                "{} {}",
                                crate::language::phrases::object_prefix(lang, "Body"),
                                i + 1
                            ),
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
                error: (three_mf && bodies.is_empty() && catalogue.is_some_and(<[_]>::is_empty))
                    .then(|| {
                        crate::language::tr!(lang, "Add a solid or import a STEP model first.")
                            .into()
                    }),
            },
        });
        true
    }

    pub(crate) fn stl_intent(&mut self, lang: ferritecad_ui::Language) -> Option<StlIntent> {
        let form = self.stl_form.as_mut()?;
        let parsed: Result<_> = (|| {
            let bodies = &form.shown.selected;
            let imports: Vec<_> = form
                .imports
                .iter()
                .zip(&form.shown.imports)
                .filter(|(_, (_, selected))| *selected)
                .map(|(id, _)| id.clone())
                .collect();
            if (bodies.is_empty() && imports.is_empty())
                || bodies
                    .iter()
                    .any(|id| !form.shown.bodies.iter().any(|b| b.id == *id))
            {
                return Err(CadError::input(crate::language::tr!(
                    lang,
                    "Choose at least one body."
                )));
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
                print: form.shown.three_mf.then_some(PrintOptions {
                    imports,
                    open_in_slicer: form.shown.open_in_slicer,
                }),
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
        intent.same_source(),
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
        intent.same_source(),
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
                let bodies = exported.bodies.len();
                let files = exported.files.len();
                crate::language::Localized::from_phrase(move |lang| {
                    crate::language::phrases::stl_bodies_files(lang, bodies, files)
                })
            } else if let Some(name) = exported.body.name {
                crate::language::Localized::Raw(name)
            } else {
                crate::language::Localized::Static(crate::language::text!("Body"))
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
