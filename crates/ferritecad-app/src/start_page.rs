// SPDX-License-Identifier: MIT
//! The empty workspace and the File menu share the same recent-file choices.
use crate::{
    commands::Chosen,
    language::{Language, Text, text, tr},
    last_tabs::recent::Entry,
};
use egui::{Button, Color32, RichText, Ui, vec2};
use ferritecad_jobs::{AnnularExtrusion, NewDocument, PlateSize, PolygonExtrusion};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Example {
    Plate,
    Washer,
    Angle,
}

const EXAMPLES: [(Example, Text, Text); 3] = [
    (Example::Plate, text!("Plate"), text!("60 × 40 × 10 mm")),
    (
        Example::Washer,
        text!("Washer"),
        text!("Ø 40 mm, bore Ø 16 mm"),
    ),
    (
        Example::Angle,
        text!("Angle bracket"),
        text!("50 × 36 mm, wall 8 mm"),
    ),
];

impl Example {
    // Each press goes through New. There is no shared file to edit or overwrite.
    pub(crate) fn content(self) -> NewDocument {
        match self {
            Self::Plate => NewDocument::SamplePlate(PlateSize::DEFAULT),
            Self::Washer => NewDocument::AnnularExtrude(
                AnnularExtrusion::new([0., 0.], 20., 8., 4.).expect("washer dimensions"),
            ),
            Self::Angle => NewDocument::SketchExtrude(
                PolygonExtrusion::new(
                    vec![
                        [0., 0.],
                        [50., 0.],
                        [50., 8.],
                        [8., 8.],
                        [8., 36.],
                        [0., 36.],
                    ],
                    24.,
                )
                .expect("closed bracket profile"),
            ),
        }
    }

    fn profile(self, ui: &Ui, at: egui::Pos2, color: Color32) {
        let painter = ui.painter();
        let plate = |x, y, w, h| {
            painter.rect_filled(
                egui::Rect::from_min_size(at + vec2(x, y), vec2(w, h)),
                1.,
                color,
            );
        };
        match self {
            Self::Plate => plate(-17., -11., 34., 22.),
            Self::Washer => {
                painter.circle_stroke(at, 11., (9., color));
            }
            Self::Angle => {
                plate(-16., -12., 6., 24.);
                plate(-16., 6., 32., 6.);
            }
        }
    }
}

pub(crate) fn welcome(ui: &mut Ui, activity: ferritecad_ui::Activity<'_>, chosen: &mut Chosen) {
    let lang = Language::from_ui(ui);
    ui.add_space(12.);
    ui.heading(RichText::new("FerriteCAD").strong());
    ui.label(tr!(lang, "No document is open."));
    ui.add_space(14.);
    let size = vec2(ui.available_width(), 32.);
    chosen.new_document |= ui
        .add_enabled(
            activity.can_create_document,
            Button::new(tr!(lang, "New")).min_size(size),
        )
        .clicked();
    chosen.open |= ui
        .add_enabled(
            activity.can_open,
            Button::new(tr!(lang, "Open")).min_size(size),
        )
        .clicked();
}

pub(crate) fn examples(ui: &mut Ui, enabled: bool, chosen: &mut Chosen) {
    let lang = Language::from_ui(ui);
    ui.add_space(12.);
    ui.heading(RichText::new(tr!(lang, "Examples")).strong());
    ui.label(tr!(lang, "Each opens as a new, unsaved copy."));
    ui.add_space(10.);
    ui.add_enabled_ui(enabled, |ui| {
        for (example, name, size) in EXAMPLES {
            let response = ui.add_sized([ui.available_width(), 60.], Button::new(""));
            let rect = response.rect;
            let color = ui.visuals().strong_text_color();
            example.profile(
                ui,
                rect.left_center() + vec2(27., 0.),
                ui.visuals().hyperlink_color,
            );
            let at = rect.left_center() + vec2(54., 0.);
            ui.painter().text(
                at,
                egui::Align2::LEFT_BOTTOM,
                name.get(lang),
                egui::FontId::proportional(15.),
                color,
            );
            ui.painter().text(
                at,
                egui::Align2::LEFT_TOP,
                size.get(lang),
                egui::FontId::proportional(12.),
                ui.visuals().text_color(),
            );
            if response.clicked() {
                chosen.example = Some(example);
            }
            ui.add_space(4.);
        }
    });
}

fn line(path: &std::path::Path) -> String {
    path.to_string_lossy().replace(char::is_control, " ")
}

fn rows(ui: &mut Ui, entries: &[Entry], enabled: bool, chosen: &mut Chosen, menu: bool) {
    let lang = Language::from_ui(ui);
    if entries.is_empty() {
        ui.weak(tr!(lang, "Opened and saved files will appear here."));
        return;
    }
    let now = crate::dates::now();
    ui.add_enabled_ui(enabled, |ui| {
        for entry in entries {
            let name = line(entry.path.file_name().unwrap_or_default().as_ref());
            let folder = entry.path.parent().map(line).unwrap_or_default();
            let full = line(&entry.path);
            let response = ui.add_sized([ui.available_width(), 42.], Button::new("").frame(false));
            let bounds = response.rect.shrink2(vec2(6., 2.));
            let date = crate::dates::Date::new_in(entry.used_ms, now, lang);
            let split = bounds.right() - 122.;
            let mut label = |rect, text| {
                ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(rect)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                )
                .add(egui::Label::new(text).truncate().selectable(false));
            };
            label(
                egui::Rect::from_min_max(bounds.min, egui::pos2(split, bounds.center().y)),
                RichText::new(name).strong(),
            );
            label(
                egui::Rect::from_min_max(
                    egui::pos2(split + 6., bounds.top()),
                    egui::pos2(bounds.right(), bounds.center().y),
                ),
                RichText::new(date.short).size(12.),
            );
            label(
                egui::Rect::from_min_max(bounds.left_center(), bounds.max),
                RichText::new(folder).size(12.),
            );
            if response
                .on_hover_text(format!("{full}\n{}", date.exact))
                .clicked()
            {
                chosen.recent = Some(entry.path.clone());
                if menu {
                    ui.close();
                }
            }
        }
    });
}

pub(crate) fn file_menu(ui: &mut Ui, entries: &[Entry], enabled: bool, chosen: &mut Chosen) {
    let lang = Language::from_ui(ui);
    ui.strong(tr!(lang, "Recent files"));
    ui.separator();
    rows(ui, entries, enabled, chosen, true);
}

pub(crate) fn recent_files(ui: &mut Ui, entries: &[Entry], enabled: bool, chosen: &mut Chosen) {
    let lang = Language::from_ui(ui);
    ui.add_space(4.);
    ui.heading(RichText::new(tr!(lang, "Recent files")).strong());
    ui.label(tr!(lang, "Last used"));
    ui.add_space(8.);
    egui::ScrollArea::vertical().show(ui, |ui| rows(ui, entries, enabled, chosen, false));
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferritecad_kernel::OperationContext;

    #[test]
    fn native_each_example_opens_as_a_fresh_untitled_copy() -> ferritecad_types::Result<()> {
        if !crate::feature_parity::native() {
            return Ok(());
        }
        let root = tempfile::tempdir().expect("private sessions");
        for (example, _, _) in EXAMPLES {
            let open = || {
                crate::creates::run_create(
                    root.path(),
                    example.content(),
                    &OperationContext::default(),
                )
            };
            let first = open()?;
            let second = open()?;
            for copy in [&first, &second] {
                assert!(copy.session.is_untitled() && copy.session.is_dirty());
                assert_eq!(copy.session.logical_path(), None);
                assert!(copy.session.current().path().starts_with(root.path()));
            }
            assert_ne!(
                first.session.current().path(),
                second.session.current().path()
            );
            assert_ne!(first.session.id(), second.session.id());
            drop(first);
            assert!(second.session.current().path().is_file());
        }
        Ok(())
    }

    #[test]
    fn the_tenth_recent_row_opens_by_path_and_fits_the_minimum_workspace() {
        let entries: Vec<_> = (0..10)
            .map(|i| Entry {
                path: std::env::temp_dir().join(format!("part {i}.fcad")),
                used_ms: 0,
            })
            .collect();
        let ctx = egui::Context::default();
        let mut chosen = Chosen::default();
        let mut draw = |events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    vec2(375., 550.),
                )),
                events,
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default()
                    .show(ui, |ui| recent_files(ui, &entries, true, &mut chosen));
            });
            output.textures_delta.clear();
            output
        };
        let output = draw(vec![]);
        let at = output
            .shapes
            .iter()
            .find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape
                    && t.galley.text() == "part 9.fcad"
                {
                    assert!(s.clip_rect.contains_rect(t.visual_bounding_rect()));
                    return Some(t.visual_bounding_rect().center());
                }
                None
            })
            .expect("tenth file");
        let _ = draw(vec![egui::Event::PointerMoved(at)]);
        for pressed in [true, false] {
            let _ = draw(vec![egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            }]);
        }
        assert_eq!(chosen.recent.as_ref(), Some(&entries[9].path));
    }
}
