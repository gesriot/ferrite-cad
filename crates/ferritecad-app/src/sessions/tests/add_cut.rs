// SPDX-License-Identifier: MIT
//! §30I: a new circular Cut added through the session's real worker, compared with
//! the shipped CLI. The window and the CLI each mint their own UUIDs for what is new;
//! only a proved bijection of genuinely new identities is applied, never to an old
//! UUID, to a whole payload or to an order. Undo/Redo is compared with no remap.
use super::cut::{apply, cold, mesh, peer, refs, saved};
use super::*;
use crate::cuts::tests::add_session::typed_add;
use crate::cuts::tests::session_apply::{draft_state, fixture, selected, typed_cut};
use crate::feature_facts::{CircularCut, CutExtent};
use crate::feature_tests::RequestFacts;
use ferritecad_document::ObjectPayload;
use ferritecad_jobs::EditRequest;
use std::collections::BTreeMap;

pub(super) type Id = [u8; 16];

fn start(s: &mut Sessions, r: &EditRequest) -> (Address, mpsc::Receiver<Result<ProducedStep>>) {
    let (tx, rx) = mpsc::channel();
    let g = s
        .apply(r.expected, r.changes.clone(), move |_, v| {
            tx.send(v).expect("deliver");
        })
        .expect("start");
    (g, rx)
}
/// The window's own Add: the worker, the picture, the version becoming current.
fn add(s: &mut Sessions, r: &EditRequest) -> Edited {
    let (g, rx) = start(s, r);
    let edited = s.finish_apply(
        g,
        rx.recv_timeout(std::time::Duration::from_secs(120))
            .expect("edit"),
    );
    if let Edited::Show(_) = &edited {
        let (tx, rx) = mpsc::channel();
        s.draw_staged(g, move |v| {
            tx.send(v).expect("scene");
        });
        rx.recv_timeout(std::time::Duration::from_secs(120))
            .expect("scene")
            .expect("prepared scene");
        s.bind(Bind::Staged).expect("bind");
        assert!(s.finish_scene(g, Ok(())));
    }
    edited
}
/// A refused Add changes nothing the session owns and leaves no file.
fn refuse<'a>(s: &'a mut Sessions, r: &EditRequest) -> Outcome<&'a str> {
    let state = (
        s.export_path(),
        s.dirty(),
        s.can_undo(),
        s.can_redo(),
        s.session_saved_version(),
        private_files(s),
    );
    assert_eq!(add(s, r), Edited::Failed, "{}", s.status);
    assert_eq!(
        (
            s.export_path(),
            s.dirty(),
            s.can_undo(),
            s.can_redo(),
            s.session_saved_version(),
            private_files(s)
        ),
        state
    );
    s.outcome(ferritecad_ui::Language::English)
}
/// `edit` on `source`, naming the Body by its UUID there.
fn peer_add(source: &Path, body: ObjectId, value: &CircularCut, out: &Path) {
    let d = Document::open_read_only(source).expect("source");
    let r = EditRequest {
        source: source.into(),
        expected: crate::sketch_facts::Source::read(&d)
            .expect("version")
            .version,
        changes: ferritecad_fixtures::feature_changes::circular_tool(
            &d,
            body,
            value.center_mm,
            value.radius_mm,
            value.extent.end().expect("end"),
        )
        .expect("tool")
        .changes,
        destination: out.into(),
    };
    super::cut::peer(source, &r, out.parent().expect("parent"), out);
}

/// Replaces a mapped UUID: a blob equal to it, and every CBOR byte string
/// (`0x50` + 16 bytes) of it inside a blob, nested payloads included.
fn remap(blob: &[u8], map: &BTreeMap<Id, Id>) -> Vec<u8> {
    if let Ok(id) = <Id>::try_from(blob)
        && let Some(to) = map.get(&id)
    {
        return to.to_vec();
    }
    let mut out = blob.to_vec();
    for (from, to) in map {
        let needle: Vec<u8> = std::iter::once(0x50).chain(from.iter().copied()).collect();
        let mut i = 0;
        while i + needle.len() <= out.len() {
            if out[i..i + needle.len()] == needle[..] {
                out[i + 1..i + 17].copy_from_slice(to);
                i += needle.len();
            } else {
                i += 1;
            }
        }
    }
    out
}

/// Every row of `table` as column → text, rowid included where SQLite exposes it,
/// `meta.modified_at` set aside, mapped UUIDs replaced. A row with a payload and
/// its hash has the raw hash checked first and is shown with the hash of the
/// mapped payload, so a mismatch anywhere else in the payload still shows.
fn rows(
    db: &rusqlite::Connection,
    table: &str,
    map: &BTreeMap<Id, Id>,
) -> Vec<BTreeMap<String, String>> {
    let quoted = table.replace('"', "\"\"");
    let mut q = db
        .prepare(&format!("SELECT rowid,* FROM \"{quoted}\""))
        .or_else(|_| db.prepare(&format!("SELECT * FROM \"{quoted}\"")))
        .expect("table");
    let columns: Vec<String> = q.column_names().map(str::to_owned).collect();
    q.query_map([], |r| {
        let mut raw = Vec::new();
        for i in 0..columns.len() {
            raw.push(r.get::<_, rusqlite::types::Value>(i)?);
        }
        Ok(raw)
    })
    .expect("rows")
    .collect::<std::result::Result<Vec<_>, _>>()
    .expect("rows")
    .into_iter()
    .map(|raw| {
        let at = |name: &str| columns.iter().position(|c| c == name);
        let payload = match (at("payload"), at("payload_hash")) {
            (Some(p), Some(h)) => match (&raw[p], &raw[h]) {
                (rusqlite::types::Value::Blob(p), hash) => {
                    if let rusqlite::types::Value::Blob(hash) = hash {
                        assert_eq!(
                            ferritecad_types::ContentHash::of_bytes(p).as_bytes(),
                            &hash[..],
                            "raw payload hash in {table}"
                        );
                    }
                    Some((remap(p, map), !matches!(hash, rusqlite::types::Value::Null)))
                }
                _ => None,
            },
            _ => None,
        };
        let mut row = BTreeMap::new();
        for (i, column) in columns.iter().enumerate() {
            if table == "meta" && column == "modified_at" {
                continue;
            }
            let text = match (column.as_str(), &raw[i], &payload) {
                ("payload", _, Some((p, _))) => format!("{:?}", p),
                ("payload_hash", _, Some((p, true))) => format!(
                    "{:?}",
                    ferritecad_types::ContentHash::of_bytes(p).as_bytes()
                ),
                (_, rusqlite::types::Value::Blob(b), _) => format!("{:?}", remap(b, map)),
                (_, other, _) => format!("{other:?}"),
            };
            row.insert(column.clone(), text);
        }
        row
    })
    .collect()
}

/// Every SQL cell of every table under the map (see `rows`), rows sorted.
pub(super) fn sql_mapped(path: &Path, map: &BTreeMap<Id, Id>) -> BTreeMap<String, Vec<String>> {
    let db =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .expect("db");
    let tables: Vec<String> = db
        .prepare("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name")
        .expect("tables")
        .query_map([], |r| r.get(0))
        .expect("names")
        .collect::<std::result::Result<_, _>>()
        .expect("names");
    tables
        .into_iter()
        .map(|table| {
            let mut all: Vec<String> = rows(&db, &table, map)
                .into_iter()
                .map(|row| row.iter().map(|(c, v)| format!("{c}={v};")).collect())
                .collect();
            all.sort();
            (table, all)
        })
        .collect()
}

pub(super) fn ids(path: &Path) -> Vec<(ObjectId, ObjectPayload)> {
    Document::open_read_only(path)
        .expect("document")
        .objects()
        .expect("objects")
        .into_iter()
        .map(|o| (o.id, o.payload))
        .collect()
}

/// Pairs what is new in `ours` (after `before`) with what is new in `theirs`
/// (after `theirs_before`), extending `map`. `adds` new Cut features on each side
/// are paired by their place in the history (`previous`), never by rowid or
/// stored order; each one's profile Sketch by that feature's own `profile`; the
/// Sketch's curves in stored order; then new references by every other cell once
/// the objects and curves are mapped. Nothing old is mapped.
fn pair_new(
    map: &mut BTreeMap<Id, Id>,
    adds: usize,
    before: &Path,
    ours: &Path,
    theirs_before: &Path,
    theirs: &Path,
) {
    let new = |before: &Path, after: &Path| {
        let old: Vec<_> = ids(before).into_iter().map(|o| o.0).collect();
        ids(after)
            .into_iter()
            .filter(|o| !old.contains(&o.0))
            .collect::<BTreeMap<_, _>>()
    };
    let earlier: Vec<Id> = map.keys().copied().collect();
    let (a, b) = (new(before, ours), new(theirs_before, theirs));
    assert_eq!(
        a.len(),
        2 * adds,
        "each Add makes one Cut feature and one tool Sketch"
    );
    assert_eq!(b.len(), 2 * adds);
    let (ha, hb) = (history_of(before, ours), history_of(theirs_before, theirs));
    assert_eq!(
        (ha.len(), hb.len()),
        (adds, adds),
        "the new Cuts are one history chain"
    );
    for (u, v) in ha.into_iter().zip(hb) {
        assert!(map.insert(u.to_bytes(), v.to_bytes()).is_none());
        let (ObjectPayload::Extrude(x), ObjectPayload::Extrude(y)) = (&a[&u], &b[&v]) else {
            unreachable!()
        };
        let (ObjectPayload::Sketch(p), ObjectPayload::Sketch(q)) = (&a[&x.profile], &b[&y.profile])
        else {
            panic!("a new Cut's profile is its new tool Sketch")
        };
        assert!(
            map.insert(x.profile.to_bytes(), y.profile.to_bytes())
                .is_none()
        );
        assert_eq!(p.curves.len(), q.curves.len());
        for (u, v) in p.curves.iter().zip(&q.curves) {
            assert!(map.insert(u.id.to_bytes(), v.id.to_bytes()).is_none());
        }
    }
    check_added_identity_map(map, &earlier, before);
}

/// No pre-existing object identity may enter the newly added identity mapping.
pub(super) fn check_added_identity_map(map: &BTreeMap<Id, Id>, earlier: &[Id], before: &Path) {
    for key in map.keys().filter(|k| !earlier.contains(k)) {
        assert!(
            !ids(before).iter().any(|o| &o.0.to_bytes() == key),
            "an old identity was mapped"
        );
    }
}

pub(super) fn pair_edge_references(
    map: &mut BTreeMap<Id, Id>,
    ours: &ObjectPayload,
    theirs: &ObjectPayload,
) {
    let edges = |payload: &ObjectPayload| match payload {
        ObjectPayload::Fillet(f) => f.edges.clone(),
        ObjectPayload::Chamfer(c) => c.edges.clone(),
        _ => panic!("an edge feature"),
    };
    let (ours, theirs) = (edges(ours), edges(theirs));
    assert_eq!(ours.len(), theirs.len());
    for (ours, theirs) in ours.iter().zip(&theirs) {
        let mut meaning = ours.meaning;
        if let Some(mapped) = map.get(&meaning.producer.to_bytes()) {
            meaning.producer = ObjectId::from_bytes(*mapped).expect("mapped UUID");
        }
        assert_eq!(
            meaning, theirs.meaning,
            "pair by the complete consumed meaning"
        );
        assert!(
            map.insert(ours.id.to_bytes(), theirs.id.to_bytes())
                .is_none()
        );
    }
}

pub(super) fn same_model(ours: &Path, theirs: &Path, map: &BTreeMap<Id, Id>, why: &str) {
    assert_eq!(
        sql_mapped(ours, map),
        sql_mapped(theirs, &BTreeMap::new()),
        "{why}: every SQL cell but modified_at and the proved new-UUID bijection"
    );
}

/// Old identities and cells survive an Add: every old object row is unchanged
/// except the Body (its tip) and nothing else; every old reference is unchanged.
fn assert_allowlist(before: &Path, after: &Path, body: ObjectId, added: ObjectId) {
    let old: BTreeMap<_, _> = ids(before).into_iter().collect();
    let new: BTreeMap<_, _> = ids(after).into_iter().collect();
    for (id, payload) in &old {
        let now = new.get(id).expect("an old object vanished");
        if *id == body {
            let (ObjectPayload::Body(was), ObjectPayload::Body(is)) = (payload, now) else {
                panic!("Body")
            };
            assert_ne!(was.tip_feature, Some(added));
            assert_eq!(is.tip_feature, Some(added), "the Body tip is the new Cut");
        } else {
            assert_eq!(payload, now, "old object {id} changed");
        }
    }
    let ObjectPayload::Extrude(cut) = &new[&added] else {
        panic!("the new Cut is an Extrude")
    };
    let ObjectPayload::Body(was) = &old[&body] else {
        panic!("Body")
    };
    assert_eq!(
        cut.previous, was.tip_feature,
        "its predecessor is the old tip"
    );
    // A Cut names the result it modifies; the Body names its tip (domain rule).

    assert_eq!(cut.operation, ferritecad_document::SolidOperation::Cut);
    for r in refs(before) {
        assert!(refs(after).contains(&r), "old name {:?} changed", r);
    }
}

fn added_feature(before: &Path, after: &Path) -> ObjectId {
    let old: Vec<_> = ids(before).into_iter().map(|o| o.0).collect();
    ids(after)
        .into_iter()
        .find(|o| !old.contains(&o.0) && matches!(o.1, ObjectPayload::Extrude(_)))
        .expect("new Cut")
        .0
}

fn cut_ids(path: &Path) -> Vec<ObjectId> {
    crate::sketch_facts::read(path)
        .expect("reading")
        .cut_features
        .iter()
        .filter_map(|c| c.saved.as_ref().map(|s| s.feature))
        .collect()
}

const SECOND: (&str, &str, &str, Option<&str>) = ("66.5", "10.75", "1.875", None);

fn gate(name: &str) {
    if !native() {
        return;
    }
    let (root, source, opened) = fixture(3);
    let original = std::fs::read(&source).expect("source");
    cold(&source);
    let body = opened.cut_bodies[0].body;
    let mut s = Sessions::default();
    s.adopt(crate::sessions::test_open::open(&source).expect("session"));
    // Dirty base: height, then the left wall's two vertices.
    apply_native(&mut s, selected(&opened, 0).base_feature, 15.25);
    let peer_height = root.path().join("peer-height.fcad");
    {
        let request = crate::tests::apply::expression_request(
            &selected(&opened, 0).base_feature.to_string(),
            "extrude_distance",
            "15.25",
            "mm",
        );
        cli(&[
            "edit".as_ref(),
            source.as_os_str(),
            "--expect-version".as_ref(),
            opened.version.content.to_string().as_ref(),
            "--request".as_ref(),
            request.path().as_os_str(),
            "--output".as_ref(),
            peer_height.as_os_str(),
        ])
    };
    let current = s.export_path().expect("current");
    let reading = crate::sketch_facts::read(&current).expect("reading");
    let base = crate::transaction_tests::line_sketch(&reading);
    let mut v = ferritecad_jobs::EditRequest {
        changes: crate::transaction_tests::vertex_changes(
            &(current),
            base,
            &(crate::transaction_tests::stored_vertices(&reading, base)),
        ),
        source: current,
        expected: reading.version,
        destination: PathBuf::new(),
    };
    let mut vertices = crate::transaction_tests::vertices(&v);
    for p in &mut vertices {
        if p.start_mm[0] == -2.5 {
            p.start_mm[0] = -3.75;
        }
    }
    v.changes = crate::transaction_tests::vertex_changes(
        &v.source,
        crate::transaction_tests::sketch(&v),
        &vertices,
    );
    apply_sketch_native(&mut s, v.clone());
    let mut peer_before = root.path().join("peer-vertices.fcad");
    sketch_peer(&peer_height, &v, root.path(), &peer_before);
    let mut map = BTreeMap::new();
    same_model(&s.export_path().expect("base"), &peer_before, &map, "base");
    let before_cuts = s.export_path().expect("before Cuts");
    let mut accepted = vec![before_cuts.clone()];
    let mut added = Vec::new();

    // Two Adds through the form's own widgets: a Blind pocket, then ThroughAll.
    for (step, typed) in [("19.25", "30.5", "2.125", Some("4.875")), SECOND]
        .into_iter()
        .enumerate()
    {
        let current = s.export_path().expect("current");
        let reading = crate::sketch_facts::read(&current).expect("reading");
        let (mut form, r) = typed_add(&current, &reading, &s, typed);
        assert_eq!(r.addition().1, body, "the Body is its saved UUID");
        assert_eq!(r.expected, reading.version);
        let independent = root.path().join(format!("peer-add-{step}.fcad"));
        super::cut::peer(&peer_before, &r, root.path(), &independent);
        let exact = root.path().join(format!("exact-add-{step}.fcad"));
        super::cut::peer(&current, &r, root.path(), &exact);
        assert!(matches!(add(&mut s, &r), Edited::Show(_)), "{}", s.status);
        form.finish_session_change();
        assert!(!form.active(), "the form outlived the picture it described");
        let applied = s.export_path().expect("added");
        assert!(s.dirty());
        assert_eq!(
            std::fs::read(&source).expect("source"),
            original,
            "Add wrote the file"
        );
        let feature = added_feature(&current, &applied);
        assert_allowlist(&current, &applied, body, feature);
        assert!(
            cut_ids(&applied).contains(&feature),
            "Edit cut offers the new Cut"
        );
        assert_eq!(
            selected(&crate::sketch_facts::read(&applied).expect("r"), 0)
                .tools
                .last()
                .map(|t| t.feature),
            Some(feature)
        );
        let mut exact_map = BTreeMap::new();
        pair_new(&mut exact_map, 1, &current, &applied, &current, &exact);
        same_model(
            &applied,
            &exact,
            &exact_map,
            "Add against the CLI on the same snapshot",
        );
        pair_new(&mut map, 1, &current, &applied, &peer_before, &independent);
        same_model(
            &applied,
            &independent,
            &map,
            "Add against the independent CLI chain",
        );
        accepted.push(applied);
        added.push(feature);
        peer_before = independent;
    }

    // Edit the second new Cut through §30F's own form and worker.
    let current = s.export_path().expect("current");
    let reading = crate::sketch_facts::read(&current).expect("reading");
    let index = selected(&reading, 0)
        .tools
        .iter()
        .position(|t| t.feature == added[1])
        .expect("new Cut is a tool");
    let (mut form, r) = typed_cut(&current, &reading, &s, index, "66.25", "2", None);
    assert_eq!(r.cut_id(), added[1]);
    let mut theirs = r.clone();
    let back = |id: &Id| -> Id { map[id] };
    for change in &mut theirs.changes {
        match change {
            ferritecad_document::EditChange::SetCurveGeometry { sketch, curve, .. } => {
                *sketch = ObjectId::from_bytes(back(&sketch.to_bytes())).expect("sketch");
                *curve = ferritecad_types::StableEntityId::from_bytes(back(&curve.to_bytes()))
                    .expect("curve");
            }
            ferritecad_document::EditChange::SetEndCondition { object, .. } => {
                *object = ObjectId::from_bytes(back(&object.to_bytes())).expect("Cut")
            }
            _ => panic!("Cut request"),
        }
    }
    let edited_peer = root.path().join("peer-edit.fcad");
    peer(&peer_before, &theirs, root.path(), &edited_peer);
    assert!(matches!(apply(&mut s, &r), Edited::Show(_)), "{}", s.status);
    form.finish_session_change();
    let edited = s.export_path().expect("edited");
    same_model(&edited, &edited_peer, &map, "the new Cut edited");
    accepted.push(edited.clone());
    peer_before = edited_peer;

    // Unsaved exports are the accepted model, and the mesh is read here.
    let (stl, fbx) = export_bytes(&edited, &source, root.path(), "unsaved");
    assert_eq!(
        (stl.clone(), fbx.clone()),
        peer_bytes(&peer_before, root.path(), "peer-unsaved"),
        "unsaved STL/FBX against the CLI"
    );
    let exact = cold(&edited);
    let approx = mesh(&stl, &edited);

    // Undo/Redo within one session: no remap at all, and discovery follows.
    for expected in accepted.iter().rev().skip(1) {
        move_native(&mut s, true);
        let now = s.export_path().expect("Undo");
        assert_eq!(super::cut::sql(&now), super::cut::sql(expected));
    }
    let now = s.export_path().expect("before Cuts");
    assert!(
        added.iter().all(|f| !cut_ids(&now).contains(f)),
        "undone Cuts left discovery"
    );
    move_native(&mut s, true);
    move_native(&mut s, true);
    assert!(!s.dirty());
    move_native(&mut s, false);
    move_native(&mut s, false);
    for expected in accepted.iter().skip(1) {
        move_native(&mut s, false);
        assert_eq!(
            super::cut::sql(&s.export_path().expect("Redo")),
            super::cut::sql(expected),
            "Redo returns the very same UUIDs"
        );
    }
    assert!(
        added
            .iter()
            .all(|f| cut_ids(&s.export_path().expect("Redo")).contains(f))
    );
    assert_eq!(std::fs::read(&source).expect("source"), original);

    // Save, cold rebuild, reopen.
    saved(&mut s, SaveTarget::InPlace);
    same_model(&source, &peer_before, &map, "Save");
    // Both Adds paired at once from the saved file alone, as a window comparison
    // must: the same bijection as step by step.
    let mut whole = BTreeMap::new();
    let peer_base = root.path().join("peer-vertices.fcad");
    pair_new(
        &mut whole,
        2,
        &before_cuts,
        &source,
        &peer_base,
        &peer_before,
    );
    assert_eq!(whole, map, "history-order pairing is the step-by-step one");
    cold(&source);
    let reopened = crate::sessions::test_open::open(&source).expect("reopen");
    assert!(!reopened.is_dirty());
    drop(reopened);
    if let Some(dir) = std::env::var_os("FCAD_ADD_CUT_SESSION_ARTIFACTS") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).expect("artifacts");
        std::fs::write(dir.join(format!("{name}.stl")), &stl).expect("stl");
        std::fs::write(dir.join(format!("{name}.fbx")), &fbx).expect("fbx");
        std::fs::write(
            dir.join(format!("{name}.metrics.txt")),
            format!("analytical_mm3={exact:.9} stl_mm3={approx:.9}\n"),
        )
        .expect("metrics");
    }

    // From Undo of the edit: refusals keep everything, the draft included.
    move_native(&mut s, true);
    assert!(s.can_redo());
    let current = s.export_path().expect("current");
    let reading = crate::sketch_facts::read(&current).expect("reading");
    let (form, mut r) = typed_add(
        &current,
        &reading,
        &s,
        ("8.5", "44.25", "1.5", Some("3.25")),
    );
    let draft = draft_state(&form);
    let fresh = r.clone();
    r.expected = opened.version;
    assert!(
        refuse(&mut s, &r)
            .text
            .contains("document changed after this form was opened"),
        "stale form"
    );
    r = fresh.clone();
    r.changes = (CircularCut {
        center_mm: [66.5, 10.75],
        radius_mm: 1.875,
        extent: CutExtent::ThroughAll,
    })
    .additions(reading.cut_bodies[0].target.as_ref().expect("target"))
    .expect("changes");
    let repeated = refuse(&mut s, &r).details.expect("rebuild details");
    let duplicate = r
        .changes
        .iter()
        .find_map(|change| match change {
            ferritecad_document::EditChange::AddFeature { object, .. } => Some(*object),
            ferritecad_document::EditChange::AddParameter { .. }
            | ferritecad_document::EditChange::SetParameter { .. }
            | ferritecad_document::EditChange::RenameObject { .. }
            | ferritecad_document::EditChange::RenameParameter { .. }
            | ferritecad_document::EditChange::RemoveObject { .. }
            | ferritecad_document::EditChange::SetSuppressed { .. }
            | ferritecad_document::EditChange::SetRollback { .. }
            | ferritecad_document::EditChange::SetExpressionText { .. }
            | ferritecad_document::EditChange::SetSplit { .. }
            | ferritecad_document::EditChange::SetSizes(_)
            | ferritecad_document::EditChange::RemoveSizes { .. }
            | ferritecad_document::EditChange::SetDrawing(_)
            | ferritecad_document::EditChange::SetMaterial { .. }
            | ferritecad_document::EditChange::SetMotion { .. }
            | ferritecad_document::EditChange::AddStep { .. }
            | ferritecad_document::EditChange::ReplaceStep { .. }
            | ferritecad_document::EditChange::SetCopySource { .. }
            | ferritecad_document::EditChange::SetCombineTools { .. }
            | ferritecad_document::EditChange::SetKeepTools { .. }
            | ferritecad_document::EditChange::SetKeepSelection { .. }
            | ferritecad_document::EditChange::AddDatumPoint { .. }
            | ferritecad_document::EditChange::AddDatumAxis { .. }
            | ferritecad_document::EditChange::AddDatumPlane { .. }
            | ferritecad_document::EditChange::SetDatumFace { .. }
            | ferritecad_document::EditChange::SetDatumPoint { .. }
            | ferritecad_document::EditChange::SetDatumAxis { .. }
            | ferritecad_document::EditChange::SetDatumPlane { .. }
            | ferritecad_document::EditChange::AddBody { .. }
            | ferritecad_document::EditChange::SetRegions { .. }
            | ferritecad_document::EditChange::SetLoftProfiles { .. }
            | ferritecad_document::EditChange::SetLoftRuled { .. }
            | ferritecad_document::EditChange::SetHelixHandedness { .. }
            | ferritecad_document::EditChange::SetSweepProfile { .. }
            | ferritecad_document::EditChange::SetPipe { .. }
            | ferritecad_document::EditChange::SetSweepPath { .. }
            | ferritecad_document::EditChange::SetHelixAxis { .. }
            | ferritecad_document::EditChange::SetOperation { .. }
            | ferritecad_document::EditChange::SetReversed { .. }
            | ferritecad_document::EditChange::SetRevolveAxis { .. }
            | ferritecad_document::EditChange::SetRevolveExtent { .. }
            | ferritecad_document::EditChange::AddSketch { .. }
            | ferritecad_document::EditChange::SetEdges { .. }
            | ferritecad_document::EditChange::SetFilletVariable { .. }
            | ferritecad_document::EditChange::SetHoleExtent { .. }
            | ferritecad_document::EditChange::SetThread { .. }
            | ferritecad_document::EditChange::SetSnapStyle { .. }
            | ferritecad_document::EditChange::SetGridOptions { .. }
            | ferritecad_document::EditChange::SetHoleScrew { .. }
            | ferritecad_document::EditChange::SetHoleHead { .. }
            | ferritecad_document::EditChange::SetRib { .. }
            | ferritecad_document::EditChange::SetBoss { .. }
            | ferritecad_document::EditChange::SetHoleDirection { .. }
            | ferritecad_document::EditChange::SetDraftDirection { .. }
            | ferritecad_document::EditChange::SetDraftPlane { .. }
            | ferritecad_document::EditChange::SetPatternSource { .. }
            | ferritecad_document::EditChange::SetPatternSecond { .. }
            | ferritecad_document::EditChange::SetPatternGeometry { .. }
            | ferritecad_document::EditChange::SetShellDirection { .. }
            | ferritecad_document::EditChange::SetFaces { .. }
            | ferritecad_document::EditChange::SetEndCondition { .. }
            | ferritecad_document::EditChange::SetExpression { .. }
            | ferritecad_document::EditChange::ReplaceProjection { .. }
            | ferritecad_document::EditChange::DetachProjection { .. }
            | ferritecad_document::EditChange::AddCurve { .. }
            | ferritecad_document::EditChange::TrimCurve { .. }
            | ferritecad_document::EditChange::ExtendCurve { .. }
            | ferritecad_document::EditChange::FilletCorner { .. }
            | ferritecad_document::EditChange::ChamferCorner { .. }
            | ferritecad_document::EditChange::MirrorCurves { .. }
            | ferritecad_document::EditChange::OffsetCurves { .. }
            | ferritecad_document::EditChange::RemoveCurve { .. }
            | ferritecad_document::EditChange::SetConstruction { .. }
            | ferritecad_document::EditChange::SetCurveGeometry { .. }
            | ferritecad_document::EditChange::AddConstraint { .. }
            | ferritecad_document::EditChange::SetReference { .. }
            | ferritecad_document::EditChange::RemoveConstraint { .. }
            | ferritecad_document::EditChange::Assembly(_) => None,
        })
        .expect("new Cut identity");
    assert!(repeated.contains(&duplicate.to_string()), "{repeated}");
    assert!(repeated.contains("removed no material"), "{repeated}");
    if let ferritecad_document::EditChange::AddSketch { sketch, .. } = &mut r.changes[0] {
        sketch.curves[0].geometry = ferritecad_document::SketchGeometry::Circle {
            center: ferritecad_document::Point2::new(70., 42.).expect("point"),
            radius: 1.875,
        };
    }
    let outside = refuse(&mut s, &r).details.expect("rebuild details");
    assert!(outside.contains(&r.addition().0.to_string()), "{outside}");
    let saved_bytes = std::fs::read(&source).expect("saved");
    // 0 cancel after the answer, 1 stale answer, 2 failed scene, 3 failed GPU,
    // 4 cancel before the answer.
    for mode in 0..5 {
        let state = (
            s.export_path(),
            s.dirty(),
            s.can_undo(),
            s.can_redo(),
            s.session_saved_version(),
            private_files(&s),
        );
        let (g, rx) = start(&mut s, &fresh);
        if mode == 4 {
            assert!(s.cancel());
        }
        let answer = rx.recv().expect("result");
        match mode {
            0 => {
                s.cancel();
                assert_eq!(s.finish_apply(g, answer), Edited::Failed);
            }
            1 => {
                assert_eq!(s.finish_apply(g + 1, answer), Edited::Ignore);
                s.finish_apply(g, Err(CadError::Cancelled));
            }
            4 => {
                assert_eq!(s.finish_apply(g, answer), Edited::Failed);
                assert!(s.status.contains("Cancelled"), "{}", s.status);
            }
            _ => {
                assert!(matches!(s.finish_apply(g, answer), Edited::Show(_)));
                s.finish_scene(
                    g,
                    Err(CadError::kernel(if mode == 2 {
                        "scene preparation failed"
                    } else {
                        "GPU preparation failed"
                    })),
                );
            }
        }
        assert_eq!(
            (
                s.export_path(),
                s.dirty(),
                s.can_undo(),
                s.can_redo(),
                s.session_saved_version(),
                private_files(&s)
            ),
            state,
            "mode {mode}"
        );
        assert_eq!(
            draft_state(&form),
            draft,
            "the typed draft survives mode {mode}"
        );
        assert_eq!(std::fs::read(&source).expect("source"), saved_bytes);
    }
    // A third Add after Undo is accepted: Redo goes; Save As keeps the old file.
    assert!(matches!(add(&mut s, &fresh), Edited::Show(_)));
    assert!(!s.can_redo());
    let branch = root.path().join("branch.fcad");
    saved(&mut s, SaveTarget::As(branch.clone()));
    assert_eq!(std::fs::read(&source).expect("source"), saved_bytes);
    cold(&branch);
    assert_eq!(cut_ids(&branch).len(), 6);
    let peer_branch = root.path().join("peer-branch.fcad");
    let peer_base = root.path().join("peer-add-1.fcad");
    super::cut::peer(&peer_base, &fresh, root.path(), &peer_branch);
    pair_new(&mut map, 1, &accepted[2], &branch, &peer_base, &peer_branch);
    same_model(&branch, &peer_branch, &map, "the branch saved as");
    let (branch_stl, branch_fbx) = export_bytes(&branch, &branch, root.path(), "branch");
    assert_eq!(
        (branch_stl.clone(), branch_fbx.clone()),
        peer_bytes(&peer_branch, root.path(), "peer-branch"),
        "branch STL/FBX against the CLI"
    );
    let (exact, approx) = (cold(&branch), mesh(&branch_stl, &branch));
    if let Some(dir) = std::env::var_os("FCAD_ADD_CUT_SESSION_ARTIFACTS") {
        let dir = PathBuf::from(dir);
        std::fs::write(dir.join(format!("{name}-branch.stl")), &branch_stl).expect("stl");
        std::fs::write(dir.join(format!("{name}-branch.fbx")), &branch_fbx).expect("fbx");
        std::fs::write(
            dir.join(format!("{name}-branch.metrics.txt")),
            format!("analytical_mm3={exact:.9} stl_mm3={approx:.9}\n"),
        )
        .expect("metrics");
    }

    // The window comparator's own positive run and negative controls, on files
    // this session worker wrote in the window's layout. Not window evidence.
    let layout = root.path().join("layout");
    std::fs::create_dir_all(layout.join("source")).expect("layout");
    let put = |name: &str, bytes: &[u8]| std::fs::write(layout.join(name), bytes).expect(name);
    put("source/cuts.fcad", &original);
    put("after-add.fcad", &original);
    put("after-refusal.fcad", &saved_bytes);
    put("unsaved.stl", &stl);
    put("unsaved.fbx", &fbx);
    let undo = export_bytes(&accepted[2], &source, root.path(), "undo").0;
    put("undo.stl", &undo);
    put("saved.fcad", &saved_bytes);
    put("branch.fcad", &std::fs::read(&branch).expect("branch"));
    put(
        "after-saveas.fcad",
        &std::fs::read(&source).expect("after Save As"),
    );
    compare_gui(&layout);
}

/// §30I: actual window files against a temporary CLI chain from the untouched
/// source: height 15.25, left wall −3.75, two Adds, an edit of the second, the
/// Undo state, and a branch with a third Add. New UUIDs only by `pair_new`.
fn compare_gui(root: &Path) {
    // No peer job may fill a missing real output, even accidentally.
    let required = [
        "after-add.fcad",
        "after-refusal.fcad",
        "unsaved.stl",
        "unsaved.fbx",
        "undo.stl",
        "saved.fcad",
        "branch.fcad",
        "after-saveas.fcad",
    ];
    for name in required {
        assert!(root.join(name).is_file(), "missing real GUI output: {name}");
    }
    let source = root.join("source/cuts.fcad");
    let original = std::fs::read(&source).expect("source");
    assert_eq!(
        std::fs::read(root.join("after-add.fcad")).expect("Add source"),
        original,
        "Add cut wrote the user's file"
    );
    let saved_bytes = std::fs::read(root.join("saved.fcad")).expect("saved");
    assert_eq!(
        std::fs::read(root.join("after-refusal.fcad")).expect("refusal source"),
        saved_bytes,
        "a refusal wrote the user's file"
    );
    assert_eq!(
        std::fs::read(root.join("after-saveas.fcad")).expect("previous file"),
        saved_bytes,
        "Save As wrote the previous file"
    );
    let tmp = tempfile::tempdir().expect("peer root");
    let reading = crate::sketch_facts::read(&source).expect("reading");
    let body = reading.cut_bodies[0].body;
    let height = tmp.path().join("height.fcad");
    {
        let request = crate::tests::apply::expression_request(
            &selected(&reading, 0).base_feature.to_string(),
            "extrude_distance",
            "15.25",
            "mm",
        );
        cli(&[
            "edit".as_ref(),
            source.as_os_str(),
            "--expect-version".as_ref(),
            reading.version.content.to_string().as_ref(),
            "--request".as_ref(),
            request.path().as_os_str(),
            "--output".as_ref(),
            height.as_os_str(),
        ])
    };
    let reading = crate::sketch_facts::read(&height).expect("height reading");
    let sketch = crate::transaction_tests::line_sketch(&reading);
    let mut vertices = crate::transaction_tests::stored_vertices(&reading, sketch);
    for p in &mut vertices {
        if p.start_mm[0] == -2.5 {
            p.start_mm[0] = -3.75;
        }
    }
    let v = ferritecad_jobs::EditRequest {
        changes: crate::transaction_tests::vertex_changes(&(height.clone()), sketch, &(vertices)),
        source: height.clone(),
        expected: reading.version,
        destination: PathBuf::new(),
    };
    let base = tmp.path().join("base.fcad");
    sketch_peer(&height, &v, tmp.path(), &base);
    let cut = |x: f64, y: f64, radius_mm: f64, depth: Option<f64>| CircularCut {
        center_mm: [x, y],
        radius_mm,
        extent: depth.map_or(CutExtent::ThroughAll, |depth_mm| CutExtent::Blind {
            depth_mm,
        }),
    };
    let first = tmp.path().join("first.fcad");
    peer_add(&base, body, &cut(19.25, 30.5, 2.125, Some(4.875)), &first);
    let second = tmp.path().join("second.fcad");
    peer_add(&first, body, &cut(66.5, 10.75, 1.875, None), &second);
    let reading = crate::sketch_facts::read(&second).expect("second reading");
    let index = selected(&reading, 0)
        .tools
        .iter()
        .position(|t| t.feature == added_feature(&first, &second))
        .expect("the second new Cut");
    let s = selected(&reading, index);
    let edit = EditRequest {
        source: second.clone(),
        expected: reading.version,
        changes: (crate::feature_facts::CircularCut {
            center_mm: [66.25, s.center_mm[1]],
            radius_mm: 2.,
            extent: s.extent,
        })
        .changes(&s)
        .expect("Cut changes"),
        destination: PathBuf::new(),
    };
    let last = tmp.path().join("last.fcad");
    peer(&second, &edit, tmp.path(), &last);
    let peer_branch = tmp.path().join("branch.fcad");
    peer_add(
        &second,
        body,
        &cut(8.5, 44.25, 1.5, Some(3.25)),
        &peer_branch,
    );

    let saved = root.join("saved.fcad");
    let mut map = BTreeMap::new();
    pair_new(&mut map, 2, &source, &saved, &base, &last);
    same_model(&saved, &last, &map, "saved window file");
    let branch = root.join("branch.fcad");
    let mut branch_map = BTreeMap::new();
    pair_new(&mut branch_map, 3, &source, &branch, &base, &peer_branch);
    same_model(&branch, &peer_branch, &branch_map, "window branch");
    for (ours, theirs) in &map {
        if let Some(other) = branch_map.get(ours) {
            assert_eq!(
                other, theirs,
                "one session, one identity for the shared Adds"
            );
        }
    }
    let actual = (
        std::fs::read(root.join("unsaved.stl")).expect("stl"),
        std::fs::read(root.join("unsaved.fbx")).expect("fbx"),
    );
    assert_eq!(actual, peer_bytes(&last, tmp.path(), "last-export"));
    assert_eq!(
        std::fs::read(root.join("undo.stl")).expect("Undo"),
        peer_bytes(&second, tmp.path(), "undo-export").0
    );
    cold(&saved);
    cold(&branch);
    mesh(&actual.0, &saved);

    // A rejected control's panic message is silenced: inside the gated tests any
    // output would split the harness's `test … ... ok` line the CI gates read.
    let control = |name: &str, f: &dyn Fn()| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let rejected = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).is_err();
        std::panic::set_hook(previous);
        assert!(rejected, "negative control {name} accepted");
    };
    control("missing", &|| {
        assert!(root.join("absent-real-output.stl").is_file());
    });
    control("original instead of Save", &|| {
        let mut m = BTreeMap::new();
        pair_new(&mut m, 2, &source, &source, &base, &last);
    });
    control("unedited new Cut", &|| {
        same_model(&saved, &second, &map, "x")
    });
    control("wrong branch", &|| {
        same_model(&saved, &peer_branch, &map, "x")
    });
    control("stale export", &|| {
        assert_eq!(actual, peer_bytes(&second, tmp.path(), "wrong-export"))
    });
    // Swapping the two new Cuts' identities is not the bijection.
    let swapped = {
        let ours = history_of(&source, &saved);
        let mut m = map.clone();
        let (a, b) = (m[&ours[0].to_bytes()], m[&ours[1].to_bytes()]);
        m.insert(ours[0].to_bytes(), b);
        m.insert(ours[1].to_bytes(), a);
        m
    };
    control("swapped new identities", &|| {
        same_model(&saved, &last, &swapped, "x")
    });
    let corrupt = tmp.path().join("corrupt.fcad");
    std::fs::copy(&saved, &corrupt).expect("control");
    let db = rusqlite::Connection::open(&corrupt).expect("db");
    db.execute(
        "UPDATE objects SET payload_hash=zeroblob(32) WHERE id=?1",
        [history_of(&source, &saved)[1].to_bytes().as_slice()],
    )
    .expect("corrupt hash");
    drop(db);
    control("raw hash", &|| same_model(&corrupt, &last, &map, "x"));
}

/// The Cuts new in `after` (since `before`), in history order: each one's
/// predecessor is the one before it, the first follows an old feature.
fn history_of(before: &Path, after: &Path) -> Vec<ObjectId> {
    let old: Vec<_> = ids(before).into_iter().map(|o| o.0).collect();
    let new: BTreeMap<_, _> = ids(after)
        .into_iter()
        .filter(|o| !old.contains(&o.0))
        .collect();
    let mut order: Vec<ObjectId> = Vec::new();
    loop {
        let next: Vec<_> = new
            .iter()
            .filter(|(id, p)| match p {
                ObjectPayload::Extrude(e) if !order.contains(id) => match order.last() {
                    Some(last) => e.previous == Some(*last),
                    None => e.previous.is_some_and(|p| !new.contains_key(&p)),
                },
                _ => false,
            })
            .collect();
        assert!(next.len() <= 1, "the new Cuts branch");
        let Some((id, ObjectPayload::Extrude(e))) = next.first() else {
            return order;
        };
        assert_eq!(e.operation, ferritecad_document::SolidOperation::Cut);
        order.push(**id);
    }
}

#[test]
fn native_dirty_base_two_adds_edit_history_save_branch_match_cli() {
    gate("add-cut-history");
}

/// At 16 Cuts the 17th is the domain's refusal; nothing moves.
#[test]
fn native_seventeenth_cut_builds_and_keeps_history() {
    if !native() {
        return;
    }
    let (_root, source, reading) = fixture(16);
    assert!(
        reading.cut_bodies[0].refusal.is_none(),
        "stored outline is available"
    );
    let mut s = Sessions::default();
    s.adopt(crate::sessions::test_open::open(&source).expect("session"));
    let r = EditRequest {
        source: source.clone(),
        expected: reading.version,
        changes: (CircularCut {
            center_mm: [66.5, 10.75],
            radius_mm: 1.875,
            extent: CutExtent::ThroughAll,
        })
        .additions(reading.cut_bodies[0].target.as_ref().expect("target"))
        .expect("changes"),
        destination: PathBuf::new(),
    };
    assert!(matches!(add(&mut s, &r), Edited::Show(_)), "{}", s.status);
    assert_eq!(
        selected(
            &crate::sketch_facts::read(&s.export_path().expect("current")).expect("reading"),
            0
        )
        .tools
        .len(),
        17
    );
}

/// A constrained base is not a Cut base, also after constraints were applied
/// through the session without Save; the support is not widened.
#[test]
fn native_constrained_base_accepts_add_after_an_unsaved_constraint_apply() {
    if !native() {
        return;
    }
    if !ferritecad_sketch_solver::is_available() {
        ferritecad_fixtures::native_dependencies(&[(false, "PLANEGCS")]);
        return;
    }
    let (_root, source, opened) = fixture(0);
    assert!(
        opened.cut_bodies[0].refusal.is_none(),
        "an unconstrained base can be cut"
    );
    let mut s = Sessions::default();
    s.adopt(crate::sessions::test_open::open(&source).expect("session"));
    let base = crate::transaction_tests::line_sketch(&opened);
    apply_constraints_native(
        &mut s,
        &ferritecad_jobs::EditRequest {
            changes: crate::transaction_tests::constraint_changes(
                &(source.clone()),
                base,
                &(ferritecad_document::SketchConstraintEdits {
                    remove: vec![],
                    add: vec![ferritecad_document::AddSketchConstraint::Line(
                        ferritecad_document::AddLineConstraint::Line {
                            curve: crate::transaction_tests::stored_vertices(&opened, base)[0]
                                .curve_id,
                            kind: ferritecad_document::LineConstraintKind::Horizontal,
                        },
                    )],
                }),
            ),
            source: source.clone(),
            expected: opened.version,
            destination: PathBuf::new(),
        },
    );
    assert!(s.dirty());
    let current = s.export_path().expect("constrained");
    let reading = crate::sketch_facts::read(&current).expect("reading");
    assert!(
        reading.cut_bodies[0].refusal.is_none(),
        "the catalogue still refuses"
    );
    assert!(
        crate::creates::Creates::default().sketch.cuts.begin(
            &current,
            &reading,
            reading.cut_bodies[0].body
        ),
        "the Add form opened on a constrained base"
    );
    let r = EditRequest {
        source: current,
        expected: reading.version,
        changes: (CircularCut {
            center_mm: [19.25, 30.5],
            radius_mm: 2.125,
            extent: CutExtent::Blind { depth_mm: 4.875 },
        })
        .additions(reading.cut_bodies[0].target.as_ref().expect("target"))
        .expect("changes"),
        destination: PathBuf::new(),
    };
    assert!(matches!(add(&mut s, &r), Edited::Show(_)), "{}", s.status);
}

#[test]
fn a_refused_add_cut_leaves_no_publication() {
    let (_root, source, reading) = fixture(3);
    let bytes = std::fs::read(&source).expect("source");
    let mut s = Sessions::default();
    s.adopt(test_open::topology(&source, &std::env::temp_dir()).expect("session"));
    let (_form, r) = typed_add(
        &source,
        &reading,
        &s,
        ("19.25", "30.5", "2.125", Some("4.875")),
    );
    let shapes = test_open::fail_next(&s, "extrude_count");
    let (g, rx) = start(&mut s, &r);
    let error = rx.recv().expect("answer").expect_err("refusal");
    assert_eq!(error.kind(), ferritecad_types::ErrorKind::Kernel);
    assert_eq!(s.finish_apply(g, Err(error)), Edited::Failed);
    assert!(!s.dirty() && !s.can_undo() && !s.can_redo());
    assert_eq!(private_files(&s).len(), 1);
    assert_eq!(std::fs::read(&source).expect("source"), bytes);
    test_open::retry(&mut s, &r, "extrude_count", 1, shapes);
}

#[test]
fn mixed_add_cut_uses_occt_without_solver() {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
        || ferritecad_sketch_solver::is_available()
    {
        return;
    }
    gate("mixed-add-cut");
}

#[test]
fn native_compare_real_add_cut_gui_artifacts_with_negative_controls() {
    let Some(root) = std::env::var_os("FCAD_30I_GUI_DIR") else {
        eprintln!("skipped: requires real GUI artifacts");
        return;
    };
    assert!(native());
    compare_gui(Path::new(&root));
    println!("FCAD_30I_GUI_COMPARE_OK negative_controls=7 all_SQL_cells=true");
}
