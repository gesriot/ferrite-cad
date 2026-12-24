// SPDX-License-Identifier: MIT
//! The active form may borrow a private view of the body before its feature.
//! Only the worker sees a rollback. Its revision is discarded even if the
//! form closes before the picture arrives.
use crate::{
    LiveScene, PreparedSnapshot, Renderer,
    sessions::{Address, Sessions},
    sketch_facts::Source,
};
use ferritecad_document::{DocumentVersion, EditChange, ObjectPayload};
use ferritecad_kernel::CancelToken;
use ferritecad_scene::LoadedScene;
use ferritecad_types::{CadError, ObjectId, Result};
use ferritecad_viewport::Visibility;

type Scene = LiveScene<PreparedSnapshot>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Target {
    version: DocumentVersion,
    body: ObjectId,
    feature: ObjectId,
    previous: Option<ObjectId>,
    later: bool,
}

impl Target {
    pub(crate) fn new(source: &Source, body: ObjectId, feature: ObjectId) -> Self {
        let payload = |id| {
            source
                .objects
                .iter()
                .find(|o| o.id == id)
                .map(|o| &o.payload)
        };
        let later =
            matches!(payload(body), Some(ObjectPayload::Body(b)) if b.tip_feature != Some(feature));
        Self {
            version: source.version,
            body,
            feature,
            previous: payload(feature).and_then(ObjectPayload::previous_feature),
            later,
        }
    }

    pub(crate) fn limit(self) -> Option<EditChange> {
        self.later.then_some(EditChange::SetRollback {
            object: self.body,
            feature: Some(self.feature),
        })
    }

    pub(crate) fn hint(self) -> &'static str {
        if self.later {
            "Later features are hidden while editing."
        } else {
            "Pick on the body before this feature."
        }
    }
}

struct Job {
    target: Target,
    address: Address,
    cancel: CancelToken,
    result: Option<std::result::Result<Box<Scene>, String>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

#[derive(Default)]
pub(crate) struct Input(Option<Job>);

impl Input {
    pub(crate) fn active(&self) -> bool {
        self.0.is_some()
    }

    pub(crate) fn scene<'a>(&'a self, accepted: &'a Scene) -> &'a Scene {
        self.0
            .as_ref()
            .and_then(|j| j.result.as_ref()?.as_ref().ok())
            .map_or(accepted, Box::as_ref)
    }

    pub(crate) fn hover_scene<'a>(&'a mut self, accepted: &'a mut Scene) -> &'a mut Scene {
        self.0
            .as_mut()
            .and_then(|j| j.result.as_mut()?.as_mut().ok())
            .map_or(accepted, Box::as_mut)
    }

    pub(crate) fn clear(&mut self) {
        self.0 = None;
    }

    pub(crate) fn sync(
        &mut self,
        editor: &mut crate::sketch::Editor,
        sessions: &mut Sessions,
        accepted: &Scene,
        send: impl FnOnce(Address, Result<LoadedScene>) + Send + 'static,
    ) {
        let Some(picker) = editor.input_picker() else {
            self.clear();
            return;
        };
        let Some(target) = picker.target else {
            self.clear();
            return;
        };
        let current = sessions.export_source().map(|s| s.version());
        if current != Some(target.version)
            || accepted.edit_source.as_ref().map(|s| s.version) != current
        {
            self.clear();
            picker.block("The document changed. Reopen this form.".into());
            return;
        }
        if self
            .0
            .as_ref()
            .is_some_and(|j| j.target != target || j.address.tab != sessions.tab())
        {
            self.clear();
        }
        let Some(previous) = target.previous else {
            picker.block("No preceding feature is available.".into());
            return;
        };
        if self.0.is_none() && !sessions.busy() {
            let cancel = CancelToken::new();
            let change = EditChange::SetRollback {
                object: target.body,
                feature: Some(previous),
            };
            if let Some(address) =
                sessions.input_scene(target.version, change, cancel.clone(), send)
            {
                self.0 = Some(Job {
                    target,
                    address,
                    cancel,
                    result: None,
                });
            }
        }
        match self.0.as_ref().and_then(|job| job.result.as_ref()) {
            Some(Ok(_)) => picker.blocked = None,
            Some(Err(reason)) => picker.block(reason.clone()),
            None => picker.block("Preparing the model before this feature…".into()),
        }
    }

    pub(crate) fn finish(
        &mut self,
        address: Address,
        result: Result<LoadedScene>,
        renderer: &mut Renderer,
        accepted: &Scene,
    ) {
        let Some(job) = self
            .0
            .as_mut()
            .filter(|job| job.address == address && job.result.is_none())
        else {
            return;
        };
        job.result = Some(
            result
                .and_then(|loaded| {
                    let Some(source) = accepted
                        .edit_source
                        .as_ref()
                        .filter(|s| s.version == job.target.version)
                    else {
                        return Err(CadError::input("The document changed. Reopen this form."));
                    };
                    // The evaluator may return a picture of an earlier solid when the
                    // requested predecessor failed. Its names cannot be used here.
                    if let Some(previous) = job.target.previous {
                        let cause = loaded
                            .rebuild
                            .skipped
                            .iter()
                            .find(|s| s.id == previous)
                            .map_or(previous, |s| s.cause);
                        if let Some(failure) = loaded.rebuild.failed.iter().find(|f| f.id == cause)
                        {
                            return Err(CadError::input(failure.message.clone()));
                        }
                    }
                    let visibility = Visibility::new(&loaded.snapshot);
                    let prepared =
                        renderer.prepare_keyed(loaded.snapshot.into(), &loaded.mesh_keys)?;
                    let mut scene = LiveScene::new(
                        None,
                        prepared,
                        loaded.catalogue,
                        loaded.faces,
                        loaded.edges,
                        loaded.vertices,
                        visibility,
                        Vec::new(),
                    );
                    // Names belong to the private mesh, edits still target its accepted base.
                    scene.edit_source = Some(source.clone());
                    Ok(Box::new(scene))
                })
                .map_err(|e| {
                    format!(
                        "Cannot prepare the preceding model. {}",
                        ferritecad_eval::RebuildRefusal::message(&e)
                    )
                }),
        );
    }
}

#[cfg(test)]
#[allow(clippy::panic)]
pub(crate) mod tests;
