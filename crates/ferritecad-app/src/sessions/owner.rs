// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::{DocumentVersion, EditChange};
use ferritecad_jobs::{LiveEvaluator, Snapshot};
use ferritecad_occt::OcctKernel;
use std::sync::mpsc::{self, Sender};

struct Reply<T>(Option<Box<dyn FnOnce(Result<T>) + Send>>);

impl<T> Reply<T> {
    fn new(reply: impl FnOnce(Result<T>) + Send + 'static) -> Self {
        Self(Some(Box::new(reply)))
    }

    fn send(mut self, result: Result<T>) {
        self.0.take().expect("one reply")(result);
    }
}

impl<T> Drop for Reply<T> {
    fn drop(&mut self) {
        if let Some(reply) = self.0.take() {
            reply(Err(stopped()));
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Query {
    Pair([ferritecad_scene::ElementRef; 2]),
    Plane(ferritecad_scene::ElementRef),
}

#[derive(Debug)]
pub(super) enum Reading {
    Pair(ferritecad_kernel::Between),
    Plane(ferritecad_kernel::FacePlane),
}

type Inspection = Box<
    dyn FnOnce(&ferritecad_eval::RebuildResult, &mut dyn ferritecad_kernel::GeometryKernel) + Send,
>;

enum Command {
    Edit(
        Address,
        StepTicket,
        DocumentVersion,
        Vec<EditChange>,
        CancelToken,
        Reply<ProducedStep>,
    ),
    Draw(Address, Target, CancelToken, Reply<LoadedScene>),
    Finish(Address, bool, Sender<()>),
    InspectPlaced(
        Arc<Snapshot>,
        DocumentVersion,
        Query,
        CancelToken,
        Reply<Reading>,
    ),
    Measure(
        DocumentVersion,
        ferritecad_eval::MeasureTarget,
        Reply<ferritecad_eval::Measured>,
    ),
    Inspect(DocumentVersion, Inspection),
    Stop,
}

pub(crate) enum Target {
    History(Move),
    Restore(Arc<Snapshot>),
    Switch(Arc<Snapshot>),
}

impl Target {
    fn snapshot(&self) -> &Snapshot {
        match self {
            Self::History(target) => target.snapshot(),
            Self::Restore(target) | Self::Switch(target) => target,
        }
    }
}

#[derive(Debug)]
pub(crate) struct OpenTab {
    pub(super) session: DocumentSession,
    pub(super) owner: Option<Owner>,
}

impl OpenTab {
    pub(crate) fn number_untitled(&mut self, number: u64) {
        self.session.number_untitled(number);
    }
}

impl std::ops::Deref for OpenTab {
    type Target = DocumentSession;

    fn deref(&self) -> &DocumentSession {
        &self.session
    }
}

#[cfg(test)]
impl From<DocumentSession> for OpenTab {
    fn from(session: DocumentSession) -> Self {
        Self {
            session,
            owner: None,
        }
    }
}

impl std::ops::DerefMut for OpenTab {
    fn deref_mut(&mut self) -> &mut DocumentSession {
        &mut self.session
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Port(Sender<Command>);

#[derive(Debug)]
pub(super) struct Owner {
    pub(super) port: Port,
    pub(super) measurements: super::measurements::Cache,
    thread: Option<JoinHandle<()>>,
    #[cfg(test)]
    pub(crate) probe: Option<super::test_open::counting::SharedProbe>,
}

impl Owner {
    pub(super) fn stop(&mut self) -> Option<JoinHandle<()>> {
        self.measurements.cancel();
        let _ = self.port.0.send(Command::Stop);
        self.thread.take()
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        if let Some(thread) = self.stop() {
            let _ = thread.join();
        }
    }
}

impl Port {
    pub(super) fn inspect_placed(
        &self,
        snapshot: Arc<Snapshot>,
        version: DocumentVersion,
        query: Query,
        cancel: CancelToken,
        reply: impl FnOnce(Result<Reading>) + Send + 'static,
    ) {
        let _ = self.0.send(Command::InspectPlaced(
            snapshot,
            version,
            query,
            cancel,
            Reply::new(reply),
        ));
    }

    /// Dropping a queued read (including a stale version) completes its reply.
    pub(crate) fn inspect<T: 'static>(
        &self,
        version: DocumentVersion,
        read: impl FnOnce(
            &ferritecad_eval::RebuildResult,
            &mut dyn ferritecad_kernel::GeometryKernel,
        ) -> Result<T>
        + Send
        + 'static,
        reply: impl FnOnce(Result<T>) + Send + 'static,
    ) {
        let reply = Reply::new(reply);
        let _ = self.0.send(Command::Inspect(
            version,
            Box::new(move |model, kernel| {
                reply.send(read(model, kernel));
            }),
        ));
    }

    pub(super) fn measure(
        &self,
        version: DocumentVersion,
        target: ferritecad_eval::MeasureTarget,
        reply: impl FnOnce(Result<ferritecad_eval::Measured>) + Send + 'static,
    ) {
        // Dropping an undeliverable Reply completes it with the same stopped error as an edit.
        let _ = self
            .0
            .send(Command::Measure(version, target, Reply::new(reply)));
    }

    pub(super) fn edit(
        &self,
        address: Address,
        ticket: StepTicket,
        expected: DocumentVersion,
        changes: Vec<EditChange>,
        cancel: CancelToken,
        reply: impl FnOnce(Result<ProducedStep>) + Send + 'static,
    ) {
        let command = Command::Edit(
            address,
            ticket,
            expected,
            changes,
            cancel,
            Reply::new(reply),
        );
        if let Err(mpsc::SendError(Command::Edit(.., reply))) = self.0.send(command) {
            reply.send(Err(stopped()));
        }
    }

    pub(crate) fn draw(
        &self,
        address: Address,
        target: Target,
        cancel: CancelToken,
        reply: impl FnOnce(Result<LoadedScene>) + Send + 'static,
    ) {
        let command = Command::Draw(address, target, cancel, Reply::new(reply));
        if let Err(mpsc::SendError(Command::Draw(.., reply))) = self.0.send(command) {
            reply.send(Err(stopped()));
        }
    }

    /// FIFO with the next Edit or Draw. Discarding a large revision can
    /// take hundreds of milliseconds, so Cancel never waits for the owner.
    pub(super) fn discard(&self, address: Address) {
        let (acknowledge, _) = mpsc::channel();
        let _ = self.0.send(Command::Finish(address, false, acknowledge));
    }

    pub(super) fn finish(&self, address: Address, accept: bool) {
        let (acknowledge, finished) = mpsc::channel();
        if self
            .0
            .send(Command::Finish(address, accept, acknowledge))
            .is_ok()
        {
            let _ = finished.recv();
        }
    }
}

fn stopped() -> CadError {
    CadError::kernel(
        "the document's evaluation thread stopped. \
         Please open the document again to continue editing",
    )
}

pub(crate) fn start(
    context: &OperationContext,
    open: impl FnOnce(&OperationContext) -> Result<(DocumentSession, OcctKernel)> + Send + 'static,
) -> Result<(LoadedScene, OpenTab)> {
    start_with(context, open, OcctKernel::import_step)
}

pub(super) fn start_with<K, R>(
    context: &OperationContext,
    open: impl FnOnce(&OperationContext) -> Result<(DocumentSession, K)> + Send + 'static,
    read_step: R,
) -> Result<(LoadedScene, OpenTab)>
where
    K: ferritecad_kernel::GeometryKernel + 'static,
    R: FnMut(&mut K, &[u8]) -> Result<ferritecad_exchange::Import> + Send + 'static,
{
    let context = context.clone();
    let (commands, queue) = mpsc::channel();
    let (opened, initial) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .name("document evaluation".into())
        .spawn(move || {
            let result = open(&context).and_then(|(session, kernel)| {
                let (evaluator, scene) = LiveEvaluator::open(
                    &session.current(),
                    kernel,
                    read_step,
                    Default::default(),
                    &context,
                )?;
                Ok((session, scene, evaluator))
            });
            let (session, scene, mut evaluator) = match result {
                Ok(ready) => ready,
                Err(error) => {
                    let _ = opened.send(Err(error));
                    return;
                }
            };
            let mut accepted_scene = scene.clone();
            let mut candidate_scene = None;
            if opened.send(Ok((scene, session))).is_err() {
                return;
            }
            let mut pending = None;
            while let Ok(command) = queue.recv() {
                match command {
                    Command::Edit(address, ticket, expected, changes, cancel, reply) => {
                        let context = OperationContext::default().with_cancel(cancel);
                        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            evaluator.prepare_edit(ticket, expected, changes, &context)
                        }));
                        let Ok(result) = result else {
                            drop(queue);
                            reply.send(Err(stopped()));
                            return;
                        };
                        if let Ok(step) = &result {
                            candidate_scene = step.scene().cloned();
                            pending = Some(address);
                        }
                        reply.send(result);
                    }
                    Command::Draw(address, target, cancel, reply) => {
                        let context = OperationContext::default().with_cancel(cancel);
                        let result =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                                || match &target {
                                    Target::Switch(snapshot) => {
                                        context.check_cancelled()?;
                                        let document =
                                            ferritecad_document::Document::open_read_only(
                                                snapshot.path(),
                                            )?;
                                        if document.model_without_checkpoints()?
                                            != accepted_scene
                                                .rebuild_facts
                                                .as_ref()
                                                .expect("accepted facts")
                                                .model
                                        {
                                            return Err(CadError::input(
                                                "the tab's accepted model changed",
                                            ));
                                        }
                                        let mut scene = accepted_scene.clone();
                                        if let Some(source) = &mut scene.edit_source {
                                            source.version = snapshot.version();
                                        }
                                        Ok(scene)
                                    }
                                    Target::History(_) | Target::Restore(_) => {
                                        evaluator.prepare_snapshot(target.snapshot(), &context)
                                    }
                                },
                            ));
                        let Ok(result) = result else {
                            drop(queue);
                            reply.send(Err(stopped()));
                            return;
                        };
                        if let Ok(scene) = &result
                            && !matches!(target, Target::Switch(_))
                        {
                            candidate_scene = Some(scene.clone());
                            pending = Some(address);
                        }
                        // Delivery may immediately inspect or release the snapshot's other leases.
                        drop(target);
                        reply.send(result);
                    }
                    Command::Finish(address, accept, acknowledge) => {
                        if pending == Some(address) {
                            pending = None;
                            if accept {
                                let next = candidate_scene.take().expect("prepared picture");
                                evaluator.accept_with_history(std::mem::replace(
                                    &mut accepted_scene,
                                    next,
                                ));
                            } else {
                                evaluator.discard();
                                candidate_scene = None;
                            }
                        }
                        let _ = acknowledge.send(());
                    }
                    Command::InspectPlaced(snapshot, version, query, cancel, reply) => {
                        let ctx = OperationContext::default().with_cancel(cancel);
                        let result = (|| {
                            ctx.check_cancelled()?;
                            let preview = version != snapshot.version();
                            let scene = if preview {
                                candidate_scene.as_ref()
                            } else {
                                Some(&accepted_scene)
                            };
                            if scene
                                .and_then(|s| s.edit_source.as_ref())
                                .is_none_or(|s| s.version != version)
                            {
                                return Err(CadError::input(
                                    "the selection belongs to an older version",
                                ));
                            }
                            match query {
                                Query::Pair(targets) => evaluator.inspect_elements(
                                    &snapshot,
                                    preview,
                                    targets,
                                    &ctx,
                                    |k, e| k.measure_between(e, &ctx).map(Reading::Pair),
                                ),
                                Query::Plane(target) => evaluator.inspect_elements(
                                    &snapshot,
                                    preview,
                                    [target],
                                    &ctx,
                                    |k, [e]| {
                                        let face = e.part.ok_or_else(|| {
                                            CadError::input("expected a STEP face")
                                        })?;
                                        let plane = k.support_plane(&[face], &ctx)?;
                                        let point = e.world.apply_to_point(plane.point())?;
                                        let normal = e
                                            .world
                                            .apply_to_vector(plane.normal())?
                                            .normalized()?;
                                        ferritecad_kernel::FacePlane::new(point, normal)
                                            .map(Reading::Plane)
                                    },
                                ),
                            }
                        })();
                        reply.send(result);
                    }
                    Command::Inspect(version, read) => {
                        if let Some(source) = &accepted_scene.edit_source
                            && source.version == version
                        {
                            let _ = evaluator.inspect(|model, kernel| {
                                read(model, kernel);
                                Ok(())
                            });
                        }
                    }
                    Command::Measure(version, target, reply) => {
                        let result = match &accepted_scene.edit_source {
                            Some(source) if source.version == version => {
                                evaluator.measure(target, source.sketch_units.length_unit())
                            }
                            _ => Err(CadError::input("the selection belongs to an older version")),
                        };
                        reply.send(result);
                    }
                    Command::Stop => break,
                }
            }
        })
        .map_err(|error| CadError::io("starting document evaluation", error))?;
    let owner = Owner {
        port: Port(commands),
        measurements: Default::default(),
        thread: Some(thread),
        #[cfg(test)]
        probe: None,
    };
    let (scene, session) = initial.recv().map_err(|_| stopped())??;
    Ok((
        scene,
        OpenTab {
            session,
            owner: Some(owner),
        },
    ))
}

#[cfg(test)]
mod measurement_tests {
    use super::*;
    use ferritecad_eval::MeasureTarget;
    use ferritecad_types::{ContentHash, DocumentId, ObjectId};

    #[test]
    fn measurement_picks_coalesce_and_late_replies_do_not_cross_revisions() {
        let ctx = egui::Context::default();
        let (tx, rx) = mpsc::channel();
        let port = Port(tx);
        let mut cache = super::super::measurements::Cache::default();
        let first = DocumentVersion {
            document_id: DocumentId::new(),
            content: ContentHash::of_bytes(b"plate"),
        };
        let second = DocumentVersion {
            content: ContentHash::of_bytes(b"cut"),
            ..first
        };
        let a = MeasureTarget {
            body: ObjectId::new(),
            entity: None,
        };
        let b = MeasureTarget {
            body: ObjectId::new(),
            entity: None,
        };
        let sent = |v, t| {
            let Command::Measure(version, target, reply) = rx.try_recv().expect("one request")
            else {
                unreachable!()
            };
            assert_eq!((version, target), (v, t));
            assert!(rx.try_recv().is_err());
            reply
        };
        let waiting = "Measuring…";
        for pick in [a, a, b, a, b] {
            assert_eq!(&*cache.read(&port, first, pick, &ctx), waiting);
        }
        sent(first, a).send(Err(CadError::input("empty body")));
        assert_eq!(&*cache.read(&port, first, b, &ctx), waiting);
        let stale = sent(first, b);
        for _ in 0..10 {
            assert_eq!(
                &*cache.read(&port, first, a, &ctx),
                "Cannot measure: empty body"
            );
            assert!(rx.try_recv().is_err());
        }
        assert_eq!(&*cache.read(&port, second, b, &ctx), waiting);
        let fresh = sent(second, b);
        stale.send(Err(CadError::input("superseded")));
        assert_eq!(&*cache.read(&port, second, b, &ctx), waiting);
        fresh.send(Err(CadError::input("missing solid")));
        assert_eq!(
            &*cache.read(&port, second, b, &ctx),
            "Cannot measure: missing solid"
        );
        assert_eq!(&*cache.read(&port, second, a, &ctx), waiting);
        drop(sent(second, a));
    }
}
