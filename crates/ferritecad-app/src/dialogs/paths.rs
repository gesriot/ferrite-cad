// SPDX-License-Identifier: MIT
//! A chooser and a typed path feed the same command with the same operands.
use super::{Action, Dialogs, Outcome, invoke};
use crate::{App, exports, sessions};
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub(crate) enum Task {
    Open,
    Step,
    Outline,
    SaveAs(Option<sessions::Continuation>),
    Model(exports::ModelFormat),
    Stl(exports::StlIntent),
    Drawing(exports::drawing::Intent),
    Sizes(crate::parameters::Picker),
}

impl Task {
    fn action(&self) -> Action {
        match self {
            Self::Open => Action::Open,
            Self::Step => Action::Step,
            Self::Outline => Action::Outline,
            Self::SaveAs(_) => Action::SaveAs,
            Self::Model(exports::ModelFormat::Fbx) => Action::ExportFbx,
            Self::Model(exports::ModelFormat::Step) => Action::ExportStep,
            Self::Stl(intent) if intent.separate => Action::StlFolder,
            Self::Model(exports::ModelFormat::Dxf(_)) => Action::ExportDxf,
            Self::Stl(intent) if intent.print.is_some() => Action::ExportThreeMf,
            Self::Stl(_) => Action::ExportStl,
            Self::Drawing(_) => Action::Drawing,
            Self::Sizes(picker) => picker.action,
        }
    }
}

#[derive(Debug)]
pub(crate) struct Entry {
    task: Task,
    text: String,
    offer: bool,
    focus: bool,
    result: Option<Outcome>,
}

impl Entry {
    pub(crate) fn active(&self) -> bool {
        !self.offer
    }

    pub(crate) fn status(&mut self, ui: &mut egui::Ui) {
        if !self.offer {
            return;
        }
        let lang = ferritecad_ui::Language::from_ui(ui);
        let button = ui
            .horizontal_wrapped(|ui| {
                ui.label(crate::language::tr!(
                    lang,
                    "No file chosen. If no file chooser appeared, type a path instead."
                ));
                ui.button(crate::language::tr!(lang, "Type a path…"))
            })
            .inner;
        if button.clicked() {
            self.offer = false;
        } else if ui.input(|i| {
            i.pointer.any_pressed()
                || i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        }) && !button.contains_pointer()
        {
            self.result = Some(Outcome::Cancelled);
        }
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context, failure: Option<&str>) {
        if self.offer {
            return;
        }
        let lang = ferritecad_ui::Language::of(ctx);
        let title = self.task.action().title(lang);
        let modal = egui::Modal::new(egui::Id::new("document-path")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 64.).clamp(160., 480.));
            ui.heading(title);
            if let Some(reason) = failure {
                ui.colored_label(ui.visuals().error_fg_color, reason);
            }
            ui.label(
                if matches!(self.task.action(), Action::StlFolder | Action::SizeFolder) {
                    crate::language::tr!(lang, "Folder path")
                } else {
                    crate::language::tr!(lang, "File path")
                },
            );
            let field =
                ui.add(egui::TextEdit::singleline(&mut self.text).desired_width(f32::INFINITY));
            if std::mem::take(&mut self.focus) {
                field.request_focus();
            }
            let submit = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let label = match self.task.action() {
                Action::Open => crate::language::tr!(lang, "Open"),
                Action::SaveAs => crate::language::tr!(lang, "Save As"),
                _ => title,
            };
            ui.horizontal(|ui| {
                let path = Path::new(&self.text);
                let valid = !self.text.trim().is_empty()
                    && path.file_name().is_some()
                    && !self.text.ends_with('/');
                if ui.add_enabled(valid, egui::Button::new(label)).clicked() || (valid && submit) {
                    self.result = Some(Outcome::Selected(path.to_owned()));
                }
                if ui.button(crate::language::tr!(lang, "Cancel")).clicked() {
                    self.result = Some(Outcome::Cancelled);
                }
            });
        });
        if modal.should_close() {
            self.result = Some(Outcome::Cancelled);
        }
    }
}

fn installed() -> Option<bool> {
    #[cfg(target_os = "linux")]
    {
        Some(super::chooser::installed(
            std::env::var_os("PATH").as_deref(),
            std::env::var_os("XDG_DATA_DIRS").as_deref(),
        ))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

impl Dialogs {
    pub(crate) fn active(&self) -> bool {
        self.entry.as_ref().is_some_and(Entry::active)
    }

    pub(crate) fn view(
        &mut self,
        lang: ferritecad_ui::Language,
    ) -> (Option<&str>, Option<&mut Entry>) {
        (
            self.failure.as_ref().map(|f| f.as_str(lang)),
            self.entry.as_mut(),
        )
    }

    /// None means the platform has no Linux preflight. A Linux panel that
    /// returned no file is ambiguous, so only offer an alternative.
    fn choose(
        &mut self,
        mut task: Task,
        suggestion: PathBuf,
        backend: Option<bool>,
        panel: impl FnOnce() -> Option<PathBuf> + std::panic::UnwindSafe,
        input: &mut ferritecad_ui::ViewportInput,
        private: Option<&Path>,
    ) -> Option<(Task, PathBuf)> {
        self.entry = None;
        let action = task.action();
        let outcome = if backend == Some(false) {
            Outcome::Failed
        } else {
            invoke(action, panel)
        };
        let offer = outcome == Outcome::Cancelled;
        if backend == Some(false) || (backend == Some(true) && offer) {
            self.failure = (!offer).then(|| {
                crate::language::text!(
                    "No system file chooser is installed (xdg-desktop-portal with a FileChooser backend, or zenity). Type a path instead."
                )
                .into()
            });
            // Cancelling the native picker already aborted any pending close.
            if offer && let Task::SaveAs(after) = &mut task {
                *after = None;
            }
            self.entry = Some(Entry {
                task,
                text: suggestion.to_string_lossy().into_owned(),
                offer,
                focus: true,
                result: None,
            });
            input.request_redraw();
            return None;
        }
        self.receive(action, outcome, input, private)
            .map(|path| (task, path))
    }
}

impl App {
    pub(crate) fn ask_file(&mut self, task: Task, dir: &Path, name: Option<String>) -> bool {
        let Some(live) = &self.live else { return false };
        let lang = ferritecad_ui::Language::of(&live.egui);
        let action = task.action();
        let (kind, extension) = match action {
            Action::LoadCsv | Action::SaveCsv => ("CSV", "csv"),
            Action::Step => ("STEP", "step"),
            Action::Outline => (crate::language::tr!(lang, "DXF or SVG"), "dxf"),
            Action::ExportFbx => ("FBX", exports::ModelFormat::Fbx.extension()),
            Action::ExportStep => ("STEP", exports::ModelFormat::Step.extension()),
            Action::ExportDxf => ("DXF", "dxf"),
            Action::ExportThreeMf => ("3MF", "3mf"),
            Action::ExportStl => (crate::language::tr!(lang, "Binary STL"), "stl"),
            Action::Drawing if matches!(&task,Task::Drawing(intent) if intent.extension()=="pdf") => {
                (crate::language::tr!(lang, "PDF drawing"), "pdf")
            }
            Action::Drawing => (crate::language::tr!(lang, "SVG drawing"), "svg"),
            _ => (
                crate::language::tr!(lang, "FerriteCAD document"),
                ferritecad_document::DOCUMENT_EXTENSION,
            ),
        };
        let suggestion = dir.join(name.as_deref().unwrap_or(""));
        let window = live.window.as_ref();
        let dialog_title = action.title(lang);
        let answer = self.dialogs.choose(
            task,
            suggestion,
            installed(),
            std::panic::AssertUnwindSafe(|| {
                if matches!(action, Action::StlFolder | Action::SizeFolder) {
                    return rfd::FileDialog::new()
                        .set_directory(dir)
                        .set_parent(window)
                        .set_title(dialog_title)
                        .pick_folder();
                }
                let mut panel = rfd::FileDialog::new()
                    .add_filter(
                        kind,
                        if action == Action::Outline {
                            &["dxf", "svg"]
                        } else if action == Action::Step {
                            &["step", "stp"]
                        } else {
                            std::slice::from_ref(&extension)
                        },
                    )
                    .set_directory(dir);
                if let Some(name) = name {
                    panel = panel.set_file_name(name);
                }
                let panel = panel.set_parent(window).set_title(dialog_title);
                match action {
                    Action::Open | Action::Step | Action::Outline | Action::LoadCsv => {
                        panel.pick_file()
                    }
                    _ => panel.save_file(),
                }
            }),
            &mut self.input,
            self.sessions.private_directory(),
        );
        match answer {
            Some((task, path)) => self.start_file(task, path, true),
            None => self.dialogs.active(),
        }
    }

    /// `asked` says that the path comes from the system dialog, which has
    /// already asked about replacing an existing file.
    fn start_file(&mut self, task: Task, path: PathBuf, asked: bool) -> bool {
        match task {
            Task::Open => self.open_chosen(path),
            Task::Sizes(picker) => self.creates.sketch.parameters.chosen_file(
                picker,
                path,
                &self.sessions,
                self.language(),
            ),
            Task::Outline => return self.creates.sketch.viewport.read_outline(path),
            Task::Step => self.creates.sketch.step.chosen(path, self.language()),
            Task::SaveAs(after) => {
                let target = if asked {
                    ferritecad_jobs::SaveTarget::Replace(path)
                } else {
                    ferritecad_jobs::SaveTarget::As(path)
                };
                return self.start_save(target, after);
            }
            Task::Model(format) => self.export_to(format, Some(path)),
            Task::Drawing(intent) => self.write_drawing(intent, path),
            Task::Stl(intent) => {
                exports::begin_stl_export(
                    &mut self.exports,
                    &mut self.input,
                    &intent,
                    Some(path),
                    crate::stl_spawner(intent.clone(), self.proxy.clone()),
                );
            }
        }
        true
    }

    /// An open path field owns the frame. Restore a suspended close on
    /// Cancel or a rejected destination just like a cancelled native panel.
    pub(crate) fn path_frame(&mut self) -> bool {
        let Some(entry) = &mut self.dialogs.entry else {
            return false;
        };
        let active = entry.active();
        let Some(result) = entry.result.take() else {
            return active;
        };
        let Some(entry) = self.dialogs.entry.take() else {
            return active;
        };
        let after = match &entry.task {
            Task::SaveAs(after) => *after,
            _ => None,
        };
        let path = self.dialogs.receive(
            entry.task.action(),
            result,
            &mut self.input,
            self.sessions.private_directory(),
        );
        if !path.is_some_and(|p| self.start_file(entry.task, p, false)) {
            match after {
                Some(sessions::Continuation::Quit(_)) => self.abort_quit(),
                Some(sessions::Continuation::CloseForm(id)) => self.return_close_form(id),
                _ => {}
            }
        }
        self.input.request_redraw();
        active
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferritecad_ui::ViewportInput;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn no_chooser_opens_prefilled_entry_without_calling_the_panel() {
        let calls = AtomicUsize::new(0);
        for (task, path, label) in [
            (Task::Open, "/tmp/", "Open"),
            (Task::SaveAs(None), "/tmp/Untitled.fcad", "Save As"),
            (
                Task::Model(exports::ModelFormat::Fbx),
                "/tmp/Plate.fbx",
                "Export FBX",
            ),
            (
                Task::Model(exports::ModelFormat::Step),
                "/tmp/Plate.step",
                "Export STEP",
            ),
        ] {
            let mut dialogs = Dialogs::default();
            let mut input = ViewportInput::new();
            let answer = dialogs.choose(
                task,
                path.into(),
                Some(false),
                || {
                    calls.fetch_add(1, Ordering::Relaxed);
                    None
                },
                &mut input,
                None,
            );
            assert_eq!(calls.load(Ordering::Relaxed), 0);
            assert!(answer.is_none());
            assert_eq!(
                dialogs.failure(),
                Some(
                    "No system file chooser is installed (xdg-desktop-portal with a FileChooser backend, or zenity). Type a path instead."
                )
            );
            assert!(dialogs.active());
            let (reason, entry) = dialogs.view(ferritecad_ui::Language::English);
            let entry = entry.expect("path field");
            assert_eq!(entry.text, path);
            let ctx = egui::Context::default();
            let mut frame = || ctx.run_ui(Default::default(), |ui| entry.show(ui.ctx(), reason));
            frame().textures_delta.clear();
            let mut output = frame();
            output.textures_delta.clear();
            let words = output
                .shapes
                .iter()
                .filter_map(|shape| match &shape.shape {
                    egui::Shape::Text(t) => Some(t.galley.text()),
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert!(words.contains(&label), "{words:?}");
            assert!(words.contains(&"Cancel"));
            assert!(entry.result.is_none());
        }
    }

    #[test]
    fn empty_linux_response_offers_a_path_without_starting_work() {
        let mut dialogs = Dialogs::default();
        let mut input = ViewportInput::new();
        assert!(
            dialogs
                .choose(
                    Task::SaveAs(Some(sessions::Continuation::Close)),
                    "plate.fcad".into(),
                    Some(true),
                    || None,
                    &mut input,
                    None
                )
                .is_none()
        );
        assert_eq!(dialogs.failure(), None);
        assert!(!dialogs.active());
        let entry = dialogs.entry.as_mut().expect("optional offer");
        assert!(matches!(entry.task, Task::SaveAs(None)));
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(Default::default(), |ui| entry.status(ui));
        output.textures_delta.clear();
        assert!(output.shapes.iter().any(|s|matches!(&s.shape,egui::Shape::Text(t) if t.galley.text()=="No file chosen. If no file chooser appeared, type a path instead.")));
        let raw = egui::RawInput {
            events: vec![egui::Event::PointerButton {
                pos: egui::pos2(12., 144.),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: Default::default(),
            }],
            ..Default::default()
        };
        ctx.run_ui(raw, |ui| entry.status(ui))
            .textures_delta
            .clear();
        assert_eq!(entry.result, Some(Outcome::Cancelled));
    }

    #[test]
    fn native_cancel_is_silent_and_an_installed_chooser_can_return_a_path() {
        let mut d = Dialogs::default();
        let mut input = ViewportInput::new();
        assert!(
            d.choose(Task::Open, ".".into(), None, || None, &mut input, None)
                .is_none()
        );
        assert!(d.entry.is_none() && d.failure().is_none());
        let path = PathBuf::from("my drawing.fcad");
        let (_, selected) = d
            .choose(
                Task::Open,
                ".".into(),
                Some(true),
                || Some(path.clone()),
                &mut input,
                None,
            )
            .expect("native selection");
        assert_eq!(selected, path);
        assert!(d.entry.is_none() && d.failure().is_none());
    }
}
