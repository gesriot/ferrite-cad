// SPDX-License-Identifier: MIT
//! A dropped form cancels its own read. Its one-shot reply cannot reach another tab.
use super::*;
use ferritecad_document::Document;
use ferritecad_jobs::{DocumentSession, StepCommit};
use ferritecad_kernel::{CancelToken, GeometryKernel, OperationContext, ProgressSink};
use std::sync::{
    Arc,
    atomic::{AtomicU8, Ordering},
    mpsc::{self, Receiver, Sender},
};

#[derive(Debug)]
pub(super) struct Job<T> {
    pub(super) cancel: CancelToken,
    progress: Arc<AtomicU8>,
    pub(super) started: std::time::Instant,
    receive: Receiver<Result<T>>,
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl<T> Job<T> {
    fn channel() -> (Self, OperationContext, Sender<Result<T>>) {
        let (send, receive) = mpsc::channel();
        let progress = Arc::new(AtomicU8::new(0));
        let count = progress.clone();
        let context = OperationContext::default().with_progress(ProgressSink::new(move |f| {
            count.fetch_max((f * 100.) as u8, Ordering::Relaxed);
        }));
        let job = Self {
            cancel: context.cancel().clone(),
            progress,
            started: std::time::Instant::now(),
            receive,
        };
        (job, context, send)
    }
    pub(super) fn fraction(&self) -> f32 {
        f32::from(self.progress.load(Ordering::Relaxed)) / 100.
    }
    pub(super) fn poll(&self, ctx: &egui::Context) -> Option<Result<T>> {
        match self.receive.try_recv() {
            Ok(result) => Some(result),
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(75));
                None
            }
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(CadError::kernel(
                "The STEP worker stopped before returning a result.",
            ))),
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Reading {
    pub(super) batch: PartEdits,
    pub(super) repair: repair::Review,
}

impl Reading {
    pub(super) fn ready(&self) -> bool {
        !self.batch.changes.is_empty() && self.repair.ready()
    }
    pub(super) fn changes(&self) -> Result<Vec<EditChange>> {
        let mut changes = self.batch.changes.clone();
        self.repair.append(&mut changes)?;
        Ok(changes)
    }
    pub(super) fn details(&mut self, ui: &mut egui::Ui) {
        let mut bodies = 0;
        for change in &self.batch.changes {
            let data = match change {
                EditChange::AddStep { reading, .. } => &reading.imported,
                EditChange::ReplaceStep { replacement, .. } => &replacement.reading,
                EditChange::AddBody { .. } => {
                    bodies += 1;
                    continue;
                }
                _ => continue,
            };
            let lang = ferritecad_ui::Language::from_ui(ui);
            let summary = match lang {
                ferritecad_ui::Language::English => format!(
                    "Parts: {} · Definitions: {}",
                    data.leaves().count(),
                    data.scene.definitions.len()
                ),
                ferritecad_ui::Language::Russian => format!(
                    "Деталей: {} · Определений: {}",
                    data.leaves().count(),
                    data.scene.definitions.len()
                ),
            };
            ui.label(summary);
            tree::findings(ui, data);
        }
        let lang = ferritecad_ui::Language::from_ui(ui);
        if bodies > 0 {
            let text = match lang {
                ferritecad_ui::Language::English => format!("New bodies: {bodies}"),
                ferritecad_ui::Language::Russian => format!("Новых тел: {bodies}"),
            };
            ui.label(text);
        }
        if !self.batch.remaining.is_empty() {
            let text = match lang {
                ferritecad_ui::Language::English => {
                    format!("Left in the scene: {}", self.batch.remaining.len())
                }
                ferritecad_ui::Language::Russian => {
                    format!("Осталось в сцене: {}", self.batch.remaining.len())
                }
            };
            ui.label(text);
            for r in &self.batch.remaining {
                ui.label(format!(
                    "{} – {}",
                    r.name,
                    crate::language::messages::diagnostic(
                        ferritecad_ui::Language::from_ui(ui),
                        &r.reason
                    )
                    .as_ref()
                ))
                .on_hover_text(r.occurrence.to_string());
            }
        } else if self.batch.changes.is_empty() {
            ui.label(crate::language::tr!(lang, "No more parts to convert."));
        }
        self.repair.fields(ui);
    }
}

pub(super) fn read(sessions: &Sessions, form: &Form) -> Result<Job<Reading>> {
    let file = PathBuf::from(&form.file);
    let convert = form.convert;
    let op = form.operation;
    let (job, context, send) = Job::channel();
    let snapshot = if form.new_tab {
        None
    } else {
        Some(
            sessions
                .export_source()
                .filter(|s| Some(s.version()) == form.version)
                .ok_or_else(|| {
                    CadError::input("The model changed. Open the STEP command again.")
                })?,
        )
    };
    // A system permission prompt can block read() even after Cancel.
    // Keep that wait off the document owner so it can still edit or close.
    std::thread::spawn(move || {
        let result = ferritecad_occt::OcctKernel::new().and_then(|mut kernel| {
            prepare(
                op,
                snapshot.as_deref(),
                file,
                convert,
                &mut kernel,
                &context,
            )
        });
        let _ = send.send(result);
    });
    Ok(job)
}

pub(super) fn prepare(
    op: Operation,
    snapshot: Option<&ferritecad_jobs::Snapshot>,
    file: PathBuf,
    convert: bool,
    kernel: &mut dyn GeometryKernel,
    context: &OperationContext,
) -> Result<Reading> {
    context.check_cancelled()?;
    let mut repair = repair::Review::default();
    let document = || {
        Document::open_read_only(
            snapshot
                .ok_or_else(|| CadError::input("Open a model first."))?
                .path(),
        )
    };
    let batch = match op {
        Operation::Import => {
            ferritecad_jobs::add_step(ObjectId::new(), None, &file, convert, kernel, context)?
        }
        Operation::Replace(id) => {
            let doc = document()?;
            let change = ferritecad_jobs::replace_step(&doc, id, &file, kernel, context)?;
            context.progress().report(0.65);
            repair = repair::review(&doc, &change, kernel, context)?;
            PartEdits {
                changes: vec![change],
                ..Default::default()
            }
        }
        Operation::Convert(id) => {
            ferritecad_jobs::make_step_bodies(&document()?, id, kernel, context)?
        }
        Operation::One => return Err(CadError::input("Choose a STEP part.")),
    };
    context.check_cancelled()?;
    Ok(Reading { batch, repair })
}

pub(super) fn open(changes: Vec<EditChange>) -> Job<crate::creates::Candidate> {
    let (job, context, send) = Job::channel();
    std::thread::spawn(move || {
        let _ = send.send(new_tab(changes, &context));
    });
    job
}

pub(super) fn new_tab(
    changes: Vec<EditChange>,
    context: &OperationContext,
) -> Result<crate::creates::Candidate> {
    let (scene, session) = crate::sessions::start_owner(context, move |ctx| {
        ctx.check_cancelled()?;
        let mut kernel = ferritecad_occt::OcctKernel::new()?;
        let mut session =
            DocumentSession::create_in(&std::env::temp_dir(), Default::default(), |path| {
                Document::create(path)?.close()
            })?;
        let step = session.begin_step().run(|source, expected, destination| {
            ferritecad_jobs::edit_copy(
                &EditRequest {
                    source: source.to_owned(),
                    expected,
                    destination: destination.to_owned(),
                    changes,
                },
                &mut kernel,
                ctx,
            )
            .map(|_| ())
        })?;
        ctx.check_cancelled()?;
        if session.commit_step(step)? != StepCommit::Accepted {
            return Err(CadError::input("The STEP file added no parts."));
        }
        Ok((session, kernel))
    })?;
    Ok(crate::creates::Candidate { scene, session })
}

#[cfg(test)]
impl Editor {
    /// Hold a pending file reply without relying on a slow file system.
    pub(crate) fn hold_file_read(
        &mut self,
        version: DocumentVersion,
    ) -> (CancelToken, impl FnOnce() -> bool + use<>) {
        self.import(Some(version));
        let f = self.form.as_mut().expect("import");
        f.file = "parts/flange.step".into();
        let (job, context, send) = Job::channel();
        f.job = Some(job);
        (context.cancel().clone(), move || {
            send.send(Ok(Reading::default())).is_ok()
        })
    }

    pub(crate) fn advance_read(&mut self, elapsed: std::time::Duration) {
        self.form
            .as_mut()
            .expect("import")
            .job
            .as_mut()
            .expect("read")
            .started -= elapsed;
    }
}
