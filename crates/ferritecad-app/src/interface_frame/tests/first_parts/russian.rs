// SPDX-License-Identifier: MIT
//! Russian first-parts verification (through STL + SQLite diff) and offscreen screenshots.
use super::*;
use crate::language::{Language, LanguagePreference};
use std::collections::{BTreeMap, BTreeSet};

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

    fn capture_variants(&mut self, dir: &Path, name: &str) {
        for (theme, suffix) in [(egui::Theme::Light, "light"), (egui::Theme::Dark, "dark")] {
            self.frame.ctx.set_theme(theme);
            for width in [988, 1280, 1792] {
                for scale in [1, 2] {
                    self.save_raw_bgra(
                        dir,
                        &format!("ru-{name}-{width}-{suffix}-{scale}x"),
                        (width, 768),
                        scale as f32,
                    );
                }
            }
        }
        self.frame.ctx.set_theme(egui::Theme::Light);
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

    // Only ribbon ids and model-space picks use English keys. Controls and
    // values must come from the published Russian steps, including tree rows.
    fn russian_command(&mut self, en: &str, caption: &str) {
        let id = egui::Id::new(("top button", en));
        self.frame.ctx.data_mut(|d| d.remove::<Rect>(id));
        self.send(vec![]);
        let rect = self
            .frame
            .ctx
            .data(|d| d.get_temp::<Rect>(id))
            .unwrap_or_else(|| panic!("missing Russian ribbon command {en:?}"));
        let inside: Vec<_> = self
            .visible()
            .into_iter()
            .filter(|(_, r)| rect.contains(r.center()))
            .map(|(t, _)| t)
            .collect();
        assert!(
            inside.contains(&caption),
            "expected {caption:?} for {en:?}, got {inside:?}"
        );
        self.click(rect);
    }

    fn play_russian(&mut self, name: &str) {
        Language::configure(
            &self.frame.ctx,
            LanguagePreference::Russian,
            Language::Russian,
        );
        let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/first-parts");
        let read_steps = |path: &Path| {
            fs::read_to_string(path.join(format!("{name}.md")))
                .expect("lesson")
                .lines()
                .filter_map(|line| {
                    let (n, step) = line.split_once(". ")?;
                    Some((n.parse::<usize>().ok()?, step.to_owned()))
                })
                .collect::<Vec<_>>()
        };
        let en = read_steps(&docs);
        let ru = read_steps(&docs.join("ru"));
        assert_eq!(en.len(), ru.len());
        self.settle();
        self.rect("Документ не открыт.");
        for (index, ((n, step), (number, russian))) in en.iter().zip(ru).enumerate() {
            assert_eq!(index + 1, number);
            assert_eq!(*n, number);
            let action = step.split_once(' ').expect("English action").0;
            match action {
                "Choose" => self.russian_command(
                    step.split("**").nth(1).expect("ribbon key"),
                    russian.split("**").nth(1).expect("Russian caption"),
                ),
                "Pick" => self.step(name, step),
                _ => self.step(name, &format!("{action} {russian}")),
            }
            self.settle();
            if step.starts_with("Press **H**") {
                assert!(self.frame.window.creates.sketch.holes.active());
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

// CBOR envelopes encode each UUIDv7 as a 16-byte byte string (0x50).
// Compare all other bytes, including coordinates and operation parameters.
fn binary(bytes: &[u8], map: &mut BTreeMap<String, String>) -> String {
    let mut result = String::new();
    let mut start = 0;
    let mut i = 0;
    while i + 16 <= bytes.len() {
        if (bytes.len() == 16 || (i > 0 && bytes[i - 1] == 0x50))
            && let Ok(id) = ferritecad_types::ObjectId::from_slice(&bytes[i..i + 16])
        {
            result.push_str(&format!("{:x?}", &bytes[start..i]));
            result.push_str(&canonicalize_uuids(&id.to_string(), map));
            // ReferenceMeaning is a tuple (producer, kind, digest, selection).
            // Its digest is derived from the random producer and curve ids.
            // Compare the kind, selection and repeated use of the same digest.
            let meaning = i >= 2 && bytes[i - 2] == 0x84;
            i += 16;
            if meaning && i + 35 <= bytes.len() && bytes[i + 1..i + 3] == [0x58, 0x20] {
                let key = format!("digest:{:x?}", &bytes[i + 3..i + 35]);
                let token = format!("digest#{}", map.len());
                result.push_str(&format!(
                    "kind={} {}",
                    bytes[i],
                    map.entry(key).or_insert(token)
                ));
                i += 35;
            }
            start = i;
        } else {
            i += 1
        }
    }
    result.push_str(&format!("{:x?}", &bytes[start..]));
    result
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
    // Dependency rows are keyed by random identifiers. Seed their mapping
    // from creation order before reading any table in key order.
    for id in db
        .prepare("SELECT id FROM objects ORDER BY rowid")
        .expect("object id query")
        .query_map([], |row| row.get::<_, Vec<u8>>(0))
        .expect("object id rows")
    {
        binary(&id.expect("object id"), &mut uuid_map);
    }
    let mut object_names = Vec::new();
    let mut result = BTreeMap::new();

    for table in tables {
        let quoted = table.replace('"', "\"\"");
        let mut stmt = db
            .prepare(&format!("SELECT * FROM \"{quoted}\""))
            .expect("select table");
        let cols: Vec<String> = stmt.column_names().map(str::to_owned).collect();
        let mut rows: Vec<String> = stmt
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
                        rusqlite::types::ValueRef::Real(f) => format!("{:x}", f.to_bits()),
                        rusqlite::types::ValueRef::Text(t) => {
                            let s = String::from_utf8_lossy(t);
                            canonicalize_uuids(&s, &mut uuid_map)
                        }
                        rusqlite::types::ValueRef::Blob(b) => binary(b, &mut uuid_map),
                    };
                    cells.push(format!("{col}={repr}"));
                }
                Ok(cells.join("|"))
            })
            .expect("query rows")
            .collect::<std::result::Result<_, _>>()
            .expect("collect rows");
        if table == "deps" {
            rows.sort();
        }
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

        // Compare the two actual exports as well as checking the analytic target.
        let expected_volumes = geometry::expected(part, true);
        let stl_names: Vec<&str> = match part {
            "box" => vec!["Plate", "Блок"],
            _ => vec![part],
        };
        for (stem, want) in stl_names.into_iter().zip(expected_volumes.iter().copied()) {
            let stl_path = ru.files.path().join(format!("{stem}.stl"));
            let mesh_volume = geometry::closed(&stl_path);
            let en_stem = if stem == "Блок" { "Box" } else { stem };
            let english = geometry::closed(&en.files.path().join(format!("{en_stem}.stl")));
            assert!(
                (mesh_volume - english).abs() <= english * 1e-7,
                "{stem}: {mesh_volume} vs {english}"
            );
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

    lesson.capture_variants(&dir, "model");

    // Sketch mode + Patterns/Offset panel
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
        lesson.capture_variants(&dir, "form-sketch");
        lesson.frame.window.creates.sketch.dismiss();
    }

    // Thread form on Washer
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
        lesson.capture_variants(&dir, "form-thread");
        lesson.frame.window.creates.sketch.dismiss();
    }

    // Snap form (longest dimensional labels + strain note)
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
        lesson.capture_variants(&dir, "form-snap");
        lesson.frame.window.creates.sketch.dismiss();
    }

    // Parameters dialog
    {
        let w = &mut lesson.frame.window;
        let source = w.scene.edit_source.as_ref().expect("source");
        assert!(w.creates.sketch.parameters.begin(source));
        lesson.capture_variants(&dir, "form-params");
        lesson.frame.window.creates.sketch.dismiss();
    }

    // Hole form on Plate with point sketch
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
        hole_lesson.step("plate", "Click **Пластина**");
        hole_lesson.settle();
        hole_lesson.step("plate", "Pick **top face**");
        hole_lesson.settle();
        hole_lesson.russian_command("New sketch…", "Эскиз");
        hole_lesson.settle();
        hole_lesson.russian_command("Point", "Точка");
        hole_lesson.settle();
        hole_lesson.step("plate", "Place at `30, 20`");
        hole_lesson.settle();
        hole_lesson.russian_command("Finish", "Готово");
        hole_lesson.settle();
        hole_lesson.russian_command("Hole…", "Отверстие");
        hole_lesson.settle();
        hole_lesson.capture_variants(&dir, "form-hole");
    }
}
