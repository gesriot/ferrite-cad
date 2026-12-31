// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::{Document, ObjectPayload, SpacePath};
use ferritecad_jobs::drawing::{LineKind, Options, Sheet};

fn point(lesson: &mut Lesson, row: usize, xyz: [i32; 3]) {
    lesson.click(lesson.rect("Add point"));
    lesson.settle();
    for (axis, value) in xyz.into_iter().enumerate() {
        if value == 0 {
            continue;
        }
        let field = lesson
            .frame
            .ctx
            .data(|d| d.get_temp::<Rect>(egui::Id::new(("pipe cell", row, axis))))
            .expect("coordinate field");
        lesson.click(field);
        lesson.send(vec![Event::Text(value.to_string())]);
        lesson.settle();
    }
}

#[test]
fn pipe_through_points_handles_repeat_and_sheet() {
    let Some(mut l) = Lesson::new() else { return };
    l.settle();
    for step in [
        "Click **New**",
        "Click **Create document**",
        "Choose **Pipe…**",
    ] {
        l.step("pipe", step);
        l.settle();
    }
    l.click(l.rect("Preview"));
    l.settle();
    assert!(l.frame.window.creates.sketch.preview.off);
    for (i, xyz) in [[0, 0, 0], [60, 0, 0], [60, 50, 0], [60, 50, 40]]
        .into_iter()
        .enumerate()
    {
        point(&mut l, i, xyz);
    }
    assert!(
        l.visible()
            .iter()
            .any(|(s, _)| s.starts_with("Developed length"))
    );
    l.click(l.rect("Insert"));
    l.settle();
    l.rect("5");
    l.click(l.rect("Delete"));
    l.settle();
    for (slot, by) in [(0, 5.), (1, 5.), (2, 5.), (3, 2.), (4, 2.)] {
        crate::size_handles::tests::drag_size(&mut l.frame.window, slot, by);
        l.settle();
    }
    l.send(vec![Event::PointerGone]);
    l.capture("pipe-path");
    l.click(l.rect("Preview"));
    l.settle();
    assert!(!l.frame.window.creates.sketch.preview.off);
    l.click(l.rect("10"));
    l.key(Key::Enter, Modifiers::NONE);
    l.settle();
    assert!(!l.frame.window.creates.sketch.pipe.active());
    let file = l
        .frame
        .window
        .sessions
        .export_path()
        .expect("accepted pipe");
    let doc = Document::open_read_only(&file).expect("read pipe");
    let pipe = doc
        .objects()
        .expect("objects")
        .into_iter()
        .find_map(|o| match o.payload {
            ObjectPayload::Pipe(p) => Some(p),
            _ => None,
        })
        .expect("pipe");
    let SpacePath::Points { points, radius, .. } = pipe.path else {
        panic!("points")
    };
    assert_eq!(points.len(), 4);
    assert_eq!(points[3].xyz.each_ref().map(|v| v.value()), [65., 55., 45.]);
    assert_eq!(radius.value(), 14.);
    l.capture("pipe-part");
    l.key(Key::Space, Modifiers::NONE);
    l.settle();
    assert!(l.frame.window.creates.sketch.pipe.active());
    l.key(Key::Escape, Modifiers::NONE);
    l.settle();
    assert!(!l.frame.window.creates.sketch.pipe.active());
    let options = Options {
        paper: ferritecad_jobs::drawing::Paper::A3,
        ..Options::default()
    };
    let sheet = Sheet::read(
        &doc,
        &options,
        ferritecad_occt::OcctKernel::new,
        &OperationContext::default(),
    )
    .expect("compose sheet");
    assert!(sheet.drawing.views.iter().all(|v| {
        v.strokes
            .iter()
            .any(|s| s.kind == LineKind::Center && s.points.len() > 2)
    }));
    assert!(sheet.page().labels.iter().any(|l| l.text == "Ø10"));
    l.frame.window.creates.sketch.sheet.create(options);
    l.sheet_ready();
    l.capture("pipe-sheet");
}
