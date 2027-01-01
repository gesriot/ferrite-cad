// SPDX-License-Identifier: MIT
use crate::commands;
use crate::sessions::tests::tabs::Window;

pub(crate) struct Ui {
    pub(crate) preview: Option<crate::sessions::preview::Request>,
    pub(crate) ctx: egui::Context,
    pub(crate) picture: Option<std::sync::Arc<ferritecad_viewport::RenderSnapshot>>,
    pub(crate) menu: Option<commands::Menu>,
    confirmation: Option<commands::Confirmation>,
    pub(crate) size: egui::Vec2,
}

impl Ui {
    pub(crate) fn new(window: &mut Window) -> Self {
        let mut result = Self {
            preview: None,
            ctx: egui::Context::default(),
            picture: None,
            menu: None,
            confirmation: None,
            size: egui::vec2(988., 768.),
        };
        // An ordinary open form uses the viewport laid out before its opening click.
        let editor = std::mem::take(&mut window.creates.sketch.viewport);
        result.settle(window);
        window.creates.sketch.viewport = editor;
        result
    }

    pub(crate) fn frame(
        &mut self,
        w: &mut Window,
        events: Vec<egui::Event>,
    ) -> (egui::FullOutput, commands::Chosen) {
        let available = commands::availability(
            &w.creates,
            &w.sessions,
            &w.tabs,
            &crate::Loads::default(),
            &crate::exports::Exports::default(),
            &w.input,
            self.confirmation.is_some(),
        );
        let apply = crate::numeric::can_apply(
            &w.creates,
            &crate::Loads::default(),
            &crate::exports::Exports::default(),
            &w.sessions,
        );
        let fillet = crate::numeric::can_add_fillet(
            &w.creates,
            &Default::default(),
            &Default::default(),
            &w.sessions,
        );
        w.creates.sketch.fillets.set_add(fillet);
        w.creates.sketch.set_model_apply(apply);
        let tab = w.sessions.tab().key();
        let creating = w.creates.running() || w.sessions.busy();
        let (form, sketch) = w.creates.forms();
        let identities: Vec<_> = w.scene.catalogue.iter().map(crate::identity_of).collect();
        let definitions: Vec<_> = w
            .scene
            .catalogue
            .iter()
            .zip(&identities)
            .map(|(entry, id)| crate::describe(entry, id))
            .collect();
        let mut view = crate::workspace::View {
            activity: ferritecad_ui::Activity::default(),
            sections: crate::Sections {
                recent: &[],
                path_entry: None,
                dialog_failure: None,
                sketch,
                creating,
                stl_form: None,
                can_edit: false,
                document_outcome: w.sessions.outcome(),
                export: None,
                replacing: None,
                form,
                open_over_new: None,
                closing_form: false,
                close_form: None,
                quit_new: None,
                created: None,
                reopen: Default::default(),
                recovery: Default::default(),
                checkpoints: None,
                tabs: ferritecad_ui::TabStrip {
                    tabs: &[],
                    available: Ok(()),
                },
                forms_scope: tab,
                model: Some((tab, w.tabs.model_navigation(w.sessions.tab()))),
                model_confirmation: self.confirmation.as_ref(),
                model_menu: &mut self.menu,
                model_available: available,
            },
            scene: crate::workspace::Scene {
                document: w.scene.document.as_deref(),
                sketches: Some(&w.scene.sketches),
                pick: self
                    .picture
                    .as_deref()
                    .map(|snapshot| {
                        commands::bar::Pick::read(&w.scene.selection, &w.scene.catalogue, snapshot)
                    })
                    .unwrap_or_default(),
                edit_source: w.scene.edit_source.as_ref(),
                definitions: &definitions,
                chosen_row: None,
                offers: &[],
                selection_names: &[],
                described: None,
                solves: &[],
            },
        };
        let mut answers = crate::workspace::Answers::default();
        let mut output = self.ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, self.size)),
                events,
                ..Default::default()
            },
            |ui| {
                answers = crate::workspace::compose(ui, &mut view);
                if let Err(reason) = view
                    .sections
                    .sketch
                    .step
                    .offer(ui.ctx(), view.scene.edit_source)
                {
                    answers.chosen.tool_refusal = Some(reason);
                }
            },
        );
        output.textures_delta.clear();
        self.preview = answers.preview;
        (output, answers.chosen)
    }

    pub(super) fn paint(
        &self,
        editor: &mut super::Editor,
        camera: &ferritecad_viewport::Camera,
        region: ferritecad_viewport::PixelRect,
    ) -> egui::FullOutput {
        let mut output = self.ctx.run_ui(egui::RawInput::default(), |ui| {
            editor.paint(ui.ctx(), camera, region)
        });
        output.textures_delta.clear();
        output
    }

    pub(super) fn wait_for_solve(&mut self, w: &mut Window) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while w
            .creates
            .sketch
            .viewport
            .draft
            .as_ref()
            .is_some_and(|d| d.busy())
        {
            assert!(
                std::time::Instant::now() < deadline,
                "sketch solve timed out"
            );
            self.frame(w, vec![]);
        }
    }

    pub(crate) fn settle(&mut self, w: &mut Window) -> egui::FullOutput {
        for _ in 0..3 {
            self.frame(w, vec![]);
        }
        self.frame(w, vec![]).0
    }

    pub(crate) fn command_rect(&self, label: &str) -> egui::Rect {
        self.ctx
            .data(|d| d.get_temp(egui::Id::new(("top button", label))))
            .expect("command in strip")
    }

    pub(crate) fn press(&mut self, w: &mut Window, label: &str, last: bool) -> commands::Chosen {
        if w.creates.sketch.viewport.active() {
            let group = match label {
                "Center arc" | "Tangent arc" => Some("3-point arc"),
                "Ellipse" | "2-point circle" | "3-point circle" | "2 tangents" | "3 tangents" => {
                    Some("Circle")
                }
                "Centerline" | "Midpoint line" => Some("Line"),
                "Center rectangle" | "3-point rectangle" => Some("Rectangle"),
                _ => None,
            };
            if let Some(group) = group {
                self.settle(w);
                let arrow = self.command_rect(group).right_top() + egui::vec2(-5., 6.);
                self.frame(w, clicks(arrow));
            }
        }
        let output = self.settle(w);
        let sketch = w.creates.sketch.viewport.active();
        let has_text = text(&output).iter().any(|s| s == label);
        let at = if (!has_text && (sketch || label.ends_with('…')))
            || (sketch && (matches!(label, "Undo" | "Redo") || (last && label == "Construction")))
        {
            self.command_rect(label)
        } else {
            rect(&output, label, last)
        }
        .center();
        self.frame(w, clicks(at)).1
    }

    pub(crate) fn type_value(&mut self, w: &mut Window, before: &str, value: &str) {
        self.press(w, before, true);
        self.frame(
            w,
            vec![
                key(egui::Key::A, egui::Modifiers::COMMAND),
                egui::Event::Text(value.into()),
            ],
        );
    }

    /// Focus the Value box by its label, including when the box contains only whitespace.
    pub(super) fn replace_dimension_text(&mut self, w: &mut Window, value: &str) {
        let out = self.settle(w);
        let value_label = text(&out)
            .into_iter()
            .find(|t| t.starts_with("Value ("))
            .expect("dimension with its unit");
        let label = rect(&out, &value_label, true);
        self.frame(w, clicks(egui::pos2(label.right() + 18., label.center().y)));
        self.frame(w, vec![key(egui::Key::A, egui::Modifiers::COMMAND)]);
        self.key(w, egui::Key::Backspace);
        self.frame(w, vec![egui::Event::Text(value.into())]);
    }

    pub(crate) fn type_beside(&mut self, w: &mut Window, label: &str, value: &str) {
        let out = self.settle(w);
        let label = rect(&out, label, true);
        self.frame(w, clicks(egui::pos2(label.right() + 18., label.center().y)));
        self.frame(w, vec![egui::Event::Text(value.into())]);
    }

    pub(crate) fn key(&mut self, w: &mut Window, key: egui::Key) {
        self.frame(w, vec![self::key(key, egui::Modifiers::NONE)]);
    }
}

fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

pub(crate) fn clicks(at: egui::Pos2) -> Vec<egui::Event> {
    vec![
        egui::Event::PointerMoved(at),
        egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: Default::default(),
        },
        egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: Default::default(),
        },
    ]
}

pub(crate) fn rect(output: &egui::FullOutput, words: &str, last: bool) -> egui::Rect {
    let matches: Vec<_> = output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) if text.galley.text() == words => {
                Some(text.visual_bounding_rect())
            }
            _ => None,
        })
        .collect();
    *if last {
        matches.last()
    } else {
        matches.first()
    }
    .unwrap_or_else(|| panic!("missing visible text {words}"))
}

pub(crate) fn text(output: &egui::FullOutput) -> Vec<String> {
    output
        .shapes
        .iter()
        .filter_map(|shape| match &shape.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}
