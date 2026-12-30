// SPDX-License-Identifier: MIT
//! Each row starts at the same accepted revision. No live session is moved.
use crate::{
    BodySelection, EditRequest, Existing, Temporary, drawing, edit_copy, publish, three_mf,
};
use ferritecad_document::{Document, DocumentVersion, SizeTable};
use ferritecad_kernel::{GeometryKernel, Measurement, OperationContext, ProgressSink};
use ferritecad_types::{CadError, Result, Vec3};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

const KEEP: Existing<'static> = Existing::Keep {
    advice: "choose an empty folder",
};

#[derive(Clone, Debug)]
pub struct SizeCheck {
    pub name: String,
    pub result: std::result::Result<SizeFacts, String>,
}

#[derive(Clone, Debug)]
pub struct SizeFacts {
    pub volume_mm3: f64,
    pub bounds_mm: [[f64; 2]; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Stl,
    ThreeMf,
    Step,
    Pdf,
}

impl Format {
    fn extension(self) -> &'static str {
        match self {
            Self::Stl => "stl",
            Self::ThreeMf => "3mf",
            Self::Step => "step",
            Self::Pdf => "pdf",
        }
    }
}

struct Batch<'a> {
    path: &'a Path,
    expected: DocumentVersion,
    table: SizeTable,
}
impl<'a> Batch<'a> {
    fn read(path: &'a Path) -> Result<Self> {
        let doc = Document::open_read_only(path)?;
        Ok(Self {
            path,
            expected: DocumentVersion {
                document_id: doc.meta().document_id,
                content: doc.content_version()?,
            },
            table: doc
                .sizes()?
                .ok_or_else(|| CadError::input("Create a size table first."))?,
        })
    }

    fn build(
        &self,
        name: &str,
        kernel: &mut impl GeometryKernel,
        context: &OperationContext,
    ) -> Result<Temporary> {
        let file = Temporary::beside(&std::env::temp_dir().join("size.fcad"))?;
        let edit = edit_copy(
            &EditRequest {
                source: self.path.into(),
                expected: self.expected,
                changes: vec![self.table.selected(name)?],
                destination: file.path().into(),
            },
            kernel,
            context,
        )?;
        if !edit.rebuild.all_built() {
            let doc = Document::open_read_only(file.path())?;
            return Err(CadError::input(
                edit.rebuild.summary(&doc.objects()?, doc.meta().into()),
            ));
        }
        Ok(file)
    }
}

fn measure(
    path: &Path,
    kernel: &mut impl GeometryKernel,
    context: &OperationContext,
) -> Result<SizeFacts> {
    let doc = Document::open_read_only(path)?;
    let bodies = crate::stl_bodies(&doc)?;
    let built = ferritecad_eval::rebuild_cold(&doc, kernel, context)?;
    let result = (|| {
        let mut volume_mm3 = 0.;
        let mut bounds_mm = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
        for body in bodies {
            context.check_cancelled()?;
            let Some(shape) = built.shape(body.id) else {
                continue;
            };
            let Measurement::Body { volume, .. } = kernel.measure(shape, None)? else {
                return Err(CadError::input("Expected a solid body."));
            };
            volume_mm3 += volume;
            for (bounds, axis) in bounds_mm.iter_mut().zip([Vec3::X, Vec3::Y, Vec3::Z]) {
                let [lo, hi] = kernel.projected_bounds(shape, axis)?;
                bounds[0] = bounds[0].min(lo);
                bounds[1] = bounds[1].max(hi);
            }
        }
        if !bounds_mm[0][0].is_finite() {
            return Err(CadError::input("No solid bodies in this size."));
        }
        Ok(SizeFacts {
            volume_mm3,
            bounds_mm,
        })
    })();
    built.release_all(kernel);
    result
}

pub fn check(
    path: &Path,
    kernel: &mut impl GeometryKernel,
    context: &OperationContext,
) -> Result<Vec<SizeCheck>> {
    let batch = Batch::read(path)?;
    let quiet = context.clone().with_progress(ProgressSink::default());
    let mut checks = vec![];
    for row in &batch.table.rows {
        context.check_cancelled()?;
        let result = batch
            .build(&row.name, kernel, &quiet)
            .and_then(|file| measure(file.path(), kernel, &quiet))
            .map_err(|e| e.to_string());
        context.check_cancelled()?;
        checks.push(SizeCheck {
            name: row.name.clone(),
            result,
        });
        context
            .progress()
            .report(checks.len() as f64 / batch.table.rows.len() as f64);
    }
    Ok(checks)
}

fn component(name: &str) -> String {
    let mut s = String::new();
    for c in name.trim_matches([' ', '.']).chars() {
        if s.len() + c.len_utf8() > 120 {
            break;
        }
        s.push(if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
            '_'
        } else {
            c
        });
    }
    if s.is_empty() {
        s.push('_');
    }
    s
}

fn write<K: GeometryKernel>(
    path: &Path,
    destination: &Path,
    format: Format,
    open: impl Fn() -> Result<K>,
    ctx: &OperationContext,
) -> Result<()> {
    match format {
        Format::Stl => {
            let bodies = crate::stl_bodies(&Document::open_read_only(path)?)?;
            let ids: Vec<_> = bodies.iter().map(|b| BodySelection::Id(b.id)).collect();
            let (&body, more) = ids
                .split_first()
                .ok_or_else(|| CadError::input("No bodies to print."))?;
            let report = crate::export_selected_stl(
                crate::StlExportRequest {
                    document: path,
                    destination,
                    body,
                    existing: KEEP,
                    params: Default::default(),
                },
                more,
                false,
                open,
                ctx,
            )?;
            if !report.complete {
                return Err(CadError::input("Cannot print an empty body."));
            }
        }
        Format::Step => {
            crate::export_document_as_step(path, destination, KEEP, open, ctx)?;
        }
        Format::ThreeMf => {
            three_mf::export(
                three_mf::Request {
                    document: path,
                    destination,
                    existing: KEEP,
                    selection: three_mf::Selection::Names(&[]),
                    params: Default::default(),
                },
                &mut open()?,
                |k, b| {
                    let (wire, session) = k.transfer_step(b)?;
                    ferritecad_exchange::decode(&wire, session)
                },
                ctx,
            )?;
        }
        Format::Pdf => {
            let doc = Document::open_read_only(path)?;
            let sheet = drawing::Sheet::read(&doc, &Default::default(), open, ctx)?;
            sheet.page().publish(path, destination, KEEP, ctx)?;
        }
    }
    Ok(())
}

/// Empty selection means all sizes. Preflight the complete set before the first edit.
pub fn export<K: GeometryKernel>(
    source: &Path,
    folder: &Path,
    selection: &[String],
    format: Format,
    open: impl Fn() -> Result<K>,
    ctx: &OperationContext,
) -> Result<Vec<PathBuf>> {
    let batch = Batch::read(source)?;
    if !folder.is_dir() {
        return Err(CadError::input("Choose an existing folder."));
    }
    let part = component(&source.file_stem().unwrap_or_default().to_string_lossy());
    let names: Vec<_> = if selection.is_empty() {
        batch.table.rows.iter().map(|r| &r.name).collect()
    } else {
        selection.iter().collect()
    };
    let mut used = BTreeSet::new();
    let mut paths = Vec::new();
    for name in &names {
        if !batch.table.rows.iter().any(|r| &r.name == *name) {
            return Err(CadError::input(format!("Unknown size ‘{name}’.")));
        }
        let filename = format!("{part}-{}.{}", component(name), format.extension());
        if !used.insert(filename.to_lowercase()) {
            return Err(CadError::input(format!(
                "Duplicate size output {filename}."
            )));
        }
        let path = folder.join(filename);
        publish::check_export_paths(source, &path, KEEP, "Choose a different output.")?;
        paths.push(path);
    }
    let quiet = ctx.clone().with_progress(ProgressSink::default());
    let mut kernel = open()?;
    for (i, (name, path)) in names.into_iter().zip(&paths).enumerate() {
        ctx.check_cancelled()?;
        let file = batch.build(name, &mut kernel, &quiet)?;
        write(file.path(), path, format, &open, &quiet).map_err(|e| size_error(name, e))?;
        ctx.progress().report((i + 1) as f64 / paths.len() as f64);
    }
    Ok(paths)
}

pub(crate) fn size_error(name: &str, e: CadError) -> CadError {
    CadError::Context {
        kind: e.kind(),
        message: ferritecad_types::Refusal::new(format!("Size ‘{name}’: ")).followed_by(&e),
        source: Box::new(e),
    }
}

pub fn export_csv(
    source: &Path,
    destination: &Path,
    semicolon: bool,
    ctx: &OperationContext,
) -> Result<()> {
    let doc = Document::open_read_only(source)?;
    let table = doc
        .sizes()?
        .ok_or_else(|| CadError::input("Create a size table first."))?;
    let text = table.to_csv(&doc.objects()?, semicolon)?;
    let advice = "Choose a different CSV output.";
    publish::check_export_paths(source, destination, KEEP, advice)?;
    publish::publish_bytes(source, destination, KEEP, advice, text.as_bytes(), ctx)
}
