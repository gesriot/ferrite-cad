// SPDX-License-Identifier: MIT
use super::*;
use crate::shortcuts::{Shortcut, Stroke};
use sketch_mode::tests::curve_edits;

impl Driver {
    pub fn click(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![button(at, true)]);
        self.frame(vec![button(at, false)]);
    }

    fn key(&mut self, key: Key) {
        self.frame(
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    modifiers: Modifiers::NONE,
                    pressed,
                    physical_key: None,
                    repeat: false,
                })
                .into(),
        );
    }

    fn command(&mut self, letter: &str) {
        let f = &mut self.lesson.frame;
        let w = &mut f.window;
        let stroke = Stroke {
            logical: &winit::keyboard::Key::Character(letter.into()),
            physical: winit::keyboard::PhysicalKey::Unidentified(
                winit::keyboard::NativeKeyCode::Unidentified,
            ),
            text: None,
            modifiers: Default::default(),
            claimed: f.ctx.egui_wants_keyboard_input(),
        };
        match stroke.resolve(
            &w.tabs,
            false,
            w.creates.sketch.viewport.active(),
            true,
            true,
            &w.sessions,
        ) {
            Some(Shortcut::Command(c)) => crate::ribbon::keys::send(&f.ctx, c),
            Some(Shortcut::Look(view)) => {
                w.input.handle(ViewportEvent::Look(view), false);
            }
            Some(Shortcut::View(crate::Requested::FrameScene)) => {
                let _ = frame_scene(&w.scene.visibility, &f.snapshot, &mut w.input);
            }
            _ => self.frame(vec![Event::Text(letter.into())]),
        }
    }

    fn pointer(&mut self, event: ViewportEvent) {
        let f = &mut self.lesson.frame;
        let w = &mut f.window;
        let editable = sketch_mode::input_editable(&w.creates, &w.sessions);
        let sketch = &mut w.creates.sketch;
        sketch
            .viewport
            .route(&mut w.input, event, false, editable, false);
        sketch.viewport.take_hover(&mut w.input);
        let Some((x, y)) = w.input.take_pick() else {
            return;
        };
        if sketch
            .viewport
            .take_click(&mut w.input, [x, y], false, editable)
            || !editable
        {
            return;
        }
        if sketch.shapes.active() {
            sketch.shapes.place(w.input.camera(), [x.into(), y.into()]);
            return;
        }
        let snapshot = &f.snapshot;
        let r = &mut self.lesson.renderer;
        let model = r.prepare(snapshot.clone()).expect("prepare pick");
        let hit = r
            .pointer_hit(
                &model,
                w.input.camera(),
                &w.scene.visibility,
                x.round() as u32,
                y.round() as u32,
                1.,
            )
            .expect("model pick");
        if let Some(picker) = sketch.shells.picker() {
            let current = w.sessions.export_source().map(|s| s.version());
            picker.click_at(
                &w.scene,
                snapshot,
                current,
                selection_at(
                    hit,
                    snapshot,
                    &w.scene.faces,
                    &w.scene.edges,
                    &w.scene.vertices,
                )
                .marked(),
                w.input.camera().pixel_ray([x.into(), y.into()]),
            );
            return;
        }
        if sketch.pipe.active() {
            sketch.pipe.click(
                &w.scene,
                snapshot,
                crate::select_other::Sample::from(hit).hovered(),
                None,
                false,
                pos2(x, y),
                w.input.camera(),
                1.,
            );
            return;
        }
        w.scene.selection = selection_at(
            hit,
            snapshot,
            &w.scene.faces,
            &w.scene.edges,
            &w.scene.vertices,
        );
        let nav = w.tabs.model_navigation(w.sessions.tab());
        nav.picture = true;
        if let Some(target) = &mut sketch.target {
            target.picture();
            return;
        }
        if let Some(source) = &w.scene.edit_source
            && let Ok(Some(row)) =
                commands::picked_row(source, &w.scene.selection, &w.scene.catalogue, snapshot)
        {
            commands::select_row(source, nav, row);
        }
    }

    fn pick(&mut self, at: Pos2, drag: Option<Key>) {
        crate::operation::leave_field(&self.lesson.frame.ctx);
        self.pointer(ViewportEvent::PointerMoved { x: at.x, y: at.y });
        self.pointer(ViewportEvent::PointerPressed(PointerButton::Primary));
        if let Some(key) = drag {
            self.pointer(ViewportEvent::PointerMoved {
                x: at.x + 19.,
                y: at.y - 15.,
            });
            self.key(key);
        }
        self.pointer(ViewportEvent::PointerReleased(PointerButton::Primary));
    }

    pub fn target(&self, op: &str) -> Option<Pos2> {
        let f = &self.lesson.frame;
        let w = &f.window;
        let coord = |s: &str| {
            s.split(',')
                .map(|v| v.parse::<f64>().expect("coordinate"))
                .collect::<Vec<_>>()
        };
        let at = if let Some(value) = op.strip_prefix('#') {
            let [x, y] = w
                .input
                .camera()
                .project_point(coord(value).try_into().expect("point"))?;
            w.input.region().window((x as f32, y as f32))
        } else if let Some(value) = op.strip_prefix(':') {
            if !w.creates.sketch.viewport.active() {
                return None;
            }
            let [x, y]: [f64; 2] = coord(value).try_into().expect("point");
            curve_edits::projected(
                &w.creates.sketch,
                &w.input,
                ferritecad_document::Point2::new(x, y).ok()?,
            )?
        } else {
            let lang = ferritecad_ui::Language::of(&f.ctx);
            let items = self.lesson.visible();
            if let Some(row) = op.strip_prefix('@') {
                let mut candidates = vec![row.to_owned()];
                if lang == ferritecad_ui::Language::Russian {
                    if let Some((prefix, rest)) = row.rsplit_once(' ')
                        && rest.bytes().all(|b| b.is_ascii_digit())
                    {
                        let ru = crate::language::phrases::object_prefix(lang, prefix);
                        if ru != prefix {
                            candidates.push(format!("{ru} {rest}"));
                        }
                    } else {
                        let ru = crate::language::phrases::object_prefix(lang, row);
                        if ru != row {
                            candidates.push(ru.to_owned());
                        }
                    }
                }
                return candidates.iter().find_map(|cand| {
                    items
                        .iter()
                        .find(|(t, r)| {
                            r.left() < 260. && r.top() > 80. && t.starts_with(cand.as_str())
                        })
                        .map(|(_, r)| r.center())
                });
            }
            if let Some(name) = op.strip_prefix('!') {
                let id = f
                    .ctx
                    .data(|d| d.get_temp(egui::Id::new(("command focus", name))))?;
                return f
                    .ctx
                    .read_response(id)
                    .filter(|r| r.interact_rect.is_positive())
                    .map(|r| r.interact_rect.center());
            }
            let label = op.trim_start_matches('+');
            let mut candidates = vec![label.to_owned()];
            if lang == ferritecad_ui::Language::Russian {
                let lookup_ru = |en: &str| -> Option<&'static str> {
                    match en {
                        "Vertical cut" => Some("Вертикальный разрез"),
                        "Horizontal cut" => Some("Горизонтальный разрез"),
                        "Tolerance…" => Some("Допуск…"),
                        _ => crate::language::ru::CATALOG
                            .binary_search_by_key(&en, |&(k, _)| k)
                            .ok()
                            .map(|i| crate::language::ru::CATALOG[i].1)
                            .or_else(|| ferritecad_ui::i18n::try_lookup(en)),
                    }
                };
                if let Some(ru) = lookup_ru(label) {
                    candidates.push(ru.to_owned());
                }
                if let Some(rest) = label.strip_prefix("Sheet ") {
                    candidates.push(format!("Лист {rest}"));
                }
                for suffix in [" (mm):", " (mm)", " (deg):", " (deg)", ":"] {
                    if let Some(base) = label.strip_suffix(suffix)
                        && let Some(ru) = lookup_ru(base)
                    {
                        candidates.push(format!("{ru}{suffix}"));
                    }
                }
            }
            let at = candidates
                .iter()
                .find_map(|cand| items.iter().rev().find(|(t, _)| *t == cand.as_str()))?
                .1;
            return Some(if op.starts_with('+') {
                at.right_center() + vec2(18., 0.)
            } else {
                at.center()
            });
        };
        w.input.region().contains(at).then_some(pos2(at.0, at.1))
    }

    pub fn act(&mut self, op: &str) -> bool {
        let w = &self.lesson.frame.window;
        if self.confirmation.is_some() {
            if let Some(p) = self.target("Cancel") {
                self.click(p)
            }
            return true;
        }
        match op {
            "file" => {
                let path = Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../fixtures/step/canonical/01-single-part.step");
                self.frame(vec![Event::Text(path.to_str().expect("STEP").into())]);
            }
            "sheet" => self
                .lesson
                .frame
                .window
                .creates
                .sketch
                .sheet
                .create(Default::default()),
            "switch" => {
                let Some((id, ..)) = w.tabs.labels(&w.sessions).into_iter().find(|t| !t.3) else {
                    return false;
                };
                self.switch(id)
            }
            "delete-drag" | "escape-drag" | "enter-drag" => {
                let key = match op {
                    "delete-drag" => Key::Delete,
                    "escape-drag" => Key::Escape,
                    _ => Key::Enter,
                };
                if let Some((curves, ..)) = curve_edits::state(&w.creates.sketch)
                    && let Some((_, p)) = curves.iter().flat_map(sketch_mode::handles).next()
                {
                    let Some((x, y)) = curve_edits::projected(&w.creates.sketch, &w.input, p)
                        .filter(|&at| w.input.region().contains(at))
                    else {
                        return false;
                    };
                    self.pick(pos2(x, y), Some(key));
                } else if w.creates.sketch.sheet.active
                    && let Some(paper) = w.creates.sketch.sheet.paper
                {
                    let from = self.target("60").unwrap_or(paper.center());
                    let to = from + vec2(24., 12.);
                    self.frame(vec![Event::PointerMoved(from)]);
                    self.frame(vec![button(from, true)]);
                    self.frame(vec![Event::PointerMoved(to)]);
                    self.key(key);
                    self.frame(vec![button(to, false)]);
                } else {
                    return false;
                }
            }
            _ if op.starts_with("double ") => {
                let Some(at) = self.target(&op[7..]) else {
                    return false;
                };
                self.click(at);
                self.click(at);
            }
            _ if op.starts_with("at ") || op.starts_with("pick ") || op.starts_with("twice ") => {
                let mut words = op.split_whitespace();
                let kind = words.next();
                let mut number = || {
                    words
                        .next()
                        .expect("coordinate")
                        .parse::<f32>()
                        .expect("number")
                };
                let at = pos2(number(), number());
                if kind == Some("pick") {
                    self.pick(at, None)
                } else {
                    self.click(at);
                    if kind == Some("twice") {
                        self.click(at)
                    }
                }
            }
            "2v" | "3v" | "4v" | "5v" => self.command(&op[..1]),
            "save" | "copy" => self.save(op == "copy"),
            "open" | "reopen" => self.open(op == "reopen"),
            "close" => self.close(self.lesson.frame.window.sessions.tab()),
            "undo" | "redo" => self.history(op == "undo"),
            "resize" | "wide" | "compact" | "small" | "narrow" | "short" => {
                self.size = match op {
                    "wide" => SIZE,
                    "compact" => (768, 512),
                    "narrow" => (512, 384),
                    "short" => (768, 340),
                    "small" => (640, 480),
                    _ => (960, 600),
                };
                self.lesson
                    .frame
                    .window
                    .input
                    .resize(self.size.0, self.size.1);
            }
            "Escape" | "Tab" | "Enter" | "Delete" | "Backspace" => {
                self.key(Key::from_name(op).expect("key"))
            }
            _ if op.starts_with('=') => self.frame(vec![Event::Text(op[1..].into())]),
            _ if op.len() == 1 && (op.as_bytes()[0].is_ascii_lowercase() || op == "7") => {
                self.command(op)
            }
            _ => {
                let Some(at) = self.target(op) else {
                    return self.feature(op);
                };
                if op.starts_with(['#', ':']) {
                    self.pick(at, None)
                } else {
                    self.click(at)
                }
            }
        }
        true
    }
}
