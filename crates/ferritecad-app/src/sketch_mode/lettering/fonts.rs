// SPDX-License-Identifier: MIT
//! Discover files outside the document. A saved font name never selects a replacement.
use super::{Id, P, ZERO};
use ferritecad_document::{Expression, FontData, SketchText, TextFont};
use ferritecad_types::ContentHash;
use std::{
    path::{Path, PathBuf},
    sync::{OnceLock, mpsc},
};

fn collect(root: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = root.read_dir() else { return };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() {
            collect(&path, files);
        } else if kind.is_file()
            && path.extension().is_some_and(|s| {
                ["ttf", "otf", "ttc", "otc"]
                    .iter()
                    .any(|e| s.eq_ignore_ascii_case(e))
            })
        {
            files.push(path);
        }
    }
}

fn files() -> &'static [PathBuf] {
    static FILES: OnceLock<Vec<PathBuf>> = OnceLock::new();
    FILES.get_or_init(|| {
        let mut files = vec![];
        if cfg!(target_os = "macos") {
            collect(Path::new("/System/Library/Fonts"), &mut files);
            collect(Path::new("/Library/Fonts"), &mut files);
            if let Some(home) = std::env::home_dir() {
                collect(&home.join("Library/Fonts"), &mut files);
            }
        } else if cfg!(windows) {
            for (root, dir) in [
                ("WINDIR", "Fonts"),
                ("LOCALAPPDATA", "Microsoft/Windows/Fonts"),
            ] {
                if let Some(base) = std::env::var_os(root) {
                    collect(&PathBuf::from(base).join(dir), &mut files);
                }
            }
        } else {
            for root in ["/usr/share/fonts", "/usr/local/share/fonts"] {
                collect(Path::new(root), &mut files);
            }
            if let Some(home) = std::env::home_dir() {
                collect(&home.join(".fonts"), &mut files);
                collect(&home.join(".local/share/fonts"), &mut files);
            }
        }
        files.sort_by_cached_key(|p| {
            p.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase()
        });
        files
    })
}

#[derive(Debug)]
pub(super) struct Picker {
    pub data: Option<FontData>,
    pub error: Option<String>,
    saved: Option<TextFont>,
    path: Option<&'static Path>,
    index: u32,
    search: Option<mpsc::Receiver<Option<&'static Path>>>,
    sample: Vec<Vec<P>>,
}

impl Picker {
    pub fn new(saved: Option<&TextFont>) -> Self {
        let ubuntu = FontData::ubuntu();
        let mut picker = Self {
            data: None,
            error: None,
            saved: saved.cloned(),
            path: None,
            index: 0,
            search: None,
            sample: vec![],
        };
        if let Some(face) = saved.filter(|f| f.digest != ubuntu.face.digest || f.index != 0) {
            let digest = face.digest;
            let (send, recv) = mpsc::channel();
            // Matching a saved custom face can require reading many large collections.
            std::thread::spawn(move || {
                for path in files() {
                    if path.metadata().is_ok_and(|m| m.len() <= 64 * 1024 * 1024)
                        && std::fs::File::open(path)
                            .and_then(ContentHash::of_reader)
                            .ok()
                            == Some(digest)
                    {
                        let _ = send.send(Some(path.as_path()));
                        return;
                    }
                }
                let _ = send.send(None);
            });
            picker.search = Some(recv);
        } else {
            picker.select(None, 0);
        }
        picker
    }

    fn select(&mut self, path: Option<&'static Path>, index: u32) {
        self.search = None;
        self.path = path;
        self.index = index;
        self.error = None;
        self.sample.clear();
        let data = match path {
            None => FontData::ubuntu(),
            Some(path) => match FontData::open(path, index) {
                Ok(data) => data,
                Err(err) => {
                    self.error = Some(err.to_string());
                    self.data = None;
                    return;
                }
            },
        };
        if let Ok(sample) = SketchText::new(
            "Ab 8",
            &data,
            Expression::constant(18.).expect("finite sample height"),
            Expression::constant(0.).expect("zero angle"),
        ) {
            self.sample = sample.strokes(Id::new(), ZERO).unwrap_or_default();
        }
        self.data = Some(data);
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        if let Some(rx) = &self.search {
            match rx.try_recv() {
                Ok(Some(path)) => {
                    let saved = self.saved.clone().expect("searching for a saved face");
                    self.select(Some(path), saved.index);
                    // The file may have changed between the lookup and the open.
                    if self
                        .data
                        .as_ref()
                        .is_some_and(|d| d.face.digest != saved.digest)
                    {
                        self.data = None;
                        self.sample.clear();
                    }
                }
                Err(mpsc::TryRecvError::Empty) => ui
                    .ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100)),
                _ => self.search = None,
            }
        }
        let name = match (&self.data, self.path, &self.saved) {
            (Some(d), None, _) => format!("{} (built-in)", d.face.name),
            (Some(d), _, _) => d.face.name.clone(),
            (_, Some(path), _) => path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            (_, _, Some(saved)) => format!("{} (saved outlines)", saved.name),
            _ => "Choose a font".to_owned(),
        };
        egui::ComboBox::from_id_salt("text face")
            .width(ui.available_width())
            .truncate()
            .selected_text(name)
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(
                        self.path.is_none() && self.data.is_some(),
                        "Ubuntu Light (built-in)",
                    )
                    .clicked()
                {
                    self.select(None, 0);
                }
                let files = files();
                let height = ui.spacing().interact_size.y;
                egui::ScrollArea::vertical().max_height(240.).show_rows(
                    ui,
                    height,
                    files.len(),
                    |ui, range| {
                        for p in &files[range] {
                            let item = ui.selectable_label(
                                self.path == Some(p),
                                p.file_name().unwrap_or_default().to_string_lossy(),
                            );
                            if item.on_hover_text(p.display().to_string()).clicked() {
                                self.select(Some(p), 0);
                            }
                        }
                    },
                );
            });
        if let Some(path) = self.path
            && path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("ttc") || s.eq_ignore_ascii_case("otc"))
        {
            ui.horizontal(|ui| {
                ui.label("Face index");
                if ui
                    .add(egui::DragValue::new(&mut self.index).update_while_editing(false))
                    .changed()
                {
                    self.select(Some(path), self.index);
                }
            });
        }
        if self.search.is_some() {
            ui.label("Looking for the original font…");
        } else if self.data.is_none() && self.error.is_none() {
            ui.label("Font unavailable. Select a replacement to change the wording.");
        } else if !self.sample.is_empty() {
            let (r, _) =
                ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.), egui::Sense::hover());
            for line in &self.sample {
                ui.painter_at(r).line(
                    line.iter()
                        .map(|p| r.left_bottom() + egui::vec2(p.x as f32, -6. - p.y as f32))
                        .collect(),
                    egui::Stroke::new(1., ui.visuals().text_color()),
                );
            }
        }
    }
}

#[test]
fn numeric_fields_keep_focus_in_font_collections() {
    let mut picker = Picker::new(None);
    picker.path = Some(Path::new("collection.ttc"));
    crate::interface_frame::tests::number_entry::single("font face", |ui| picker.show(ui));
    assert_eq!(picker.index, 0, "do not load intermediate face numbers");
}
