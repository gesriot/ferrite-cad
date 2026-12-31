// SPDX-License-Identifier: MIT
//! Russian first-parts verification (through STL + SQLite diff) and offscreen screenshots.
use super::*;
use crate::language::{Language, LanguagePreference};
use std::collections::{BTreeMap, BTreeSet};

fn lookup_ru_label(en: &str) -> Option<String> {
    if let Ok(i) = crate::language::ru::CATALOG.binary_search_by_key(&en, |&(k, _)| k) {
        return Some(crate::language::ru::CATALOG[i].1.to_owned());
    }
    if let Some(ru) = ferritecad_ui::i18n::try_lookup(en) {
        return Some(ru.to_owned());
    }
    if let Some(size) = en.strip_prefix("Clearance for ") {
        return Some(format!("Под винт {size}"));
    }
    for suffix in [" (mm):", " (mm)", " (deg):", " (deg)", ":"] {
        if let Some(base) = en.strip_suffix(suffix)
            && let Some(ru) = lookup_ru_label(base)
        {
            return Some(format!("{ru}{suffix}"));
        }
    }
    None
}

fn translate_tree_row_step(en_row: &str) -> Vec<String> {
    let mut out = vec![en_row.to_owned()];
    if let Some((name, kind)) = en_row.split_once(" · ") {
        let ru_kind = ferritecad_ui::i18n::model_kind(kind, Language::Russian);
        // Stored example names stay English (e.g. `Extrude1 · Вытягивание`).
        out.push(format!("{name} · {ru_kind}"));
        // Newly created objects use Russian prefixes (e.g. `Rib 1` -> `Ребро 1`).
        if let Some((prefix, num)) = name.rsplit_once(' ')
            && num.bytes().all(|b| b.is_ascii_digit())
        {
            let ru_prefix = crate::language::phrases::object_prefix(Language::Russian, prefix);
            if ru_prefix != prefix {
                out.push(format!("{ru_prefix} {num} · {ru_kind}"));
            }
        }
        // Duplicate unnamed features get `#N` suffix (`Extrude #2 · Cut` -> `Вытягивание #2 · Вырез`).
        if let Some((prefix, num)) = name.split_once(" #") {
            let ru_prefix = crate::language::phrases::object_prefix(Language::Russian, prefix);
            if ru_prefix != prefix {
                out.push(format!("{ru_prefix} #{num} · {ru_kind}"));
            }
        }
    }
    out
}

impl Lesson {
    fn compose_scaled(
        &mut self,
        events: Vec<Event>,
        size: (u32, u32),
        scale: f32,
    ) -> workspace::Answers {
        let (mut output, answers, ..) =
            self.frame
                .compose(events, size, scale, &mut self.exports, None);
        self.output.textures_delta.append(output.textures_delta);
        output.textures_delta = std::mem::take(&mut self.output.textures_delta);
        self.output = output;
        answers
    }

    fn save_raw_bgra(&mut self, dir: &Path, name: &str, logical: (u32, u32), scale: f32) {
        let width = (logical.0 as f32 * scale).round() as u32;
        let height = (logical.1 as f32 * scale).round() as u32;
        self.frame.window.input.resize(width, height);
        for _ in 0..3 {
            self.compose_scaled(vec![], (width, height), scale);
        }
        let texture = self.draw_scaled((width, height), scale);
        let r = &self.renderer;
        let row_bytes = width * 4;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let padded_stride = row_bytes.div_ceil(align) * align;
        let buf = r.device().create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(padded_stride * height),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = r.device().create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_stride),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        r.queue().submit([enc.finish()]);
        buf.slice(..)
            .map_async(wgpu::MapMode::Read, |a| a.expect("read back window"));
        r.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("finish frame");
        let mapped = buf.slice(..).get_mapped_range().expect("map");
        let mut raw = Vec::with_capacity((row_bytes * height) as usize);
        for y in 0..height {
            let start = (y * padded_stride) as usize;
            raw.extend_from_slice(&mapped[start..start + row_bytes as usize]);
        }
        fs::write(dir.join(format!("{name}.{width}x{height}.bgra")), &raw)
            .expect("save screenshot");
    }

    fn rect_ru(&self, en_label: &str) -> Rect {
        let items = self.visible();
        if let Some(ru) = lookup_ru_label(en_label)
            && let Some((_, r)) = items.iter().rev().find(|(t, _)| *t == ru)
        {
            return *r;
        }
        // Stored object names from English examples (e.g. "Plate" in Export STL list) stay verbatim.
        if let Some((_, r)) = items.iter().rev().find(|(t, _)| *t == en_label) {
            return *r;
        }
        panic!("missing Russian control for {en_label:?} in {items:?}");
    }

    fn step_ru(&mut self, name: &str, step: &str) {
        let label = || step.split("**").nth(1).expect("control in bold");
        let value = || step.split('`').nth(1).expect("literal value");
        let action = step.split_once(' ').expect("action").0;
        match action {
            "Choose" => {
                let en = label();
                let id = egui::Id::new(("top button", en));
                self.frame.ctx.data_mut(|d| d.remove::<Rect>(id));
                self.send(vec![]);
                let rect = self
                    .frame
                    .ctx
                    .data(|d| d.get_temp::<Rect>(id))
                    .unwrap_or_else(|| panic!("missing Russian ribbon command {en:?}"));
                // Confirm the button displays Cyrillic caption text in Russian mode.
                let inside: Vec<&str> = self
                    .visible()
                    .into_iter()
                    .filter(|(_, r)| rect.contains(r.center()))
                    .map(|(t, _)| t)
                    .collect();
                assert!(
                    inside
                        .iter()
                        .any(|t| t.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c))),
                    "expected Russian caption inside ribbon button {en:?}, got {inside:?}"
                );
                self.click(rect);
            }
            "Click" => {
                let rect = self.rect_ru(label());
                self.click(rect);
            }
            "Select" => {
                geometry::before(
                    &self.frame.window.sessions.export_path().expect("model"),
                    name,
                );
                let candidates = translate_tree_row_step(label());
                let items = self.visible();
                let rect = candidates
                    .iter()
                    .rev()
                    .find_map(|cand| {
                        items
                            .iter()
                            .find(|(t, r)| *t == cand.as_str() && r.left() < 260. && r.top() > 80.)
                            .map(|(_, r)| *r)
                    })
                    .unwrap_or_else(|| {
                        panic!("missing Russian tree row for {:?} in {items:?}", label())
                    });
                self.click(rect);
            }
            "Switch" => {
                let ru = lookup_ru_label(label()).unwrap_or_else(|| label().to_owned());
                let rect = self
                    .visible()
                    .into_iter()
                    .find(|(t, r)| *t == ru && r.top() < 80.)
                    .unwrap_or_else(|| panic!("missing Russian tab {ru:?}"))
                    .1;
                self.click(rect);
            }
            "Set" => {
                let field = self.rect_ru(label());
                let old = self
                    .visible()
                    .into_iter()
                    .filter(|(t, r)| *t == value() && r.left() > field.left())
                    .min_by_key(|(_, r)| (field.center().y - r.center().y).abs() as u32)
                    .expect("old value on the labelled row")
                    .1;
                assert!(
                    (field.center().y - old.center().y).abs() < 32.,
                    "value for {}",
                    label()
                );
                let new = step.split('`').nth(3).expect("replacement number");
                self.click(old);
                self.send(vec![Event::Text(new.into())]);
                self.keys += new.chars().count();
                self.settle();
                self.rect(new);
            }
            _ => self.step(name, step),
        }
    }

    fn play_russian(&mut self, name: &str) {
        Language::configure(
            &self.frame.ctx,
            LanguagePreference::Russian,
            Language::Russian,
        );
        let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/first-parts");
        let page = fs::read_to_string(docs.join(format!("{name}.md"))).expect("lesson");
        self.settle();
        self.rect("Документ не открыт.");
        let mut number = 0;
        for line in page.lines() {
            if let Some((n, step)) = line.split_once(". ")
                && let Ok(n) = n.parse::<usize>()
            {
                number += 1;
                assert_eq!(number, n);
                self.step_ru(name, step);
                self.settle();
                if step.starts_with("Press **H**") {
                    assert!(self.frame.window.creates.sketch.holes.active());
                }
            }
        }
    }
}

fn canonicalize_uuids(text: &str, map: &mut BTreeMap<String, String>) -> String {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < bytes.len() {
        if i + 36 <= bytes.len() {
            let slice = &bytes[i..i + 36];
            let is_uuid = slice.iter().enumerate().all(|(idx, b)| {
                if matches!(idx, 8 | 13 | 18 | 23) {
                    *b == b'-'
                } else {
                    b.is_ascii_hexdigit()
                }
            });
            if is_uuid {
                let raw = std::str::from_utf8(slice).expect("ascii uuid").to_owned();
                let next_id = map.len();
                let token = map
                    .entry(raw)
                    .or_insert_with(|| format!("UUID#{next_id:04}"))
                    .clone();
                out.push_str(&token);
                i += 36;
                continue;
            }
        }
        let ch = text[i..].chars().next().expect("utf8 char");
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn read_normalized_sqlite(path: &Path) -> (BTreeMap<String, Vec<String>>, Vec<Option<String>>) {
    let db =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("open fcad sqlite");
    let tables: Vec<String> = db
        .prepare("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name")
        .expect("tables")
        .query_map([], |r| r.get(0))
        .expect("rows")
        .collect::<std::result::Result<_, _>>()
        .expect("table names");

    let mut uuid_map = BTreeMap::new();
    let mut object_names = Vec::new();
    let mut result = BTreeMap::new();

    for table in tables {
        let quoted = table.replace('"', "\"\"");
        let mut stmt = db
            .prepare(&format!("SELECT * FROM \"{quoted}\""))
            .expect("select table");
        let cols: Vec<String> = stmt.column_names().map(str::to_owned).collect();
        let rows: Vec<String> = stmt
            .query_map([], |row| {
                let mut cells = Vec::new();
                for (idx, col) in cols.iter().enumerate() {
                    let val = row.get_ref(idx)?;
                    // Timestamps and content/payload hashes differ solely because of random UUIDs.
                    if matches!(
                        col.as_str(),
                        "created_at"
                            | "modified_at"
                            | "payload_hash"
                            | "content_version"
                            | "model_version"
                            | "written_at"
                    ) {
                        continue;
                    }
                    if table == "objects" && col == "name" {
                        let name = match val {
                            rusqlite::types::ValueRef::Text(t) => {
                                Some(String::from_utf8_lossy(t).into_owned())
                            }
                            _ => None,
                        };
                        object_names.push(name);
                        continue;
                    }
                    let repr = match val {
                        rusqlite::types::ValueRef::Null => "NULL".to_owned(),
                        rusqlite::types::ValueRef::Integer(n) => n.to_string(),
                        rusqlite::types::ValueRef::Real(f) => format!("{f:.9}"),
                        rusqlite::types::ValueRef::Text(t) => {
                            let s = String::from_utf8_lossy(t);
                            canonicalize_uuids(&s, &mut uuid_map)
                        }
                        rusqlite::types::ValueRef::Blob(b) => {
                            if let Ok(s) = std::str::from_utf8(b) {
                                canonicalize_uuids(s, &mut uuid_map)
                            } else {
                                format!("BLOB({})", b.len())
                            }
                        }
                    };
                    cells.push(format!("{col}={repr}"));
                }
                Ok(cells.join("|"))
            })
            .expect("query rows")
            .collect::<std::result::Result<_, _>>()
            .expect("collect rows");
        result.insert(table, rows);
    }
    (result, object_names)
}

#[test]
fn russian_first_parts_match_english_stl_volumes_and_sqlite_structure() {
    for part in ["box", "bracket", "shaft"] {
        let Some(mut en) = Lesson::new() else {
            return;
        };
        en.play(part);

        let Some(mut ru) = Lesson::new() else {
            return;
        };
        ru.play_russian(part);

        // 1. Check exported STL volumes in Russian match exact English expectations.
        let expected_volumes = geometry::expected(part, true);
        let stl_names: Vec<&str> = match part {
            "box" => vec!["Plate", "Блок"],
            _ => vec![part],
        };
        for (stem, want) in stl_names.into_iter().zip(expected_volumes.iter().copied()) {
            let stl_path = ru.files.path().join(format!("{stem}.stl"));
            let mesh_volume = geometry::closed(&stl_path);
            assert!(
                (mesh_volume - want).abs() < want * 0.005,
                "{part} Russian STL {stem}.stl volume {mesh_volume} vs expected {want}"
            );
        }

        // 2. Compare SQLite tables/rows: must match identically once random UUIDs,
        //    timestamps/hashes and object names are separated.
        let en_fcad = en.files.path().join(format!("{part}.fcad"));
        let ru_fcad = ru.files.path().join(format!("{part}.fcad"));
        let (en_tables, en_names) = read_normalized_sqlite(&en_fcad);
        let (ru_tables, ru_names) = read_normalized_sqlite(&ru_fcad);
        assert_eq!(
            en_tables.keys().collect::<BTreeSet<_>>(),
            ru_tables.keys().collect::<BTreeSet<_>>(),
            "{part}: SQLite table list mismatch"
        );
        for (table, en_rows) in &en_tables {
            let ru_rows = &ru_tables[table];
            assert_eq!(
                en_rows, ru_rows,
                "{part}: SQLite table {table:?} differed beyond object names and UUIDs"
            );
        }
        assert_eq!(en_names.len(), ru_names.len());
        // Verify newly created objects in Russian received Cyrillic names.
        assert!(
            ru_names
                .iter()
                .flatten()
                .any(|n| n.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c))),
            "{part}: expected Cyrillic new-object names in {ru_names:?}"
        );
    }
}

#[test]
fn capture_russian_interface_screenshots() {
    let Some(dir) = std::env::var_os("FCAD_CAPTURE_RU_BENCH") else {
        return;
    };
    let dir = PathBuf::from(dir);
    fs::create_dir_all(&dir).expect("capture dir");

    let Some(mut lesson) = Lesson::new() else {
        return;
    };
    Language::configure(
        &lesson.frame.ctx,
        LanguagePreference::Russian,
        Language::Russian,
    );
    for theme in [egui::Theme::Light, egui::Theme::Dark] {
        lesson.frame.ctx.style_mut_of(theme, |s| {
            s.animation_time = 0.0;
        });
    }

    // 1. Start page in Russian (Light and Dark at 1280x800).
    lesson.frame.ctx.set_theme(egui::Theme::Light);
    lesson.save_raw_bgra(&dir, "ru-start-1280-light", (1280, 800), 1.0);
    lesson.frame.ctx.set_theme(egui::Theme::Dark);
    lesson.save_raw_bgra(&dir, "ru-start-1280-dark", (1280, 800), 1.0);

    // 2. Open the Washer example from the start page.
    lesson.frame.ctx.set_theme(egui::Theme::Light);
    lesson.frame.window.input.resize(1280, 800);
    for _ in 0..3 {
        lesson.compose_scaled(vec![], (1280, 800), 1.0);
    }
    let at = crate::sketch_mode::tests::widgets::rect(&lesson.output, "Шайба", false).center();
    let answers = lesson.compose_scaled(
        crate::sketch_mode::tests::widgets::clicks(at),
        (1280, 800),
        1.0,
    );
    let example = answers.chosen.example.expect("Washer example");
    let w = &mut lesson.frame.window;
    let (_, candidate) = creates::tests::run_to_completion(
        &mut w.creates,
        &mut w.input,
        w.private.path(),
        example.content(),
    );
    let creates::Candidate { scene, session } = candidate.expect("new example");
    let path = session.current().path().to_owned();
    lesson.frame.snapshot = install(w, &path, scene, sessions::Bind::Open(Box::new(session)));
    creates::finish_shown(&mut w.creates, &mut w.input, Ok(()));
    lesson.frame.viewport_ready = false;

    // 3. Model ribbon at 988, 1280, 1792 (Light 1x), plus 1280 Dark 1x, 1280 Light 2x, 988 Dark 2x.
    lesson.save_raw_bgra(&dir, "ru-model-988-light", (988, 720), 1.0);
    lesson.save_raw_bgra(&dir, "ru-model-1280-light", (1280, 800), 1.0);
    lesson.save_raw_bgra(&dir, "ru-model-1792-light", (1792, 900), 1.0);
    lesson.frame.ctx.set_theme(egui::Theme::Dark);
    lesson.save_raw_bgra(&dir, "ru-model-1280-dark", (1280, 800), 1.0);
    lesson.save_raw_bgra(&dir, "ru-model-988-dark-2x", (988, 720), 2.0);
    lesson.frame.ctx.set_theme(egui::Theme::Light);
    lesson.save_raw_bgra(&dir, "ru-model-1280-light-2x", (1280, 800), 2.0);

    // 4. Form 1 (988pt Light & 1280pt Dark): Sketch mode + Patterns/Offset panel
    {
        let w = &mut lesson.frame.window;
        let path_now = w.sessions.export_path().expect("path");
        let source = w.scene.edit_source.as_ref().expect("source");
        let sketch_id = source
            .objects
            .iter()
            .find(|o| matches!(o.payload, ferritecad_document::ObjectPayload::Sketch(_)))
            .expect("sketch")
            .id;
        assert!(w.creates.sketch.viewport.begin_with(
            &path_now,
            source,
            &w.scene.sketches,
            sketch_id,
            Language::Russian,
        ));
        lesson.frame.ctx.set_theme(egui::Theme::Light);
        lesson.save_raw_bgra(&dir, "ru-form-sketch-988-light", (988, 720), 1.0);
        lesson.frame.ctx.set_theme(egui::Theme::Dark);
        lesson.save_raw_bgra(&dir, "ru-form-sketch-1280-dark", (1280, 800), 1.0);
        lesson.frame.window.creates.sketch.dismiss();
    }

    // 5. Form 2 (988pt Light & 988pt Light 2x): Thread form on Washer
    {
        let w = &mut lesson.frame.window;
        let path_now = w.sessions.export_path().expect("path");
        let source = w.scene.edit_source.as_ref().expect("source");
        let body_id = source
            .objects
            .iter()
            .find(|o| matches!(o.payload, ferritecad_document::ObjectPayload::Body(_)))
            .expect("body")
            .id;
        assert!(w.creates.sketch.shells.begin_selected(
            &path_now,
            source,
            body_id,
            None,
            ferritecad_ui::ModelEdit::Thread,
        ));
        lesson.frame.ctx.set_theme(egui::Theme::Light);
        lesson.save_raw_bgra(&dir, "ru-form-thread-988-light", (988, 720), 1.0);
        lesson.save_raw_bgra(&dir, "ru-form-thread-988-light-2x", (988, 720), 2.0);
        lesson.frame.window.creates.sketch.dismiss();
    }

    // 6. Form 3 (988pt Light & 988pt Dark): Snap form (longest dimensional labels + strain note)
    {
        let w = &mut lesson.frame.window;
        let path_now = w.sessions.export_path().expect("path");
        let source = w.scene.edit_source.as_ref().expect("source");
        let body_id = source
            .objects
            .iter()
            .find(|o| matches!(o.payload, ferritecad_document::ObjectPayload::Body(_)))
            .expect("body")
            .id;
        assert!(w.creates.sketch.shells.begin_selected(
            &path_now,
            source,
            body_id,
            None,
            ferritecad_ui::ModelEdit::Snap,
        ));
        lesson.frame.ctx.set_theme(egui::Theme::Light);
        lesson.save_raw_bgra(&dir, "ru-form-snap-988-light", (988, 720), 1.0);
        lesson.frame.ctx.set_theme(egui::Theme::Dark);
        lesson.save_raw_bgra(&dir, "ru-form-snap-988-dark", (988, 720), 1.0);
        lesson.frame.window.creates.sketch.dismiss();
    }

    // 7. Form 4 (988pt Light): Parameters dialog
    {
        let w = &mut lesson.frame.window;
        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(w.creates.sketch.parameters.begin(source));
        lesson.frame.ctx.set_theme(egui::Theme::Light);
        lesson.save_raw_bgra(&dir, "ru-form-params-988-light", (988, 720), 1.0);
        lesson.frame.window.creates.sketch.dismiss();
    }

    // 8. Form 5 (988pt Light & 1280pt Light): Hole form on Plate with point sketch
    {
        let Some(mut hole_lesson) = Lesson::new() else {
            return;
        };
        Language::configure(
            &hole_lesson.frame.ctx,
            LanguagePreference::Russian,
            Language::Russian,
        );
        hole_lesson.frame.ctx.set_theme(egui::Theme::Light);
        hole_lesson.settle();
        for step in [
            "Click **Plate**",
            "Pick **top face**",
            "Choose **New sketch…**",
            "Choose **Point**",
            "Place at `30, 20`",
            "Choose **Finish**",
            "Choose **Hole…**",
        ] {
            hole_lesson.step_ru("plate", step);
            hole_lesson.settle();
        }
        hole_lesson.save_raw_bgra(&dir, "ru-form-hole-988-light", (988, 720), 1.0);
        hole_lesson.save_raw_bgra(&dir, "ru-form-hole-1280-light", (1280, 800), 1.0);
    }
}
