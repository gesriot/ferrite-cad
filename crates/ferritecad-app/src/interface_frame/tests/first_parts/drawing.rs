// SPDX-License-Identifier: MIT
//! Use the same window and edit worker as the first parts.
use super::*;
use ferritecad_document::{DimensionKind, DrawingSheet};
use ferritecad_jobs::drawing::{Options, View};

impl Lesson {
    fn sheet_ready(&mut self) {
        let start = Instant::now();
        loop {
            self.send(vec![]);
            if !self
                .visible()
                .iter()
                .any(|(s, _)| *s == "Building drawing…")
            {
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(60), "sheet worker");
            std::thread::sleep(Duration::from_millis(10));
        }
        self.settle();
        self.rect("Sheet 1");
        self.rect("Auto");
    }

    fn plan(&self) -> &DrawingSheet {
        self.frame
            .window
            .scene
            .edit_source
            .as_ref()
            .expect("document")
            .drawing
            .as_ref()
            .expect("saved sheet")
    }

    fn paper(&self, x: f64, y: f64) -> egui::Pos2 {
        let r = self.frame.window.creates.sketch.sheet.paper.expect("paper");
        r.min + egui::vec2(x as f32, y as f32) * (r.width() / self.plan().size[0] as f32)
    }

    fn mark(&mut self, x: f64, y: f64) {
        self.click(Rect::from_center_size(self.paper(x, y), egui::vec2(2., 2.)));
    }

    fn undo_sheet(&mut self) {
        self.click(self.rect("Undo"));
        self.sheet_ready();
    }
}

#[test]
fn drawing_tab_places_drags_deletes_undoes_and_tracks_model_changes() {
    let Some(mut lesson) = Lesson::new() else {
        return;
    };
    lesson.settle();
    lesson.click(lesson.rect("Plate"));
    lesson.settle();
    let w = &mut lesson.frame.window;
    let base = w
        .scene
        .edit_source
        .as_ref()
        .expect("plate")
        .expression_slots
        .iter()
        .find(|slot| slot.slot == ExpressionSlot::ExtrudeDistance)
        .expect("height")
        .object;
    w.creates.sketch.sheet.create(Options::default());
    lesson.sheet_ready();
    lesson.click(lesson.rect("Save sheet"));
    lesson.sheet_ready();
    assert!(lesson.plan().dimensions.is_empty());
    let [x, y] = lesson
        .plan()
        .views
        .iter()
        .find(|v| v.view == View::Top)
        .expect("top")
        .center;
    lesson.click(lesson.rect("Length"));
    lesson.mark(x, y - 20.);
    lesson.mark(x, y - 32.);
    lesson.sheet_ready();
    assert_eq!(lesson.plan().dimensions.len(), 1);
    assert_eq!(lesson.plan().dimensions[0].kind, DimensionKind::Length);
    let at = lesson.rect("60").center();
    let end = at + (lesson.paper(8., -4.) - lesson.paper(0., 0.));
    lesson.send(vec![Event::PointerMoved(at)]);
    lesson.send(vec![button(at, true)]);
    lesson.send(vec![Event::PointerMoved(end)]);
    lesson.send(vec![button(end, false)]);
    lesson.sheet_ready();
    assert!((lesson.plan().dimensions[0].at[0] - x - 8.).abs() < 0.1);
    assert!((lesson.plan().dimensions[0].at[1] - y + 36.).abs() < 0.1);
    lesson.click(lesson.rect("60"));
    lesson.click(lesson.rect("Delete"));
    lesson.sheet_ready();
    assert!(lesson.plan().dimensions.is_empty());
    lesson.undo_sheet();
    assert_eq!(lesson.plan().dimensions.len(), 1);
    lesson.click(lesson.rect("Redo"));
    lesson.sheet_ready();
    assert!(lesson.plan().dimensions.is_empty());
    lesson.undo_sheet();
    lesson.click(lesson.rect("Distance"));
    lesson.mark(x - 30., y);
    lesson.mark(x + 30., y);
    lesson.mark(x, y + 30.);
    lesson.sheet_ready();
    assert_eq!(lesson.plan().dimensions[1].kind, DimensionKind::Distance);
    assert_eq!(
        lesson.visible().iter().filter(|(s, _)| *s == "60").count(),
        2
    );
    lesson.click(lesson.rect("Auto"));
    lesson.sheet_ready();
    assert_eq!(lesson.plan().dimensions.len(), 5);
    for _ in 0..4 {
        lesson.undo_sheet();
    }
    assert!(lesson.plan().dimensions.is_empty());
    lesson.click(lesson.rect("Auto"));
    lesson.sheet_ready();
    assert_eq!(lesson.plan().dimensions.len(), 3);
    lesson.rect("60");
    if std::env::var_os("FCAD_DRAWING_EVIDENCE").is_some() {
        lesson.capture("drawing-original");
        lesson.settle();
    }
    lesson.click(lesson.rect("3D model"));
    lesson.settle();
    lesson.frame.change_height(base, 18.);
    lesson.settle();
    lesson.click(lesson.rect("Sheet 1"));
    lesson.sheet_ready();
    lesson.rect("18");
    lesson.rect("60");
    lesson.rect("1 changed");
    if std::env::var_os("FCAD_DRAWING_EVIDENCE").is_some() {
        lesson.capture("drawing-rebuilt");
    }
}

#[test]
fn drawing_workshop_places_a_section_moves_linked_views_and_edits_a_tolerance() {
    let Some(mut lesson) = Lesson::new() else {
        return;
    };
    lesson.settle();
    lesson.click(lesson.rect("Plate"));
    lesson.settle();
    lesson.frame.window.creates.sketch.sheet.create(Options {
        views: [View::Front, View::Top].into(),
        ..Default::default()
    });
    lesson.sheet_ready();
    lesson.click(lesson.rect("Save sheet"));
    lesson.sheet_ready();
    lesson.click(lesson.rect("Add view"));
    lesson.settle();
    lesson.click(lesson.rect("Right"));
    lesson.sheet_ready();
    let center = |lesson: &Lesson, view| {
        lesson
            .plan()
            .views
            .iter()
            .find(|v| v.view == view)
            .expect("view")
            .center
    };
    let [x, y] = center(&lesson, View::Front);
    let at = lesson.paper(x, y);
    let end = lesson.paper(x + 6., y + 4.);
    lesson.send(vec![Event::PointerMoved(at)]);
    lesson.send(vec![button(at, true)]);
    lesson.send(vec![Event::PointerMoved(end)]);
    lesson.send(vec![button(end, false)]);
    lesson.sheet_ready();
    let [a, b] = center(&lesson, View::Front);
    assert!((a - x - 6.).abs() < 0.1 && (b - y - 4.).abs() < 0.1);
    assert_eq!(a, center(&lesson, View::Top)[0]);
    assert_eq!(b, center(&lesson, View::Right)[1]);
    lesson.click(lesson.rect("Section"));
    lesson.settle();
    lesson.click(lesson.rect("Vertical cut"));
    lesson.settle();
    let [x, y] = center(&lesson, View::Top);
    lesson.mark(x, y);
    lesson.sheet_ready();
    let section = lesson.plan().section.expect("cut");
    assert_eq!(section.source, View::Top);
    assert!((section.offset - 30.).abs() < 0.1, "{section:?}");
    lesson.rect("A–A");
    lesson.click(lesson.rect("Auto"));
    lesson.sheet_ready();
    let width = lesson.rect("60");
    lesson.click(width);
    lesson.click(width);
    lesson.settle();
    lesson.click(lesson.rect("±0.1, +0.2/-0.1 or H7"));
    lesson.send(vec![Event::Text("±0.05".into())]);
    lesson.click(lesson.rect("Optional text"));
    lesson.send(vec![Event::Text("REF".into())]);
    lesson.settle();
    if std::env::var_os("FCAD_DRAWING_EVIDENCE").is_some() {
        lesson.capture("drawing-tolerance");
        lesson.settle();
    }
    lesson.click(lesson.rect("Apply"));
    lesson.sheet_ready();
    lesson.rect("60 ±0,05 REF");
    assert!(
        lesson
            .plan()
            .dimensions
            .iter()
            .any(|d| d.style.text == "REF")
    );
    if std::env::var_os("FCAD_DRAWING_EVIDENCE").is_some() {
        lesson.capture("drawing-section");
        lesson.settle();
    }
    lesson.undo_sheet();
    lesson.rect("60");
    assert!(
        lesson
            .plan()
            .dimensions
            .iter()
            .all(|d| d.style.text.is_empty())
    );
    lesson.click(lesson.rect("Layout…"));
    lesson.settle();
    lesson.click(lesson.rect("Third angle (A)"));
    lesson.click(lesson.rect("A3"));
    lesson.click(lesson.rect("ISO 2768-m  Ra 3,2"));
    lesson.send(vec![Event::Text("Ra 1,6".into())]);
    lesson.click(lesson.rect("Apply"));
    lesson.sheet_ready();
    lesson.rect("Ra 1,6");
    assert_eq!(lesson.plan().size, [420., 297.]);
    assert!(center(&lesson, View::Top)[1] < center(&lesson, View::Front)[1]);
    lesson.click(lesson.rect("Leader note…"));
    lesson.settle();
    lesson.click(lesson.rect("Note text"));
    lesson.send(vec![Event::Text("Deburr".into())]);
    lesson.click(lesson.rect("Apply"));
    lesson.settle();
    let [x, y] = center(&lesson, View::Top);
    lesson.mark(x, y);
    lesson.mark(50., 30.);
    lesson.sheet_ready();
    lesson.rect("Deburr");
    assert_eq!(lesson.plan().notes.len(), 1);
    lesson.click(lesson.rect("Section"));
    lesson.settle();
    lesson.click(lesson.rect("Remove section"));
    lesson.sheet_ready();
    assert!(lesson.plan().section.is_none());
    if std::env::var_os("FCAD_DRAWING_EVIDENCE").is_some() {
        lesson.capture("drawing-note");
    }
}
