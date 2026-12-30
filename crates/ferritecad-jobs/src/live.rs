// SPDX-License-Identifier: MIT
//! One kernel and at most two evaluated versions on the document's owning thread.

use ferritecad_document::{Document, DocumentVersion, EditChange};
use ferritecad_eval::LiveModel;
use ferritecad_exchange::Import;
use ferritecad_kernel::{GeometryKernel, OperationContext, TessellationParams};
use ferritecad_scene::{BodyMeshes, LoadedScene, snapshot_from_revision};
use ferritecad_types::{CadError, Result};

use crate::{DocumentSession, EditRequest, Move, ProducedStep, StepCommit};

#[derive(Debug)]
pub struct LiveDocument<K: GeometryKernel, R> {
    session: DocumentSession,
    evaluator: LiveEvaluator<K, R>,
    scene: LoadedScene,
}

/// Kernel state confined to one owner. Only the ticket, scene and facts cross threads.
#[derive(Debug)]
pub struct LiveEvaluator<K: GeometryKernel, R> {
    model: LiveModel,
    kernel: K,
    read_step: R,
    params: TessellationParams,
    accepted: Option<Revision>,
    candidate: Option<Revision>,
    // Uses the same second model slot as a trial. Never keep a third evaluation.
    previous: Option<(Revision, LoadedScene)>,
}

#[derive(Debug)]
struct Revision {
    meshes: BodyMeshes,
    version: DocumentVersion,
    tolerance: ferritecad_types::Tolerance,
}

#[allow(
    clippy::too_many_arguments,
    reason = "the edit transaction borrows the kernel separately from the evaluator state"
)]
fn evaluate<K: GeometryKernel>(
    document: &Document,
    model: &mut LiveModel,
    kernel: &mut K,
    read_step: impl FnMut(&mut K, &[u8]) -> Result<Import>,
    params: &TessellationParams,
    context: &OperationContext,
    accepted: &BodyMeshes,
    baseline: Option<&ferritecad_scene::RebuildFacts>,
) -> Result<(LoadedScene, BodyMeshes)> {
    let baseline = baseline.map(|facts| &facts.unbuilt);
    let built = model
        .prepare(document, kernel, context, baseline)
        .map_err(|error| crate::edit::describe_rebuild_refusal(document, error))?;
    match snapshot_from_revision(
        document, built, kernel, read_step, params, context, accepted,
    ) {
        Ok(picture) => Ok(picture),
        Err(error) => {
            model.discard(kernel);
            Err(error)
        }
    }
}

impl<K, R> LiveEvaluator<K, R>
where
    K: GeometryKernel,
    R: FnMut(&mut K, &[u8]) -> Result<Import>,
{
    pub fn open(
        current: &crate::Snapshot,
        kernel: K,
        read_step: R,
        params: TessellationParams,
        context: &OperationContext,
    ) -> Result<(Self, LoadedScene)> {
        let mut owner = Self {
            kernel,
            read_step,
            params,
            model: LiveModel::default(),
            accepted: None,
            previous: None,
            candidate: None,
        };
        let scene = owner.prepare_snapshot(current, context)?;
        owner.accept();
        Ok((owner, scene))
    }

    /// Read a displayed revision. Native names need no I/O. Imported
    /// placements use stored STEP bytes from the matching pinned snapshot.
    pub fn inspect_elements<T, const N: usize>(
        &mut self,
        snapshot: &crate::Snapshot,
        preview: bool,
        mut targets: [ferritecad_scene::ElementRef; N],
        context: &OperationContext,
        read: impl FnOnce(&mut K, [ferritecad_kernel::LocatedElement; N]) -> Result<T>,
    ) -> Result<T> {
        context.check_cancelled()?;
        let built = if preview && self.candidate.is_some() {
            self.model.prepared()
        } else if !preview {
            self.model
                .accepted()
                .ok_or_else(|| CadError::input("there is no accepted geometry to measure"))?
        } else {
            return Err(CadError::input("the preview is no longer available"));
        };
        // A later operation can keep a published name on a new result.
        // Follow that exact name on the same body, never an arbitrary descendant.
        for t in &mut targets {
            if let ferritecad_scene::ElementRef::Native(target) = t
                && let Some((feature, _, _)) = &mut target.entity
                && let Some(shape) = built.shape(target.body)
                && let Some((&tip, _)) = built.topology().features.iter().find(|(id, names)| {
                    !built.topology().is_inherited_result(**id) && names.shape() == Some(shape)
                })
            {
                *feature = tip;
            }
        }
        let document = targets
            .iter()
            .any(|t| matches!(t, ferritecad_scene::ElementRef::Step { .. }))
            .then(|| Document::open_read_only(snapshot.path()))
            .transpose()?;
        ferritecad_scene::inspect_elements(
            document.as_ref(),
            built,
            &mut self.kernel,
            &mut self.read_step,
            targets,
            &self.params,
            context,
            read,
        )
    }

    pub fn prepare_edit(
        &mut self,
        ticket: crate::StepTicket,
        expected: DocumentVersion,
        changes: Vec<EditChange>,
        context: &OperationContext,
    ) -> Result<ProducedStep> {
        if self.candidate.is_some() {
            return Err(CadError::input(
                "finish the pending revision before preparing another",
            ));
        }
        ticket.check_form_version(expected)?;
        context.check_cancelled()?;
        self.forget_previous();
        let mut meshes = None;
        let mut scene = None;
        let mut curve_edits = Vec::new();
        let step = ticket.run_from_snapshot(|source, destination| {
            let baseline = source.rebuild_facts().ok_or_else(|| {
                CadError::input("load the session picture before editing its model")
            })?;
            let mut check = |document: &Document, kernel: &mut K, scoped: &OperationContext| {
                let picture = evaluate(
                    document,
                    &mut self.model,
                    kernel,
                    &mut self.read_step,
                    &self.params,
                    scoped,
                    &self.accepted.as_ref().expect("open revision").meshes,
                    Some(baseline),
                )?;
                meshes = Some(picture.1);
                Ok(picture.0)
            };
            let mut run = crate::edit::EditRun {
                baseline: Some(baseline),
                evaluate: Some(&mut check),
                scene: None,
            };
            let result = crate::edit::edit_copy_with(
                &EditRequest {
                    source: source.path().to_owned(),
                    expected,
                    changes,
                    destination: destination.to_owned(),
                },
                &mut self.kernel,
                context,
                &mut run,
            );
            scene = run.scene.take();
            result.map(|edited| curve_edits = edited.curve_edits)
        });
        let mut step = step.inspect_err(|_| self.discard())?;
        let scene = scene.expect("prepared candidate scene");
        self.stage(
            step.snapshot(),
            &scene,
            meshes.expect("prepared meshes"),
            context,
        )?;
        step.curve_edits = curve_edits;
        step.scene = Some(Box::new(scene));
        Ok(step)
    }

    pub fn prepare_snapshot(
        &mut self,
        target: &crate::Snapshot,
        context: &OperationContext,
    ) -> Result<LoadedScene> {
        context.check_cancelled()?;
        let document = Document::open_read_only(target.path())?;
        if let Some((revision, scene)) = &self.previous
            && revision.version == target.version()
            && revision.tolerance == context.tolerance()
            && scene.rebuild_facts.as_ref() == target.rebuild_facts()
        {
            // Validate the private file too. A missing or replaced history
            // file must never be published with a remembered picture.
            if document.meta().document_id != revision.version.document_id
                || document.content_version()? != revision.version.content
            {
                return Err(CadError::input("the history document changed"));
            }
            context.check_cancelled()?;
            let (revision, scene) = self.previous.take().expect("matched revision");
            self.candidate = Some(revision);
            return Ok(scene);
        }
        self.forget_previous();
        let (mut scene, meshes) = evaluate(
            &document,
            &mut self.model,
            &mut self.kernel,
            &mut self.read_step,
            &self.params,
            context,
            self.accepted
                .as_ref()
                .map(|r| &r.meshes)
                .unwrap_or(&BodyMeshes::default()),
            None,
        )?;
        if let (Some(saved), Some(current)) = (target.rebuild_facts(), scene.rebuild_facts.as_mut())
        {
            current.compare_cuts(saved);
        }
        self.stage(target, &scene, meshes, context)?;
        Ok(scene)
    }

    fn stage(
        &mut self,
        target: &crate::Snapshot,
        scene: &LoadedScene,
        meshes: BodyMeshes,
        context: &OperationContext,
    ) -> Result<()> {
        let facts = scene
            .rebuild_facts
            .as_ref()
            .expect("document scene has facts");
        target
            .remember_rebuild(facts)
            .inspect_err(|_| self.discard())?;
        self.candidate = Some(Revision {
            version: target.version(),
            meshes,
            tolerance: context.tolerance(),
        });
        Ok(())
    }
}

impl<K: GeometryKernel, R> LiveEvaluator<K, R> {
    /// Run a read on the owning thread, never against a prepared candidate.
    pub fn inspect<T>(
        &mut self,
        read: impl FnOnce(&ferritecad_eval::RebuildResult, &mut dyn GeometryKernel) -> Result<T>,
    ) -> Result<T> {
        let model = self
            .model
            .accepted()
            .ok_or_else(|| CadError::input("there is no accepted geometry"))?;
        read(model, &mut self.kernel)
    }

    /// Measure the accepted result on its owning thread. Prepared candidates remain private.
    pub fn measure(
        &mut self,
        target: ferritecad_eval::MeasureTarget,
        unit: ferritecad_types::Unit,
    ) -> Result<ferritecad_eval::Measured> {
        self.model
            .accepted()
            .ok_or_else(|| {
                ferritecad_types::CadError::input("there is no accepted geometry to measure")
            })?
            .measure(&mut self.kernel, target, unit)
    }

    pub fn accept(&mut self) {
        self.accepted = Some(self.candidate.take().expect("prepared meshes"));
        self.model.accept(&mut self.kernel);
    }

    /// The window already owns the outgoing scene. Keep it together with
    /// its evaluation until the next request selects or replaces that slot.
    pub fn accept_with_history(&mut self, outgoing: LoadedScene) {
        let next = self.candidate.take().expect("prepared revision");
        let old = self.accepted.replace(next).expect("open revision");
        self.model.exchange();
        if outgoing
            .edit_source
            .as_ref()
            .is_some_and(|s| s.version == old.version)
        {
            self.previous = Some((old, outgoing));
        } else {
            self.model.discard(&mut self.kernel);
        }
    }

    fn forget_previous(&mut self) {
        if self.previous.take().is_some() {
            self.model.discard(&mut self.kernel);
        }
    }

    pub fn discard(&mut self) {
        self.previous = None;
        self.candidate = None;
        self.model.discard(&mut self.kernel);
    }
}

impl<K: GeometryKernel, R> Drop for LiveEvaluator<K, R> {
    fn drop(&mut self) {
        self.model.release(&mut self.kernel);
    }
}

impl<K, R> LiveDocument<K, R>
where
    K: GeometryKernel,
    R: FnMut(&mut K, &[u8]) -> Result<Import>,
{
    pub fn open(
        session: DocumentSession,
        kernel: K,
        read_step: R,
        params: TessellationParams,
        context: &OperationContext,
    ) -> Result<Self> {
        let (evaluator, scene) =
            LiveEvaluator::open(&session.current(), kernel, read_step, params, context)?;
        Ok(Self {
            session,
            evaluator,
            scene,
        })
    }

    pub fn scene(&self) -> &LoadedScene {
        &self.scene
    }

    pub fn session(&self) -> &DocumentSession {
        &self.session
    }

    pub fn apply(
        &mut self,
        expected: DocumentVersion,
        changes: Vec<EditChange>,
        context: &OperationContext,
    ) -> Result<PendingRevision<'_, K, R>> {
        let ticket = self.session.begin_step();
        let mut step = self
            .evaluator
            .prepare_edit(ticket, expected, changes, context)?;
        let scene = step.take_scene().expect("prepared candidate scene");
        Ok(self.pending(Change::Edit(step), scene, context))
    }

    pub fn undo(&mut self, context: &OperationContext) -> Result<PendingRevision<'_, K, R>> {
        let target = self
            .session
            .begin_undo()
            .ok_or_else(|| CadError::input("nothing to undo"))?;
        self.move_to(target, context)
    }

    pub fn redo(&mut self, context: &OperationContext) -> Result<PendingRevision<'_, K, R>> {
        let target = self
            .session
            .begin_redo()
            .ok_or_else(|| CadError::input("nothing to redo"))?;
        self.move_to(target, context)
    }

    fn move_to(
        &mut self,
        target: Move,
        context: &OperationContext,
    ) -> Result<PendingRevision<'_, K, R>> {
        let scene = self
            .evaluator
            .prepare_snapshot(target.snapshot(), context)?;
        Ok(self.pending(Change::Move(target), scene, context))
    }

    fn pending(
        &mut self,
        change: Change,
        scene: LoadedScene,
        context: &OperationContext,
    ) -> PendingRevision<'_, K, R> {
        PendingRevision {
            owner: self,
            next: Some((change, scene)),
            cancel: context.cancel().clone(),
        }
    }
}

#[derive(Debug)]
enum Change {
    Edit(ProducedStep),
    Move(Move),
}

/// Dropping a prepared step cancels it, including its private file and new shapes.
#[derive(Debug)]
pub struct PendingRevision<'a, K: GeometryKernel, R> {
    owner: &'a mut LiveDocument<K, R>,
    next: Option<(Change, LoadedScene)>,
    cancel: ferritecad_kernel::CancelToken,
}

impl<K: GeometryKernel, R> PendingRevision<'_, K, R> {
    pub fn scene(&self) -> &LoadedScene {
        &self.next.as_ref().expect("pending revision").1
    }

    pub fn curve_edits(&self) -> &[ferritecad_document::CurveEditReport] {
        match &self.next.as_ref().expect("pending revision").0 {
            Change::Edit(step) => step.curve_edits(),
            Change::Move(_) => &[],
        }
    }

    pub fn snapshot(&self) -> &crate::Snapshot {
        match &self.next.as_ref().expect("pending revision").0 {
            Change::Edit(step) => step.snapshot(),
            Change::Move(target) => target.snapshot(),
        }
    }

    pub fn commit_step(mut self) -> Result<StepCommit> {
        self.cancel.check()?;
        let (change, picture) = self.next.take().expect("pending revision");
        let outcome = match change {
            Change::Edit(step) => self.owner.session.commit_step(step)?,
            Change::Move(target) => {
                self.owner.session.commit_move(target)?;
                StepCommit::Accepted
            }
        };
        if outcome == StepCommit::Accepted {
            self.owner.evaluator.accept();
            self.owner.scene = picture;
        }
        Ok(outcome)
    }
}

impl<K: GeometryKernel, R> Drop for PendingRevision<'_, K, R> {
    fn drop(&mut self) {
        self.owner.evaluator.discard();
    }
}

#[cfg(test)]
#[path = "../tests/live_model/suite.rs"]
mod tests;
