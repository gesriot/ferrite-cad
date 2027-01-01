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
    existing: Existing<'_>,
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
                    existing,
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
            crate::export_document_as_step(path, destination, existing, open, ctx)?;
        }
        Format::ThreeMf => {
            three_mf::export(
                three_mf::Request {
                    document: path,
                    destination,
                    existing,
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
            sheet.page().publish(path, destination, existing, ctx)?;
        }
    }
    Ok(())
}

#[derive(Debug)]
pub struct Output {
    pub name: String,
    pub path: PathBuf,
    pub exists: bool,
}

#[derive(Debug)]
pub struct ExportPlan {
    version: DocumentVersion,
    part: PathBuf,
    format: Format,
    outputs: Vec<Output>,
}

#[derive(Debug, Default)]
pub struct ExportReport {
    pub files: Vec<PathBuf>,
    pub failures: Vec<(String, String)>,
    pub cancelled: bool,
}

impl ExportPlan {
    /// The window reads a leased snapshot but names files after the user's part.
    /// Empty selection means all sizes, in table order.
    pub fn read(
        source: &Path,
        part: &Path,
        folder: &Path,
        selection: &[String],
        format: Format,
    ) -> Result<Self> {
        let batch = Batch::read(source)?;
        if !folder.is_dir() {
            return Err(CadError::input("Choose an existing folder."));
        }
        let stem = component(&part.file_stem().unwrap_or_default().to_string_lossy());
        let available: BTreeSet<_> = batch.table.rows.iter().map(|r| &r.name).collect();
        let names: Vec<_> = if selection.is_empty() {
            batch.table.rows.iter().map(|r| &r.name).collect()
        } else {
            selection.iter().collect()
        };
        let mut used = BTreeSet::new();
        let mut outputs = Vec::new();
        for name in names {
            if !available.contains(name) {
                return Err(CadError::input(format!("Unknown size ‘{name}’.")));
            }
            let filename = format!("{stem}-{}.{}", component(name), format.extension());
            if !used.insert(filename.to_lowercase()) {
                return Err(CadError::input(format!(
                    "Duplicate size output {filename}."
                )));
            }
            let path = folder.join(filename);
            let exists = crate::path_entry_exists(&path)?;
            if exists {
                if !path.is_file() {
                    return Err(CadError::input(format!(
                        "{} is not a regular file.",
                        path.display()
                    )));
                }
                protect_part(source, part, &path)?;
            }
            outputs.push(Output {
                name: name.clone(),
                path,
                exists,
            });
        }
        Ok(Self {
            version: batch.expected,
            part: part.into(),
            format,
            outputs,
        })
    }

    pub fn outputs(&self) -> &[Output] {
        &self.outputs
    }

    /// Replacement applies only to paths listed as existing during review.
    pub fn run<K: GeometryKernel>(
        &self,
        source: &Path,
        existing: Existing<'_>,
        open: impl Fn() -> Result<K>,
        ctx: &OperationContext,
    ) -> Result<ExportReport> {
        let batch = Batch::read(source)?;
        if batch.expected != self.version {
            return Err(CadError::input("The part changed. Review the files again."));
        }
        let policy = |output: &Output| if output.exists { existing } else { KEEP };
        for output in &self.outputs {
            ctx.check_cancelled()?;
            publish::check_export_paths(
                source,
                &output.path,
                policy(output),
                "Choose a different output.",
            )?;
            protect_part(source, &self.part, &output.path)?;
        }
        let quiet = ctx.clone().with_progress(ProgressSink::default());
        let mut kernel = open()?;
        let mut report = ExportReport::default();
        for (i, output) in self.outputs.iter().enumerate() {
            let Output { name, path, .. } = output;
            let result = ctx
                .check_cancelled()
                .and_then(|_| batch.build(name, &mut kernel, &quiet))
                .and_then(|file| {
                    protect_part(source, &self.part, path)?;
                    write(
                        file.path(),
                        path,
                        self.format,
                        policy(output),
                        &open,
                        &quiet,
                    )
                });
            match result {
                Ok(()) => report.files.push(path.clone()),
                Err(e) if e.kind() == ferritecad_types::ErrorKind::Cancellation => {
                    report.cancelled = true;
                    break;
                }
                Err(CadError::Io { source, .. }) => {
                    let reason = format!("Cannot write {}: {source}", path.display());
                    report.failures.push((name.clone(), reason));
                }
                Err(e) => report
                    .failures
                    .push((name.clone(), failure_reason(name, &e))),
            }
            ctx.progress()
                .report((i + 1) as f64 / self.outputs.len() as f64);
        }
        Ok(report)
    }
}

fn protect_part(source: &Path, part: &Path, path: &Path) -> Result<()> {
    let advice = "Choose an output different from the part.";
    crate::refuse_source_as_destination(source, path, advice)?;
    if source != part && crate::path_entry_exists(part)? {
        crate::refuse_source_as_destination(part, path, advice)?;
    }
    Ok(())
}

pub fn export<K: GeometryKernel>(
    source: &Path,
    folder: &Path,
    selection: &[String],
    format: Format,
    open: impl Fn() -> Result<K>,
    ctx: &OperationContext,
) -> Result<ExportReport> {
    let plan = ExportPlan::read(source, source, folder, selection, format)?;
    let report = plan.run(source, KEEP, open, ctx)?;
    if report.cancelled {
        return Err(CadError::Cancelled);
    }
    Ok(report)
}

fn size_message(name: &str, e: &CadError) -> ferritecad_types::Refusal {
    ferritecad_types::Refusal::new(format!("Size ‘{name}’: ")).followed_by(e)
}

// The export report already has a separate field for the size name.
fn failure_reason(name: &str, error: &CadError) -> String {
    let cause = if let CadError::Context {
        message, source, ..
    } = error
        && let Some(inner) = source.downcast_ref::<CadError>()
        && *message == size_message(name, inner)
    {
        inner
    } else {
        error
    };
    match cause {
        CadError::Input { message, .. } => message.to_string(),
        other => other.to_string(),
    }
}

pub(crate) fn size_error(name: &str, e: CadError) -> CadError {
    CadError::Context {
        kind: e.kind(),
        message: size_message(name, &e),
        source: Box::new(e),
    }
}

pub fn read_csv(doc: &Document, path: &Path) -> Result<SizeTable> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(16 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 16 * 1024 * 1024 {
        return Err(CadError::input("CSV exceeds 16 MiB."));
    }
    // A spreadsheet may offer plain CSV first, in the encoding of the system.
    let text = String::from_utf8(bytes).map_err(|e| {
        CadError::input_because(
            "The file is not UTF-8. Save it from the spreadsheet as “CSV UTF-8”.",
            e,
        )
    })?;
    SizeTable::from_csv(&text, &doc.objects()?, doc.sizes()?.as_ref())
}

pub fn export_csv(
    source: &Path,
    destination: &Path,
    semicolon: bool,
    ctx: &OperationContext,
) -> Result<()> {
    save_csv(source, source, destination, semicolon, KEEP, ctx)
}

pub fn save_csv(
    source: &Path,
    part: &Path,
    destination: &Path,
    semicolon: bool,
    existing: Existing<'_>,
    ctx: &OperationContext,
) -> Result<()> {
    protect_part(source, part, destination)?;
    let doc = Document::open_read_only(source)?;
    let table = doc
        .sizes()?
        .ok_or_else(|| CadError::input("Create a size table first."))?;
    // Keep the signature at the file boundary. Listing sizes on stdout
    // and copying cells to the clipboard still use plain text.
    let mut text = table.to_csv(&doc.objects()?, semicolon)?;
    text.insert(0, '\u{feff}');
    let advice = "Choose a different CSV output.";
    publish::check_export_paths(source, destination, existing, advice)?;
    publish::publish_bytes(source, destination, existing, advice, text.as_bytes(), ctx)
}
