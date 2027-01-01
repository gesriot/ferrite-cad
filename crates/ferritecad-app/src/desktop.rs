// SPDX-License-Identifier: MIT
//! Finder and file drops may deliver several paths before the first load finishes.
//! Wait between requests so that a later file cannot cancel an earlier Open.
use crate::{App, document_io_idle};
use std::path::PathBuf;

#[derive(Debug, PartialEq)]
pub(crate) enum File {
    Document(PathBuf),
    Step(PathBuf),
    Outline(PathBuf),
    NewOutline(PathBuf),
}

impl File {
    pub(crate) fn from_path(path: PathBuf) -> Option<Self> {
        let extension = path.extension()?;
        if extension.eq_ignore_ascii_case(ferritecad_document::DOCUMENT_EXTENSION) {
            Some(Self::Document(path))
        } else if extension.eq_ignore_ascii_case("step") || extension.eq_ignore_ascii_case("stp") {
            Some(Self::Step(path))
        } else if extension.eq_ignore_ascii_case("dxf") || extension.eq_ignore_ascii_case("svg") {
            Some(Self::Outline(path))
        } else {
            None
        }
    }
}

impl App {
    pub(crate) fn next_desktop_file(&mut self) {
        if self.desktop.is_empty()
            || self.live.is_none()
            || self.dialogs.active()
            || self.drawing.is_some()
            || self.model_confirmation.is_some()
            || self.creates.running()
            || self.creates.asking(self.language()).is_some()
            || self.recoveries.running()
            || !self.can_open()
            || !document_io_idle(&self.loads, &self.exports)
        {
            return;
        }

        // Import has an Apply/Cancel decision. Never replace a pending import.
        if self.creates.sketch.step.active() || self.creates.sketch.viewport.importing_outline() {
            return;
        }
        match self.desktop.pop_front() {
            Some(File::Document(path)) => self.open_chosen(path),
            Some(File::Outline(path)) if !self.sessions.has_session() && !self.creates.busy() => {
                self.begin_new();
                if self.creates.making_new() {
                    self.create_new(crate::NewDocument::Empty);
                    if self.creates.running() {
                        self.desktop.push_front(File::NewOutline(path));
                    }
                }
            }
            Some(File::Outline(path) | File::NewOutline(path)) => {
                let ready = self.sessions.takes_form_apply()
                    && (self.creates.sketch.viewport.active()
                        || (!self.creates.busy()
                            && self.live.as_ref().is_some_and(|live| {
                                let (Some(doc), Some(source)) =
                                    (&live.scene.document, &live.scene.edit_source)
                                else {
                                    return false;
                                };
                                self.sessions
                                    .export_source()
                                    .is_some_and(|s| s.version() == source.version)
                                    && self.creates.sketch.viewport.begin_base(
                                        doc,
                                        source,
                                        crate::sketch_mode::BasePlane::Xy,
                                        ferritecad_ui::Language::of(&live.egui),
                                    )
                            })));
                if !ready || !self.creates.sketch.viewport.read_outline(path) {
                    self.sessions.status = crate::language::text!(
                        "Finish the current operation and drop the outline into an editable sketch."
                    )
                    .into();
                }
            }
            Some(File::Step(path)) => {
                let source = self
                    .live
                    .as_ref()
                    .and_then(|live| live.scene.edit_source.as_ref());
                if self.creates.busy()
                    || (self.sessions.has_session()
                        && (!self.sessions.takes_form_apply()
                            || source.is_none()
                            || source.map(|s| s.version)
                                != self.sessions.export_source().map(|s| s.version())))
                {
                    self.sessions.status =
                        crate::language::text!("Finish the open form before dropping a STEP file.")
                            .into();
                } else {
                    let lang = self.language();
                    let step = &mut self.creates.sketch.step;
                    step.import(source.map(|s| s.version));
                    step.chosen(path, lang);
                }
            }
            None => return,
        }
        self.input.request_redraw();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::tests::tabs::{Drawn, Window, plate};
    use crate::tabs::Opening;

    #[test]
    fn two_files_and_a_second_click_keep_two_tabs() {
        let dir = tempfile::tempdir().expect("models");
        let a = dir.path().join("Деталь.FCAD");
        let b = dir.path().join("part.fcad");
        plate(&a, 4.);
        std::fs::copy(&a, &b).expect("second file");
        let mut window = Window::new(Drawn::Mock, None);
        let mut files = [a.clone(), b, a.clone(), a]
            .into_iter()
            .filter_map(File::from_path);
        let mut open = |window: &mut Window| {
            let Some(File::Document(path)) = files.next() else {
                unreachable!()
            };
            window.open(&path)
        };
        assert_eq!(open(&mut window), Opening::Load);
        let first = window.sessions.tab();
        assert_eq!(open(&mut window), Opening::Load);
        assert_eq!(open(&mut window), Opening::Show(first));
        window.switch(first);
        assert_eq!(open(&mut window), Opening::Shown);
        assert_eq!(window.tabs.count(), 2);
    }

    #[test]
    fn outline_drops_enter_the_sketch_editor() {
        for name in ["seal.DxF", "logo.svg"] {
            assert_eq!(
                File::from_path(name.into()),
                Some(File::Outline(name.into()))
            );
        }
        assert_eq!(File::from_path("logo.svg.bak".into()), None);
    }

    #[test]
    fn step_drops_are_imports_only() {
        for name in ["part.step", "assembly.STP"] {
            assert_eq!(File::from_path(name.into()), Some(File::Step(name.into())));
        }
        assert_eq!(File::from_path("model.fcad.bak".into()), None);
    }
}
