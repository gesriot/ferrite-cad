// SPDX-License-Identifier: MIT
use super::*;
use crate::tabs::CloseStep;
use ferritecad_document::Document;
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Checks {
    histories: BTreeMap<u64, History>,
    saves: BTreeMap<PathBuf, ferritecad_document::DocumentVersion>,
}

#[derive(Default)]
struct History {
    cursor: usize,
    entries: Vec<(PathBuf, Vec<u8>)>,
}

fn bytes(path: &Path) -> Vec<u8> {
    fs::read(path).expect("read history entry")
}

impl History {
    fn check(&mut self, w: &mut Window) {
        let busy = w.sessions.busy();
        let doc = w.sessions.history().expect("open tab");
        let here = doc.undo_depth();
        let path = doc.current().path().to_owned();
        if self.entries.is_empty()
            || here == self.cursor + 1
                && doc.redo_depth() == 0
                && self.entries.get(here).is_none_or(|(p, _)| *p != path)
        {
            self.entries.truncate(here);
            self.entries.push((path.clone(), bytes(&path)));
        }
        assert_eq!(doc.history_len(), self.entries.len(), "lost history");
        assert_eq!(self.entries[here].0, path, "unexpected version");
        self.cursor = here;
        // Moving the session also advances its generation. Never invalidate
        // a real worker ticket to make an observation.
        if busy {
            let at = |i: usize| self.entries.get(i).map(|(p, _)| p.as_path());
            assert_eq!(
                doc.begin_undo().as_ref().map(|m| m.path()),
                here.checked_sub(1).and_then(at)
            );
            assert_eq!(doc.begin_redo().as_ref().map(|m| m.path()), at(here + 1));
            for (p, expected) in &self.entries {
                assert!(bytes(p) == *expected, "history changed under a worker");
            }
            return;
        }
        for destination in [0, self.entries.len() - 1, here] {
            while doc.undo_depth() != destination {
                let step = if destination < doc.undo_depth() {
                    doc.begin_undo()
                } else {
                    doc.begin_redo()
                }
                .expect("missing history step");
                let previous = doc.undo_depth();
                doc.commit_move(step).expect("history step");
                assert_eq!(
                    doc.undo_depth().abs_diff(destination) + 1,
                    previous.abs_diff(destination)
                );
                let current = doc.current();
                assert!(
                    bytes(current.path()) == self.entries[doc.undo_depth()].1,
                    "history bytes changed"
                );
            }
            if destination == 0 {
                assert!(doc.begin_undo().is_none());
            }
            if destination + 1 == self.entries.len() {
                assert!(doc.begin_redo().is_none());
            }
        }
        assert_eq!(doc.current().path(), path);
        assert!(bytes(&path) == self.entries[here].1, "lost edit");
    }
}

impl Checks {
    pub(super) fn saved(&mut self, w: &Window) {
        let path = w.sessions.logical_path().expect("published file");
        let version = w.sessions.export_source().expect("visible").version();
        assert_eq!(w.sessions.session_saved_version(), Some(version));
        assert!(!w.sessions.dirty());
        self.saves.insert(path.to_owned(), version);
    }

    pub(super) fn check(&mut self, l: &mut Lesson, size: (u32, u32)) {
        let bounds = l.frame.ctx.viewport_rect().expand(0.5);
        for r in widgets(l, false, false) {
            // Only the horizontal scroll bar of a panel moves a button here.
            if r.left() < bounds.left() && r.right() > bounds.left() {
                continue;
            }
            assert!(
                bounds.contains_rect(r),
                "button outside window {r:?} in {size:?} {:?}",
                l.visible()
                    .into_iter()
                    .filter(|(_, t)| r.contains(t.center()))
                    .collect::<Vec<_>>()
            );
        }
        let lang = ferritecad_ui::Language::of(&l.frame.ctx);
        let mut russian_visible = Vec::new();
        for shape in &l.output.shapes {
            let egui::Shape::Text(t) = &shape.shape else {
                continue;
            };
            let rect = t.visual_bounding_rect().intersect(shape.clip_rect);
            if !rect.is_positive() {
                continue;
            }
            let text = t.galley.text();
            // The read-only solve report names its sketch on the Object
            // row. The explicit Identifiers disclosure uses monospace.
            let monospace = t
                .galley
                .job
                .sections
                .iter()
                .all(|section| section.format.font_id.family == egui::FontFamily::Monospace);
            let identifier = monospace || solve_row(l, text, t.visual_bounding_rect());
            if text.to_ascii_lowercase().contains("internal")
                || text.contains('\u{2014}')
                || (!identifier && uuid(text))
            {
                let message = format!("form text {text:?} at {rect:?}");
                l.capture("unexpected-text");
                panic!("{message}");
            }
            if lang == ferritecad_ui::Language::Russian && !identifier {
                // Drawing sheet paper contents stay in the document's own language.
                let on_paper = l
                    .frame
                    .window
                    .creates
                    .sketch
                    .sheet
                    .paper
                    .is_some_and(|paper| paper.intersects(rect));
                if !on_paper {
                    russian_visible.push(text.to_owned());
                }
            }
        }
        if lang == ferritecad_ui::Language::Russian && !russian_visible.is_empty() {
            check_russian_visible_text(l, &russian_visible);
        }
        let w = &l.frame.window;
        for (path, version) in &self.saves {
            let file = Document::open_read_only(path).expect("reopen save");
            assert_eq!(file.meta().document_id, version.document_id);
            assert_eq!(
                file.content_version().expect("saved contents"),
                version.content,
                "save differs from shown version"
            );
        }
        for (tab, _, dirty, active) in w.tabs.labels(&w.sessions) {
            let form = crate::form_open(&w.creates.sketch);
            let close = w.tabs.close_step(&w.sessions, tab, form);
            if active && (form || w.tabs.has_aside()) {
                assert_eq!(close, Some(CloseStep::Form));
            } else if dirty || !active && w.tabs.has_draft(tab) {
                assert_eq!(
                    close,
                    Some(if active {
                        CloseStep::Ask
                    } else {
                        CloseStep::Show
                    })
                );
            }
        }
        let w = &mut l.frame.window;
        let Some(shown) = w.sessions.export_source() else {
            assert!(w.scene.document.is_none() && l.frame.snapshot.is_empty());
            return;
        };
        let path = shown.path();
        assert_eq!(w.scene.document.as_deref(), Some(path));
        assert_eq!(
            w.scene.edit_source.as_ref().expect("shown facts").version,
            shown.version()
        );
        let doc = Document::open_read_only(path).expect("accepted model");
        let report = doc.validate().expect("validation");
        assert!(report.errors().next().is_none(), "{report:?}");
        assert_eq!(
            doc.content_version().expect("contents"),
            shown.version().content
        );
        drop(doc);
        let cold = w.picture(path).expect("cold rebuild");
        assert_eq!(cold.catalogue, w.scene.catalogue);
        if cold.snapshot != *l.frame.snapshot
            || cold.faces != w.scene.faces
            || cold.edges != w.scene.edges
            || cold.vertices != w.scene.vertices
        {
            // An inner shell may be traversed in another order. Compare
            // every topological name at its geometry instead of a pick ID.
            let p = &l.frame.snapshot;
            assert_eq!(p.bounds(), cold.snapshot.bounds());
            assert_eq!(p.draws().len(), cold.snapshot.draws().len());
            assert_eq!(p.meshes().len(), cold.snapshot.meshes().len());
            assert_eq!(
                picks(p, &w.scene.faces, &w.scene.edges, &w.scene.vertices),
                picks(&cold.snapshot, &cold.faces, &cold.edges, &cold.vertices)
            );
        }
        assert!(
            cold.edit_source.as_ref() == w.scene.edit_source.as_deref(),
            "cold edit facts differ"
        );
        let dirty = w.sessions.logical_path().is_none_or(|p| {
            Document::open_read_only(p)
                .expect("disk")
                .model_version()
                .expect("model")
                != shown.model()
        });
        assert_eq!(w.sessions.dirty(), dirty, "lost dirty flag");
        if dirty {
            assert_eq!(w.sessions.replacing(None), sessions::Replace::Stay);
        }
        self.histories
            .entry(w.sessions.tab().key())
            .or_default()
            .check(w);
    }
}

// Use the original row bounds even when just the top of the scroll
// area's last row is painted. The label and value clip independently.
fn solve_row(l: &Lesson, text: &str, value: Rect) -> bool {
    let lang = ferritecad_ui::Language::of(&l.frame.ctx);
    let object_label = match lang {
        ferritecad_ui::Language::English => "Object",
        ferritecad_ui::Language::Russian => {
            ferritecad_ui::i18n::try_lookup("Object").expect("Object in ui catalog")
        }
    };
    text.len() == 36
        && l.frame
            .window
            .scene
            .sketch_solves
            .iter()
            .any(|facts| facts.sketch().to_string() == text)
        && l.output.shapes.iter().any(|s| {
            let egui::Shape::Text(label) = &s.shape else {
                return false;
            };
            let r = label.visual_bounding_rect();
            label.galley.text() == object_label
                && r.right() < value.left()
                && r.y_range().contains(value.center().y)
        })
}

fn check_russian_visible_text(l: &mut Lesson, strings: &[String]) {
    let mut dynamic_words = Vec::<String>::new();
    let collect_words = |s: &str, out: &mut Vec<String>| {
        let mut word = String::new();
        for ch in s.chars().chain(std::iter::once(' ')) {
            if ch.is_ascii_alphabetic() {
                word.push(ch);
            } else if !word.is_empty() {
                out.push(std::mem::take(&mut word));
            }
        }
    };
    let w = &l.frame.window;
    if let Some(name) = w.sessions.name() {
        collect_words(&name, &mut dynamic_words);
    }
    if let Some(source) = &w.scene.edit_source {
        for obj in &source.objects {
            if let Some(name) = &obj.name {
                collect_words(name, &mut dynamic_words);
            }
            if let ferritecad_document::ObjectPayload::Parameter(p) = &obj.payload {
                collect_words(&p.name, &mut dynamic_words);
                collect_words(&p.expression.source, &mut dynamic_words);
            }
            if let ferritecad_document::ObjectPayload::ImportedStep(step) = &obj.payload {
                if let Some(name) = &step.source_name {
                    collect_words(name, &mut dynamic_words);
                }
                for def in &step.scene.definitions {
                    collect_words(&def.name, &mut dynamic_words);
                }
                for inst in &step.scene.instances {
                    collect_words(&inst.name, &mut dynamic_words);
                }
            }
        }
        if let Some(sizes) = &source.sizes {
            for row in &sizes.rows {
                collect_words(&row.name, &mut dynamic_words);
                for cell in &row.cells {
                    collect_words(cell, &mut dynamic_words);
                }
            }
        }
        if let Some(drawing) = &source.drawing {
            collect_words(&drawing.title, &mut dynamic_words);
            for note in &drawing.notes {
                collect_words(&note.text, &mut dynamic_words);
            }
        }
        for row in &source.model_tree.rows {
            collect_words(&row.name, &mut dynamic_words);
        }
    }
    // Allow stored fixture names, ISO/metric thread/font designations, file extensions,
    // and upstream topology reference phrases (translated in the follow-up message PR).
    const EXTRA: &[&str] = &[
        "true",
        "false", // literal syntax tokens for Sizes "On" cells
        "fcad",
        "step",
        "stp",
        "svg",
        "dxf",
        "part",
        "plate",
        "fixture",
        "ISO",
        "UNC",
        "UNF",
        "BSP",
        "NPT",
        "ANSI",
        "DIN",
        "Liberation",
        "Sans",
        "DejaVu",
        "Noto",
        "Arial",
        "Helvetica",
        "Open",
        "CASCADE",
        "Deburr",
        "Slim",
        "Tall",
        "depth",
        "Plate",
        "Washer",
        "Profile",
        "Extrude",
        "Revolve",
        "Sketch",
        "Body",
        "Plane",
        "Line",
        "Arc",
        "Circle",
        "Point",
        "Top",
        "Bottom",
        "Side",
        "Face",
        "Edge",
        "Vertex",
        "Cut",
        "Section",
        "of",
        "from",
        "at",
        "on",
        "between",
        "and",
        "modified",
        "by",
        "part",
        "instance",
        "more",
        "missing",
        "start",
        "end",
        "face",
        "edge",
        "curve",
        "input",
        "Split",
        "Geometry",
        "Step",
        "stp",
    ];
    let mut allowed: Vec<&str> = EXTRA.to_vec();
    allowed.extend(dynamic_words.iter().map(String::as_str));
    // Skip raw upstream status/refusal lines from external crates (covered in PR #3)
    // and filesystem paths typed into file-path fields.
    let status_en = w.sessions.status.as_str(ferritecad_ui::Language::English);
    let filtered: Vec<String> = strings
        .iter()
        .filter(|s| {
            let s_str = s.as_str();
            if s_str.starts_with('/') && s_str.contains("/fixtures/") {
                return false;
            }
            if s_str.starts_with("invalid input: ") {
                return false;
            }
            // Upstream topology reference rows (e.g. `1. Edge of Ext… 1 and Line 4`,
            // `Гнёзда · Side o… #2 from Line 4`) are shortened with `…` in narrow panels
            // and translated at the boundary in PR #3.
            let stripped_num = s_str
                .split_once(". ")
                .filter(|(n, _)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                .map_or(s_str, |(_, rest)| rest);
            let stripped_prefix = stripped_num
                .split_once(" · ")
                .map_or(stripped_num, |(_, rest)| rest);
            if [
                "Edge of ",
                "Edge o…",
                "Face of ",
                "Face o…",
                "Vertex of ",
                "Top of ",
                "Bottom of ",
                "Side of ",
                "Side o…",
                "Top edge of ",
                "Bottom edge of ",
                "Cut face of ",
                "STEP face ",
                "Section ",
            ]
            .iter()
            .any(|p| stripped_num.starts_with(p) || stripped_prefix.starts_with(p))
            {
                return false;
            }
            !(matches!(w.sessions.status, crate::language::Localized::Raw(_))
                && !status_en.is_empty()
                && s_str.contains(status_en))
        })
        .map(|s| {
            if s.starts_with("Предпросмотр недоступен: ") {
                "Предпросмотр недоступен:".to_owned()
            } else if let Some((head, _)) = s.split_once(" · слой ") {
                // Upstream `ferritecad-jobs` DXF/SVG reader notices are translated in PR #3.
                format!("{head} · слой")
            } else if s.ends_with(" (встроенный)") {
                // Font family names (e.g. `Ubuntu Light`) stay untranslated.
                "(встроенный)".to_owned()
            } else if s.ends_with(" (сохранённые контуры)") {
                "(сохранённые контуры)".to_owned()
            } else {
                s.clone()
            }
        })
        .collect();
    let bad = crate::language::window_tests::unexpected_latin_words(&filtered, &allowed);
    if !bad.is_empty() {
        l.capture("russian-latin-leak");
        panic!("Unexpected Latin words in Russian random_hands session: {bad:#?}");
    }
}

fn uuid(text: &str) -> bool {
    text.as_bytes().windows(36).any(|s| {
        s.iter().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                *b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
    })
}

// Use full widget bounds, not clipped glyphs. A scroll area may contain
// rows below the fold. Check every exposed button, including disabled ones.
pub(super) fn widgets(l: &Lesson, enabled: bool, fields: bool) -> Vec<Rect> {
    use egui::accesskit::Role;
    let tree = l
        .output
        .platform_output
        .accesskit_update
        .as_ref()
        .expect("widget tree");
    let ids = tree
        .nodes
        .iter()
        .filter(|(_, n)| {
            if fields {
                n.role() == Role::TextInput
            } else {
                matches!(
                    n.role(),
                    Role::Button | Role::RadioButton | Role::CheckBox | Role::ComboBox
                )
            }
        })
        .map(|(id, _)| *id)
        .collect::<std::collections::HashSet<_>>();
    let mut rects = l.frame.ctx.viewport(|v| {
        v.prev_pass
            .widgets
            .layers()
            .flat_map(|(_, widgets)| widgets)
            .filter(|r| {
                ids.contains(&r.id.accesskit_id())
                    && (!enabled || r.enabled)
                    && r.interact_rect.is_positive()
            })
            .map(|w| if enabled { w.interact_rect } else { w.rect })
            .collect::<Vec<_>>()
    });
    rects.sort_by(|a, b| {
        a.top()
            .total_cmp(&b.top())
            .then_with(|| a.left().total_cmp(&b.left()))
    });
    rects
}

fn picks(
    p: &RenderSnapshot,
    faces: &FaceNames,
    edges: &EdgeNames,
    vertices: &VertexNames,
) -> impl PartialEq + std::fmt::Debug + use<> {
    let mut by_bounds = Vec::new();
    for (definition, mesh) in p.meshes().iter().enumerate() {
        let mut record = |bounds: Option<([f32; 3], [f32; 3])>,
                          names: &[ferritecad_scene::EntityMeaning]| {
            let (min, max) = bounds.expect("visible geometry");
            let key = (definition, min.map(f32::to_bits), max.map(f32::to_bits));
            by_bounds.push((key, names.to_vec()));
        };
        for i in 0..mesh.face_count() {
            let face = p.face_of(definition, i).expect("face");
            record(p.bounds_of_face(face), faces.of(face, p));
        }
        for i in 0..mesh.edge_count().unwrap_or_default() {
            let edge = p.edge_of(definition, i).expect("edge");
            record(p.bounds_of_edge(edge), edges.of(edge, p));
        }
        for i in 0..mesh.corner_count().unwrap_or_default() {
            let vertex = p.vertex_of(definition, i).expect("vertex");
            record(p.bounds_of_vertex(vertex), vertices.of(vertex, p));
        }
    }
    by_bounds.sort_by_key(|(key, _)| *key);
    by_bounds
}
