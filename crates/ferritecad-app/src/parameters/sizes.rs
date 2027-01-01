// SPDX-License-Identifier: MIT
//! Draft cells and check results are tab-local. Only the edit owner can
//! replace the accepted row or the picture.
use super::{DocumentVersion, EditChange, Field, Request, Source};
use egui::{Key, Modifiers, Ui};
use ferritecad_document::{ObjectKind, ObjectPayload, SizeTable};
use ferritecad_jobs::sizes::SizeCheck;
mod files;
pub(crate) use files::Picker;

#[derive(Default, Debug)]
pub(super) struct Sizes {
    draft: Option<SizeTable>,
    version: Option<DocumentVersion>,
    checks: Vec<SizeCheck>,
    pub(super) files: files::Files,
    pub(super) message: String,
}

impl Sizes {
    pub(super) fn sync(&mut self, source: &Source) {
        if self.version != Some(source.version) {
            self.files = Default::default();
            let switched = self
                .draft
                .as_ref()
                .zip(source.sizes.as_ref())
                .is_some_and(|(a, b)| {
                    a.id == b.id
                        && a.active != b.active
                        && a.columns == b.columns
                        && a.rows == b.rows
                });
            if !switched {
                self.checks.clear();
            }
            self.draft = source.sizes.clone();
            self.version = Some(source.version);
            self.message.clear();
        }
    }

    pub(super) fn dirty(&self, source: &Source) -> bool {
        self.version == Some(source.version) && (self.draft != source.sizes || self.files.active())
    }

    pub(super) fn selector(&self, ui: &mut Ui, source: &Source, enabled: bool) -> Option<Request> {
        let table = source.sizes.as_ref()?;
        let mut selected = None;
        ui.add_enabled_ui(enabled && !self.dirty(source), |ui| {
            egui::ComboBox::from_id_salt(("part size", table.id))
                .selected_text(&table.active)
                .width(92.)
                .show_ui(ui, |ui| {
                    for row in &table.rows {
                        let same = row.name == table.active;
                        let error = self
                            .checks
                            .iter()
                            .find(|c| c.name == row.name)
                            .and_then(|c| c.result.as_ref().err());
                        let label = if error.is_some() {
                            format!("⚠ {}", row.name)
                        } else {
                            row.name.clone()
                        };
                        let choice = ui.selectable_label(same, label);
                        if choice.clicked() && !same {
                            selected = table.selected(&row.name).ok().map(|change| Request {
                                field: Field::Sizes,
                                expected: source.version,
                                change,
                            });
                        }
                        if let Some(reason) = error {
                            choice.on_hover_text(
                                crate::language::messages::diagnostic(
                                    ferritecad_ui::Language::from_ui(ui),
                                    reason,
                                )
                                .as_ref(),
                            );
                        }
                    }
                })
                .response
                .on_hover_text(crate::language::tr!(
                    ferritecad_ui::Language::from_ui(ui),
                    "Active size"
                ));
        });
        selected
    }

    pub(super) fn draw(&mut self, ui: &mut Ui, source: &Source, tab: u64) -> Option<Request> {
        let lang = ferritecad_ui::Language::from_ui(ui);
        self.sync(source);
        let request = |t: SizeTable| Request {
            expected: source.version,
            field: Field::Sizes,
            change: EditChange::SetSizes(Box::new(t)),
        };
        if self.files.active() {
            let action = self.files.draw(ui, source, tab, &mut self.message);
            if !self.message.is_empty() {
                ui.label(
                    crate::language::messages::diagnostic(
                        ferritecad_ui::Language::from_ui(ui),
                        &self.message,
                    )
                    .as_ref(),
                );
            }
            return action;
        }
        if self.draft.is_none()
            && !source
                .objects
                .iter()
                .any(|o| matches!(o.payload, ObjectPayload::Parameter(_)))
        {
            ui.weak(crate::language::tr!(
                lang,
                "Add a parameter first to create a size table."
            ));
            return None;
        }
        let Some(table) = &mut self.draft else {
            let first = crate::language::phrases::size_row_name(lang, 1);
            let action = ui
                .button(crate::language::tr!(lang, "Create sizes from parameters"))
                .clicked()
                .then(|| request(SizeTable::from_parameters(&source.objects, &first)));
            self.files.controls(ui, source, tab, &mut self.message);
            if !self.message.is_empty() {
                ui.label(
                    crate::language::messages::diagnostic(
                        ferritecad_ui::Language::from_ui(ui),
                        &self.message,
                    )
                    .as_ref(),
                );
            }
            return action;
        };
        let dirty = Some(&*table) != source.sizes.as_ref();
        ui.horizontal(|ui| {
            ui.heading(crate::language::tr!(lang, "Sizes"));
            ui.menu_button(crate::language::tr!(lang, "Add column"), |ui| {
                let mut count = 0;
                for o in &source.objects {
                    if table.column(o.id).is_some() {
                        continue;
                    }
                    let text = match &o.payload {
                        ObjectPayload::Parameter(p) => p.name.clone(),
                        p if p.kind().is_some_and(ObjectKind::is_feature) => match lang {
                            ferritecad_ui::Language::English => {
                                format!("{} enabled", source.object_name(o.id))
                            }
                            ferritecad_ui::Language::Russian => {
                                format!("{} (вкл.)", source.object_name(o.id))
                            }
                        },
                        _ => continue,
                    };
                    count += 1;
                    if ui.button(text).clicked() {
                        if let Err(e) = table.add_column(o) {
                            self.message = e.to_string();
                        }
                        ui.close();
                    }
                }
                if count == 0 {
                    ui.label(crate::language::tr!(
                        lang,
                        "All parameters and features are included."
                    ));
                }
            });
            if ui
                .add_enabled(
                    !dirty,
                    egui::Button::new(
                        ferritecad_ui::Text::new("Check all", "Проверить все").get(lang),
                    ),
                )
                .on_disabled_hover_text(crate::language::tr!(lang, "Apply the table first."))
                .clicked()
            {
                self.message.clear();
                self.files.check();
                ui.ctx().request_repaint();
            }
        });
        let file_action = ui
            .add_enabled_ui(!dirty, |ui| {
                self.files.controls(ui, source, tab, &mut self.message)
            })
            .inner;
        ui.weak(crate::language::tr!(
            lang,
            "Blank cells use the original input. Use true or false for Enabled."
        ));
        if !ferritecad_eval::solver_available()
            && source.objects.iter().any(
                |o| matches!(&o.payload, ObjectPayload::Sketch(s) if !s.constraints.is_empty()),
            )
        {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                ferritecad_ui::Text::new(
                    "Rebuilding constrained sketches needs a build with PlaneGCS.",
                    "Для перестроения эскизов с ограничениями нужна сборка с PlaneGCS.",
                )
                .get(lang),
            );
        }
        let mut selected = None;
        let checks = if dirty { &[][..] } else { &self.checks };
        egui::ScrollArea::both()
            .id_salt("size cells")
            .max_height(220.)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                selected = grid(ui, source, table, checks, &mut self.message, tab);
            });
        if !self.message.is_empty() {
            ui.label(
                crate::language::messages::diagnostic(
                    ferritecad_ui::Language::from_ui(ui),
                    &self.message,
                )
                .as_ref(),
            );
        }
        let mut action = None;
        ui.horizontal(|ui| {
            if ui
                .add_enabled(
                    Some(&*table) != source.sizes.as_ref(),
                    egui::Button::new(
                        ferritecad_ui::Text::new("Apply sizes", "Применить размеры").get(lang),
                    ),
                )
                .clicked()
            {
                action = Some(request(table.clone()));
            }
            if ui
                .add_enabled(
                    dirty,
                    egui::Button::new(
                        ferritecad_ui::Text::new("Discard changes", "Сбросить изменения").get(lang),
                    ),
                )
                .clicked()
            {
                table.clone_from(source.sizes.as_ref().expect("editing an existing table"));
                self.message.clear();
            }
            ui.weak(size_count(table.rows.len(), lang));
        });
        file_action.or(action).or_else(|| selected.map(request))
    }
}

fn navigation(
    input: &mut egui::InputState,
    [r, c]: [usize; 2],
    [height, width]: [usize; 2],
    cursor: Option<egui::text::CCursorRange>,
    length: usize,
) -> Option<[usize; 2]> {
    for (key, modifiers, dr, dc) in [
        (Key::Tab, Modifiers::SHIFT, 0, -1),
        (Key::Tab, Modifiers::NONE, 0, 1),
        (Key::Enter, Modifiers::NONE, 1, 0),
        (Key::ArrowUp, Modifiers::NONE, -1, 0),
        (Key::ArrowDown, Modifiers::NONE, 1, 0),
        (Key::ArrowLeft, Modifiers::NONE, 0, -1),
        (Key::ArrowRight, Modifiers::NONE, 0, 1),
    ] {
        if matches!(key, Key::ArrowLeft | Key::ArrowRight) {
            let selection = cursor.map_or(length..length, |s| {
                let r = s.as_sorted_char_range();
                r.start.0..r.end.0
            });
            let whole = selection == (0..length);
            let edge = if key == Key::ArrowLeft { 0 } else { length };
            if !whole && (!selection.is_empty() || selection.start != edge) {
                continue;
            }
        }
        if input.consume_key(modifiers, key) {
            if key == Key::Tab {
                let n = (r * width + c)
                    .saturating_add_signed(dc)
                    .min(height * width - 1);
                return Some([n / width, n % width]);
            }
            return Some([
                r.saturating_add_signed(dr).min(height - 1),
                c.saturating_add_signed(dc).min(width - 1),
            ]);
        }
    }
    None
}

fn size_count(count: usize, lang: ferritecad_ui::Language) -> String {
    match lang {
        ferritecad_ui::Language::English => {
            if count == 1 {
                "1 size".into()
            } else {
                format!("{count} sizes")
            }
        }
        ferritecad_ui::Language::Russian => match ferritecad_ui::plural_ru(count as u64) {
            ferritecad_ui::PluralRu::One => format!("{count} размер"),
            ferritecad_ui::PluralRu::Few => format!("{count} размера"),
            ferritecad_ui::PluralRu::Many => format!("{count} размеров"),
        },
    }
}

fn result(ui: &mut Ui, check: Option<&SizeCheck>) {
    let lang = ferritecad_ui::Language::from_ui(ui);
    match check.map(|c| &c.result) {
        Some(Ok(f)) => {
            let [x, y, z] = f.bounds_mm.map(|[a, b]| b - a);
            let unit = ferritecad_types::Unit::Millimeter;
            ui.label(format!(
                "{:.2} {unit}³ · {x:.2} × {y:.2} × {z:.2} {unit}",
                f.volume_mm3
            ));
        }
        Some(Err(e)) => {
            ui.colored_label(
                ui.visuals().error_fg_color,
                crate::language::tr!(lang, "⚠ Failed"),
            )
            .on_hover_text(crate::language::messages::diagnostic(lang, e).as_ref());
        }
        None => {
            ui.weak("–");
        }
    }
}

fn grid(
    ui: &mut Ui,
    source: &Source,
    t: &mut SizeTable,
    checks: &[SizeCheck],
    message: &mut String,
    tab: u64,
) -> Option<SizeTable> {
    let lang = ferritecad_ui::Language::from_ui(ui);
    let mut copy = None;
    let mut remove = None;
    let mut remove_column = None;
    let mut choose = None;
    let active = t
        .rows
        .iter()
        .position(|row| row.name == t.active)
        .unwrap_or(0);
    let shape = [t.rows.len(), t.columns.len() + 1];
    let table_id = t.id;
    let cell_id = |r: usize, c: usize| egui::Id::new(("size cell", tab, table_id, r, c));
    // Handle a rectangular paste before a single-line editor consumes it.
    // Cancel egui's spatial navigation when the grid owns the keystroke.
    let mut focus = None;
    if ui.is_enabled()
        && let Some(id) = ui.memory(|m| m.focused())
        && let Some([r, c]) = (0..shape[0])
            .flat_map(|r| (0..shape[1]).map(move |c| [r, c]))
            .find(|&[r, c]| cell_id(r, c) == id)
    {
        let cursor =
            egui::TextEdit::load_state(ui.ctx(), id).and_then(|state| state.cursor.char_range());
        let length = cell_text(t, r, c).chars().count();
        ui.input_mut(|input| {
            if let Some(i) = input.events.iter().position(
                |e| matches!(e, egui::Event::Paste(text) if text.contains(['\n','\t','\r'])),
            ) && let egui::Event::Paste(text) = input.events.remove(i)
            {
                *message = paste_cells(t, r, c, &text, lang).err().unwrap_or_default();
            }
            focus = navigation(input, [r, c], shape, cursor, length);
        });
        if focus.is_some() {
            ui.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
        }
    }
    egui::Grid::new(("sizes", t.id))
        .striped(true)
        .spacing([6., 4.])
        .show(ui, |ui| {
            ui.strong(crate::language::tr!(lang, "Use"));
            ui.strong(ferritecad_ui::Text::new("Size", "Размер").get(lang));
            ui.strong(crate::language::tr!(lang, "Rows"));
            for (i, &id) in t.columns.iter().enumerate() {
                ui.horizontal(|ui| {
                    let title = super::parameter(source, id)
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| match lang {
                            ferritecad_ui::Language::English => {
                                format!("{} enabled", source.object_name(id))
                            }
                            ferritecad_ui::Language::Russian => {
                                format!("{} (вкл.)", source.object_name(id))
                            }
                        });
                    let orig_prefix =
                        ferritecad_ui::Text::new("Original input", "Исходное значение").get(lang);
                    ui.strong(title)
                        .on_hover_text(format!("{orig_prefix}: {}", t.base(i).unwrap_or_default()));
                    if ui
                        .small_button("×")
                        .on_hover_text(crate::language::tr!(
                            lang,
                            "Remove column and restore original input"
                        ))
                        .clicked()
                    {
                        remove_column = Some(i);
                    }
                });
            }
            ui.strong(crate::language::tr!(lang, "Check"));
            ui.end_row();
            for r in 0..shape[0] {
                ui.push_id(r, |ui| {
                    if ui
                        .radio(r == active, "")
                        .on_hover_text(crate::language::tr!(
                            lang,
                            "Apply the table and use this size"
                        ))
                        .clicked()
                    {
                        choose = Some(r);
                    }
                });
                for c in 0..shape[1] {
                    let hint = c
                        .checked_sub(1)
                        .and_then(|i| t.base(i))
                        .unwrap_or_default()
                        .to_owned();
                    let text = if c == 0 {
                        &mut t.rows[r].name
                    } else {
                        &mut t.rows[r].cells[c - 1]
                    };
                    let editor = egui::TextEdit::singleline(text)
                        .id(cell_id(r, c))
                        .hint_text(hint)
                        .lock_focus(true);
                    let response = ui.add_sized([108., 21.], editor);
                    if c == 0 {
                        ui.horizontal(|ui| {
                            if ui
                                .small_button(crate::language::tr!(lang, "Copy"))
                                .on_hover_text(crate::language::tr!(
                                    lang,
                                    "Add a copy below this row"
                                ))
                                .clicked()
                            {
                                copy = Some(r);
                            }
                            if ui
                                .add_enabled(
                                    shape[0] > 1 && r != active,
                                    egui::Button::new("−").small(),
                                )
                                .on_hover_text(crate::language::tr!(lang, "Remove row"))
                                .clicked()
                            {
                                remove = Some(r);
                            }
                        });
                    }
                    if response.gained_focus() && !response.changed() {
                        select_cell(ui, cell_id(r, c), text);
                    }
                    if response.gained_focus() || focus == Some([r, c]) {
                        response.scroll_to_me(None);
                    }
                    if c > 0 && response.changed() && text.contains(',') {
                        *text = text.replace(',', ".");
                    }
                }
                result(ui, checks.get(r));
                ui.end_row();
            }
        });
    if let Some([r, c]) = focus {
        select_cell(ui, cell_id(r, c), cell_text(t, r, c));
    }
    t.active = t.rows[active].name.clone();
    if let Some(i) = copy {
        let mut row = t.rows[i].clone();
        let mut n = t.rows.len() + 1;
        while t
            .rows
            .iter()
            .any(|row| row.name == crate::language::phrases::size_row_name(lang, n))
        {
            n += 1;
        }
        row.name = crate::language::phrases::size_row_name(lang, n);
        t.rows.insert(i + 1, row);
        select_cell(ui, cell_id(i + 1, 0), &t.rows[i + 1].name);
    }
    if let Some(i) = remove {
        t.rows.remove(i);
    }
    if let Some(i) = remove_column {
        t.remove_column(i);
    }
    choose.map(|r| {
        let mut requested = t.clone();
        requested.active = t.rows[r].name.clone();
        requested
    })
}

fn cell_text(t: &SizeTable, r: usize, c: usize) -> &str {
    if c == 0 {
        &t.rows[r].name
    } else {
        &t.rows[r].cells[c - 1]
    }
}

fn select_cell(ui: &Ui, id: egui::Id, text: &str) {
    use egui::text::{CCursor, CCursorRange};
    ui.memory_mut(|m| m.request_focus(id));
    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(
        CCursor::new(0),
        CCursor::new(text.chars().count()),
    )));
    state.store(ui.ctx(), id);
}

fn paste_cells(
    t: &mut SizeTable,
    r: usize,
    c: usize,
    text: &str,
    lang: ferritecad_ui::Language,
) -> Result<(), String> {
    let lines: Vec<_> = text
        .lines()
        .map(|s| s.split('\t').collect::<Vec<_>>())
        .collect();
    if r + lines.len() > t.rows.len() || lines.iter().any(|row| c + row.len() > t.columns.len() + 1)
    {
        return Err(
            crate::language::tr!(lang, "Add enough rows and columns before pasting.").into(),
        );
    }
    for (row, line) in t.rows[r..].iter_mut().zip(lines) {
        for (i, value) in line.into_iter().enumerate() {
            if i + c == 0 {
                row.name = value.into();
            } else {
                row.cells[i + c - 1] = value.replace(',', ".");
            }
        }
    }
    Ok(())
}
