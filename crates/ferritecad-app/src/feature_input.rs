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
            "Pick faces and edges at This step."
        } else {
            "Pick on the body before this feature."
        }
    }
}

fn visible_inputs(
    loaded: &LoadedScene,
    hidden: &std::collections::BTreeSet<ObjectId>,
) -> Visibility {
    let mut visibility = Visibility::new(&loaded.snapshot);
    for (i, entry) in loaded.catalogue.iter().enumerate() {
        if let ferritecad_scene::SceneItem::Body(id) = &entry.item
            && hidden.contains(id)
            && let Some(mark) = loaded.snapshot.pick_of(i)
        {
            visibility.hide(
                ferritecad_viewport::Marked::Definition(mark),
                &loaded.snapshot,
            );
        }
    }
    visibility
}

struct Job {
    preview: Vec<EditChange>,
    preview_hide: std::collections::BTreeSet<ObjectId>,
    target: Target,
    address: Address,
    hide: std::collections::BTreeSet<ObjectId>,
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

impl crate::sketch::Editor {
    pub(crate) fn input_target(&mut self) -> Option<Target> {
        self.split
            .target()
            .or_else(|| self.placement.target())
            .or_else(|| self.combine.target())
            .or_else(|| self.input_picker()?.target)
    }

    fn input_status(&mut self, reason: Option<String>) {
        if self.placement.active() {
            self.placement.blocked = reason;
        } else if self.split.active() {
            self.split.blocked = reason;
        } else if self.combine.active() {
            self.combine.blocked = reason;
        } else if let Some(picker) = self.input_picker() {
            if let Some(reason) = reason {
                picker.block(reason);
            } else {
                picker.blocked = None;
            }
        }
    }
}

impl Input {
    pub(crate) fn preview_visibility(&self, loaded: &LoadedScene) -> Visibility {
        self.0.as_ref().map_or_else(Visibility::default, |job| {
            visible_inputs(loaded, &job.preview_hide)
        })
    }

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
        let Some(target) = editor.input_target() else {
            self.clear();
            return;
        };
        editor.preview.set_step(target);
        if editor.preview.whole {
            self.clear();
            editor.input_status(None);
            return;
        }
        let current = sessions.export_source().map(|s| s.version());
        if current != Some(target.version)
            || accepted.edit_source.as_ref().map(|s| s.version) != current
        {
            self.clear();
            editor.input_status(Some("The document changed. Reopen this form.".into()));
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
            editor.input_status(Some("No preceding feature is available.".into()));
            return;
        };
        if self.0.is_none() && !sessions.busy() {
            let cancel = CancelToken::new();
            let source = accepted.edit_source.as_ref().expect("checked version");
            let (mut changes, hide) = source.consumers.expose(target.body, target.feature, source);
            changes.push(EditChange::SetRollback {
                object: target.body,
                feature: Some(previous),
            });
            if let Some(address) =
                sessions.input_scene(target.version, changes, cancel.clone(), send)
            {
                // The preview shows the edited body, with its own operation
                // applied. Only its downstream users must release it here.
                let mut preview: Vec<_> = target.limit().into_iter().collect();
                for &(_, object) in source.consumers.links(target.body) {
                    preview.push(EditChange::SetKeepTools {
                        object,
                        keep_tools: true,
                    });
                }
                let preview_hide = source.consumers.covering(&[target.body].into());
                self.0 = Some(Job {
                    preview,
                    preview_hide,
                    target,
                    address,
                    hide,
                    cancel,
                    result: None,
                });
            }
        }
        if let Some(job) = &self.0 {
            editor.preview.limit.clone_from(&job.preview);
        }
        editor.input_status(match self.0.as_ref().and_then(|job| job.result.as_ref()) {
            Some(Ok(_)) => None,
            Some(Err(reason)) => Some(reason.clone()),
            None => Some("Preparing the model before this feature…".into()),
        });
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
                    let visibility = visible_inputs(&loaded, &job.hide);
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
