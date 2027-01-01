// SPDX-License-Identifier: MIT
use super::*;
use crate::dialogs::Action;
use ferritecad_document::Document;

impl Lesson {
    fn parameter_step(&mut self, label: &str) {
        self.settle();
        let at = self.rect(label).center();
        self.send(vec![Event::PointerMoved(at)]);
        self.send(vec![button(at, true)]);
        let answer = self.compose(vec![button(at, false)], SIZE, None);
        let request = answer.chosen.parameter.expect("parameter action");
        let change = if label == "Add parameter" {
            request.add_change()
        } else {
            request.size_change()
        };
        let source = self.frame.window.scene.edit_source.as_ref().expect("part");
        self.frame.publish(source.version, vec![change]);
        self.settle();
    }

    fn sizes_path(&mut self, label: &str, action: Action, path: &Path) {
        self.settle();
        self.click(self.rect(label));
        let w = &mut self.frame.window;
        let editor = &mut w.creates.sketch.parameters;
        let picker = editor.take_picker().expect("file chooser");
        assert_eq!(picker.action, action);
        editor.chosen_file(
            picker,
            path.to_owned(),
            &w.sessions,
            ferritecad_ui::Language::English,
        );
        self.settle();
    }

    fn await_sizes(&mut self, text: &str) {
        let start = Instant::now();
        loop {
            self.send(vec![]);
            if self.visible().iter().any(|(t, _)| t.contains(text)) {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(30),
                "waiting for {text}: {:?}",
                self.visible()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        self.settle();
    }

    fn review_stl(&mut self, folder: &Path, review_subset: bool) {
        self.click(self.rect("Export sizes…"));
        self.settle();
        for label in ["STL", "3MF", "STEP", "Drawing PDF"] {
            self.rect(label);
        }
        self.sizes_path("Choose folder…", Action::SizeFolder, folder);
        if review_subset {
            self.rect("4 selected");
            self.click(self.rect("None"));
            self.settle();
            self.rect("0 selected");
            self.click(self.rect("Slim"));
            self.settle();
            self.rect("1 selected");
            self.capture("sizes-selection");
            self.click(self.rect("Review files"));
            self.await_sizes("New · Mount-Slim.stl");
            assert!(!self.visible().iter().any(|(s, _)| s.contains("Tall.stl")));
            self.click(self.rect("Back"));
            self.settle();
            self.click(self.rect("All"));
            self.settle();
            self.rect("4 selected");
        }
        self.click(self.rect("Review files"));
        self.await_sizes("New ·");
    }
}

#[test]
fn part_sizes_window_csv_review_check_export_and_remove() {
    let Some(mut l) = Lesson::new() else { return };
    let root = l.files.path().to_owned();
    let path = root.join("Mount.fcad");
    let mut doc = Document::create(&path).expect("document");
    let plate = ferritecad_fixtures::result_sets::plate(&mut doc).expect("plate");
    doc.close().expect("close");
    l.frame = WindowFrame::open(&path);
    l.frame.window.input.resize(SIZE.0, SIZE.1);
    l.frame.ctx.set_theme(egui::Theme::Light);
    l.settle();
    let w = &mut l.frame.window;
    w.creates
        .sketch
        .parameters
        .begin(w.scene.edit_source.as_ref().expect("part"));
    l.settle();
    l.rect("Add a parameter first to create a size table.");
    assert!(
        !l.visible()
            .iter()
            .any(|(s, _)| *s == "Create sizes from parameters")
    );
    for (label, text) in [("New name", "depth"), ("New expression", "10 mm")] {
        let r = l.rect(label);
        l.click(Rect::from_center_size(
            egui::pos2(r.left() + 30., r.bottom() + 12.),
            egui::Vec2::splat(2.),
        ));
        l.send(vec![Event::Text(text.into())]);
    }
    l.parameter_step("Add parameter");
    let version = l
        .frame
        .window
        .scene
        .edit_source
        .as_ref()
        .expect("part")
        .version;
    l.frame.publish(
        version,
        vec![EditChange::SetExpressionText {
            object: plate.base,
            slot: ExpressionSlot::ExtrudeDistance,
            source: "depth".into(),
        }],
    );
    l.parameter_step("Create sizes from parameters");
    let csv = root.join("sizes.csv");
    l.sizes_path("Save CSV…", Action::SaveCsv, &csv);
    l.await_sizes("Saved ");
    assert_eq!(
        fs::read_to_string(&csv).expect("CSV"),
        "Size,depth\r\nSize 1,\r\n"
    );
    fs::write(&csv, "Size,depth\nSlim,5\nTall,50 deg").expect("invalid");
    l.sizes_path("Load CSV…", Action::LoadCsv, &csv);
    l.await_sizes("row 3, column 2");
    assert!(
        l.visible()
            .iter()
            .any(|(s, _)| s.contains("size ‘Tall’, depth:") && !s.contains("invalid input"))
    );
    l.capture("sizes-input-error");
    fs::write(
        &csv,
        "\u{feff}Size;depth\r\nSlim;2,5\r\nMedium;5\r\nStandard;\r\nTall;16\r\n;\r\n\r\n",
    )
    .expect("spreadsheet");
    l.sizes_path("Load CSV…", Action::LoadCsv, &csv);
    l.await_sizes("Review CSV");
    l.rect("New (4)");
    l.rect("Removed (1)");
    l.rect("Changed (0)");
    l.capture("sizes-review");
    l.parameter_step("Apply CSV");
    l.click(l.rect("Check all"));
    l.await_sizes("6000.00 mm³");
    l.capture("sizes-checked");
    let out = root.join("prints");
    fs::create_dir(&out).expect("folder");
    l.review_stl(&out, true);
    assert_eq!(fs::read_dir(&out).expect("preflight").count(), 0);
    l.capture("sizes-files");
    l.click(l.rect("Export files"));
    l.await_sizes("4 saved · 0 failed");
    l.rect("Show folder");
    for (name, depth) in [
        ("Slim", 2.5),
        ("Medium", 5.),
        ("Standard", 10.),
        ("Tall", 16.),
    ] {
        let bytes = fs::read(out.join(format!("Mount-{name}.stl"))).expect("STL");
        let (_, volume) = crate::feature_tests::read_stl(&bytes);
        let expected = 60. * 40. * depth;
        assert!(
            (volume - expected).abs() <= expected * 1e-7,
            "{name}: {volume}"
        );
        eprintln!("Mount-{name}.stl {volume} mm³ (expected {expected})");
    }
    l.click(l.rect("Done"));
    fs::write(&csv, "Size,depth\nSlim,3\nBroken,-2\nTall,16").expect("broken row");
    l.sizes_path("Load CSV…", Action::LoadCsv, &csv);
    l.await_sizes("Review CSV");
    l.rect("New (1)");
    l.rect("Removed (2)");
    l.rect("Changed (1)");
    l.capture("sizes-changes");
    l.parameter_step("Apply CSV");
    l.review_stl(&out, false);
    l.rect("Replace · Mount-Slim.stl");
    l.rect("Replace · Mount-Tall.stl");
    l.capture("sizes-replace");
    l.click(l.rect("Replace and export"));
    l.await_sizes("2 saved · 1 failed");
    assert!(
        l.visible()
            .iter()
            .any(|(s, _)| s.matches("Broken").count() == 1 && s.to_lowercase().contains("extrud"))
    );
    assert!(!out.join("Mount-Broken.stl").exists());
    l.capture("sizes-failure");
    l.click(l.rect("Done"));
    let before = l
        .frame
        .window
        .scene
        .edit_source
        .as_ref()
        .expect("part")
        .version;
    l.parameter_step("Remove table");
    let part = l.frame.window.scene.edit_source.as_ref().expect("part");
    assert!(part.sizes.is_none());
    assert_eq!(
        part.expression_slot(plate.base, ExpressionSlot::ExtrudeDistance)
            .expect("depth")
            .expression
            .value(),
        3.
    );
    l.click(l.rect("Close"));
    l.settle();
    l.click(l.rect("Undo"));
    l.settle();
    assert_eq!(
        l.frame
            .window
            .scene
            .edit_source
            .as_ref()
            .expect("restored")
            .version,
        before
    );
}
