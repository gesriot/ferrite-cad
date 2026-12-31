// SPDX-License-Identifier: MIT
//! §30J: a new Fillet added through the session's real worker, compared with the
//! shipped CLI. Each side mints its own UUIDs for what is new; only a proved
//! bijection of genuinely new identities is applied (new Fillets by their place in
//! the history, then new references by every other cell), never to an old UUID, a
//! whole payload or an order. Undo/Redo is compared with no remap.
use super::add_cut::{Id, check_added_identity_map, ids, same_model};
use super::cut::refs;
use super::fillet::{
    apply as apply_radius, cold, history, mesh, peer as radius_peer, saved, state,
};
use super::*;
use crate::feature_facts::EdgeFillet;
use crate::feature_tests::RequestFacts;
use crate::fillets::tests::add_session::{add_draft_state, typed_add};
use crate::fillets::tests::session_apply::{fixture, typed_radius, visible_outcome};
use ferritecad_document::ObjectPayload;
use ferritecad_jobs::EditRequest;
use std::collections::BTreeMap;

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
pub(super) fn add(s: &mut Sessions, r: &EditRequest) -> Edited {
    let (g, rx) = start(s, r);
    let edited = s.finish_apply(
        g,
        rx.recv_timeout(std::time::Duration::from_secs(120))
            .expect("answer"),
    );
    if let Edited::Show(_) = &edited {
        let (tx, rx) = mpsc::channel();
        s.draw_staged(g, move |v| tx.send(v).expect("scene"));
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
    let before = state(s);
    assert_eq!(add(s, r), Edited::Failed, "{}", s.status);
    assert_eq!(state(s), before);
    s.outcome(ferritecad_ui::Language::English)
}
/// The same named edge and amount through `edit` on the current snapshot.
fn peer_add(source: &Path, body: ObjectId, value: &EdgeFillet, out: &Path) {
    let d = Document::open_read_only(source).expect("source");
    let r = EditRequest {
        source: source.into(),
        expected: crate::sketch_facts::Source::read(&d)
            .expect("version")
            .version,
        changes: vec![ferritecad_document::EditChange::AddFeature {
            object: ObjectId::new(),
            body,
            name: Some("Fillet".into()),
            feature: value.feature().expect("feature"),
        }],
        destination: out.into(),
    };
    super::cut::peer(source, &r, out.parent().expect("parent"), out);
}

/// The Fillets new in `after` (since `before`), in history order: each one's
/// `previous` is the one before it, the first follows an old feature.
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
                ObjectPayload::Fillet(f) if !order.contains(id) => match order.last() {
                    Some(last) => f.previous == *last,
                    None => !new.contains_key(&f.previous),
                },
                _ => false,
            })
            .collect();
        assert!(next.len() <= 1, "the new Fillets branch");
        let Some((id, _)) = next.first() else {
            return order;
        };
        order.push(**id);
    }
}

/// Pairs what is new in `ours` (after `before`) with what is new in `theirs`
/// (after `theirs_before`), extending `map`: `adds` new Fillets on each side by
/// their place in the history (never by rowid, ordinal or name), then every new
/// reference by all its other cells. Nothing old is mapped.
fn pair_fillets(
    map: &mut BTreeMap<Id, Id>,
    adds: usize,
    before: &Path,
    ours: &Path,
    theirs_before: &Path,
    theirs: &Path,
) {
    let earlier: Vec<Id> = map.keys().copied().collect();
    let count = |before: &Path, after: &Path| {
        let old: Vec<_> = ids(before).into_iter().map(|o| o.0).collect();
        ids(after).iter().filter(|o| !old.contains(&o.0)).count()
    };
    assert_eq!(
        count(before, ours),
        adds,
        "each Add makes one Fillet object"
    );
    assert_eq!(count(theirs_before, theirs), adds);
    let (a, b) = (history_of(before, ours), history_of(theirs_before, theirs));
    assert_eq!((a.len(), b.len()), (adds, adds), "one history chain");
    for (u, v) in a.into_iter().zip(b) {
        assert!(map.insert(u.to_bytes(), v.to_bytes()).is_none());
        let ours = Document::open_read_only(ours).expect("ours");
        let theirs = Document::open_read_only(theirs).expect("theirs");
        super::add_cut::pair_edge_references(
            map,
            &ours.object(u).expect("row").expect("Fillet").payload,
            &theirs.object(v).expect("row").expect("Fillet").payload,
        );
    }
    check_added_identity_map(map, &earlier, before);
}

/// Old identities and cells survive an Add: every old object row is unchanged
/// except the Body (its tip); every old reference is unchanged; the new Fillet
/// follows the old tip and rounds exactly the requested edge.
fn assert_allowlist(before: &Path, after: &Path, body: ObjectId, r: &EdgeFillet) -> ObjectId {
    let old: BTreeMap<_, _> = ids(before).into_iter().collect();
    let new: BTreeMap<_, _> = ids(after).into_iter().collect();
    let added = history_of(before, after);
    assert_eq!(added.len(), 1);
    let added = added[0];
    for (id, payload) in &old {
        let now = new.get(id).expect("an old object vanished");
        if *id == body {
            let (ObjectPayload::Body(was), ObjectPayload::Body(is)) = (payload, now) else {
                panic!("Body")
            };
            assert_ne!(was.tip_feature, Some(added));
            assert_eq!(
                is.tip_feature,
                Some(added),
                "the Body tip is the new Fillet"
            );
        } else {
            assert_eq!(payload, now, "old object {id} changed");
        }
    }
    let ObjectPayload::Fillet(f) = &new[&added] else {
        panic!("the new feature is a Fillet")
    };
    let ObjectPayload::Body(was) = &old[&body] else {
        panic!("Body")
    };
    assert_eq!(
        Some(f.previous),
        was.tip_feature,
        "its predecessor is the old tip"
    );
    assert_eq!(f.edges, r.edges, "the requested edge");
    assert_eq!(
        f.radius_mm,
        ferritecad_document::Expression::constant(r.radius_mm).expect("finite constant")
    );
    for x in refs(before) {
        assert!(refs(after).contains(&x), "old name {:?} changed", x);
    }
    added
}

/// Corners in the stored drawing after the left wall moved to −5.75, and radii:
/// different, fractional, two pairs sharing a Line.
const ADDS: [([f64; 2], &str); 4] = [
    ([33., 3.25], "2.375"),
    ([-5.75, 15.5], "3.0625"),
    ([33., 15.5], "1.5"),
    ([-5.75, 3.25], "4.25"),
];

fn artifacts(name: &str, stl: &[u8], fbx: &[u8], exact: f64, approx: f64) {
    if let Some(dir) = std::env::var_os("FCAD_ADD_FILLET_SESSION_ARTIFACTS") {
        let dir = PathBuf::from(dir);
        std::fs::create_dir_all(&dir).expect("dir");
        std::fs::write(dir.join(format!("{name}.stl")), stl).expect("stl");
        std::fs::write(dir.join(format!("{name}.fbx")), fbx).expect("fbx");
        std::fs::write(
            dir.join(format!("{name}.metrics.txt")),
            format!("analytical_mm3={exact:.9} stl_mm3={approx:.9}\n"),
        )
        .expect("metrics");
    }
}

fn gate(name: &str) {
    if !native() {
        return;
    }
    let (root, source, opened) = fixture(0);
    let original = std::fs::read(&source).expect("source");
    let target = crate::feature_tests::fixture_target(&opened);
    let (body, base) = (target.body, target.base_feature);
    let mut s = Sessions::default();
    s.adopt(crate::sessions::test_open::open(&source).expect("session"));
    // Dirty base: height, then the left wall's two vertices.
    let ph = root.path().join("peer-height.fcad");
    {
        let request = crate::tests::apply::expression_request(
            &base.to_string(),
            "extrude_distance",
            "9.25",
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
            ph.as_os_str(),
        ])
    };
    apply_native(&mut s, base, 9.25);
    same_model(
        &s.export_path().expect("height"),
        &ph,
        &BTreeMap::new(),
        "height",
    );
    let current = s.export_path().expect("current");
    let reading = crate::sketch_facts::read(&current).expect("reading");
    let mut v = ferritecad_jobs::EditRequest {
        changes: crate::transaction_tests::vertex_changes(
            &(current),
            target.profile,
            &(crate::transaction_tests::stored_vertices(&reading, target.profile)),
        ),
        source: current,
        expected: reading.version,
        destination: PathBuf::new(),
    };
    let mut vertices = crate::transaction_tests::vertices(&v);
    for p in &mut vertices {
        if p.start_mm[0] == -4.5 {
            p.start_mm[0] = -5.75;
        }
    }
    v.changes = crate::transaction_tests::vertex_changes(
        &v.source,
        crate::transaction_tests::sketch(&v),
        &vertices,
    );
    let mut peer_before = root.path().join("peer-vertices.fcad");
    sketch_peer(&ph, &v, root.path(), &peer_before);
    apply_sketch_native(&mut s, v);
    let mut map = BTreeMap::new();
    same_model(
        &s.export_path().expect("vertices"),
        &peer_before,
        &map,
        "vertices",
    );
    let before_fillets = s.export_path().expect("before Fillets");
    let mut accepted = vec![before_fillets.clone()];
    let mut added = Vec::new();

    // Four Adds through the form's own widgets, without confirming the draft.
    for (step, (at, radius)) in ADDS.into_iter().enumerate() {
        let current = s.export_path().expect("current");
        let reading = crate::sketch_facts::read(&current).expect("reading");
        let (mut form, r) = typed_add(&current, &reading, &s, at, radius);
        assert_eq!(r.addition().1, body, "the Body is its saved UUID");
        assert_eq!(r.expected, reading.version, "the accepted version");
        assert_eq!(
            r.source, current,
            "the accepted snapshot, not the user's file"
        );
        assert_eq!(r.fillet().edges[0].meaning.producer, base);
        let independent = root.path().join(format!("peer-add-{step}.fcad"));
        peer_add(&peer_before, body, &r.fillet(), &independent);
        let exact = root.path().join(format!("exact-add-{step}.fcad"));
        peer_add(&current, body, &r.fillet(), &exact);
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
        let feature = assert_allowlist(&current, &applied, body, &r.fillet());
        let saved = history(&applied);
        assert_eq!(saved.len(), step + 1);
        assert_eq!(
            saved[step].feature, feature,
            "Edit Fillet radius offers it last"
        );
        assert_eq!(saved[step].corner.corner_mm, at);
        let mut exact_map = BTreeMap::new();
        pair_fillets(&mut exact_map, 1, &current, &applied, &current, &exact);
        same_model(
            &applied,
            &exact,
            &exact_map,
            "Add against the CLI on the same snapshot",
        );
        pair_fillets(&mut map, 1, &current, &applied, &peer_before, &independent);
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
    // A fifth: no free corner is left, so a request at a rounded one is refused.
    let current = s.export_path().expect("four");
    let full = crate::sketch_facts::read(&current).expect("reading");
    assert!(
        full.fillet_bodies[0].target.is_some(),
        "the stored edges remain visible; Apply decides"
    );
    let first = history(&current)[0].clone();
    let fifth = EditRequest {
        source: current.clone(),
        expected: full.version,
        changes: vec![ferritecad_document::EditChange::AddFeature {
            object: ObjectId::new(),
            body,
            name: Some("Fillet".into()),
            feature: (EdgeFillet {
                edges: vec![first.edge],
                radius_mm: 1.,
            })
            .feature()
            .expect("feature"),
        }],
        destination: PathBuf::new(),
    };
    let reason = refuse(&mut s, &fifth).details.expect("rebuild details");
    assert!(
        reason.contains(&fifth.addition().0.to_string()) && reason.contains("edge deleted"),
        "{reason}"
    );

    // The newest Fillet is edited at once through §30G's own form and worker.
    let reading = crate::sketch_facts::read(&current).expect("reading");
    let (mut form, r) = typed_radius(&current, &reading, &s, added[3], "4.5");
    let mut theirs = r.clone();
    if let ferritecad_document::EditChange::SetExpression { object, .. } = &mut theirs.changes[0] {
        *object = ObjectId::from_bytes(map[&r.changes[0].object().to_bytes()]).expect("id");
    }
    let edited_peer = root.path().join("peer-edit.fcad");
    radius_peer(&peer_before, &theirs, &edited_peer);
    assert!(
        matches!(apply_radius(&mut s, &r), Edited::Show(_)),
        "{}",
        s.status
    );
    form.finish_session_change();
    let edited = s.export_path().expect("edited");
    same_model(&edited, &edited_peer, &map, "the new Fillet edited");
    accepted.push(edited.clone());
    peer_before = edited_peer;

    // Unsaved exports are the accepted model, measured independently.
    let (stl, fbx) = export_bytes(&edited, &source, root.path(), "unsaved");
    assert_eq!(
        (stl.clone(), fbx.clone()),
        peer_bytes(&peer_before, root.path(), "peer-unsaved"),
        "unsaved STL/FBX against the CLI"
    );
    let exact = cold(&edited, 38.75, 12.25, 9.25);
    let approx = mesh(&stl, &history(&edited), [-5.75, 3.25, 33., 15.5], 9.25);

    // Undo/Redo within one session: no remap at all, and discovery follows.
    for expected in accepted.iter().rev().skip(1) {
        move_native(&mut s, true);
        assert_eq!(
            super::fillet::sql(&s.export_path().expect("Undo")),
            super::fillet::sql(expected)
        );
    }
    let now = s.export_path().expect("before Fillets");
    assert!(history(&now).is_empty(), "undone Fillets left discovery");
    move_native(&mut s, true);
    move_native(&mut s, true);
    assert!(!s.dirty());
    move_native(&mut s, false);
    move_native(&mut s, false);
    for expected in accepted.iter().skip(1) {
        move_native(&mut s, false);
        assert_eq!(
            super::fillet::sql(&s.export_path().expect("Redo")),
            super::fillet::sql(expected),
            "Redo returns the very same UUIDs"
        );
    }
    assert_eq!(
        history(&s.export_path().expect("Redo"))
            .iter()
            .map(|f| f.feature)
            .collect::<Vec<_>>(),
        added
    );
    assert_eq!(std::fs::read(&source).expect("source"), original);

    // Save, cold rebuild, reopen; the four Adds paired at once from the saved file.
    saved(&mut s, SaveTarget::InPlace);
    same_model(&source, &peer_before, &map, "Save");
    let mut whole = BTreeMap::new();
    let peer_base = root.path().join("peer-vertices.fcad");
    pair_fillets(
        &mut whole,
        4,
        &before_fillets,
        &source,
        &peer_base,
        &peer_before,
    );
    assert_eq!(whole, map, "history-order pairing is the step-by-step one");
    cold(&source, 38.75, 12.25, 9.25);
    let reopened = crate::sessions::test_open::open(&source).expect("reopen");
    assert!(!reopened.is_dirty());
    drop(reopened);
    artifacts(name, &stl, &fbx, exact, approx);
    let saved_bytes = std::fs::read(&source).expect("saved");

    // Undo the edit and the fourth Add: three Fillets, one free corner.
    move_native(&mut s, true);
    move_native(&mut s, true);
    assert!(s.can_redo());
    let current = s.export_path().expect("three");
    assert_eq!(
        super::fillet::sql(&current),
        super::fillet::sql(&accepted[3])
    );
    let reading = crate::sketch_facts::read(&current).expect("reading");
    let (form, fresh) = typed_add(&current, &reading, &s, [-5.75, 3.25], "2.75");
    let draft = add_draft_state(&form);
    let mut r = fresh.clone();
    r.expected = opened.version;
    assert!(
        refuse(&mut s, &r)
            .text
            .contains("document changed after this form was opened"),
        "stale form"
    );
    // The same corner again is the domain's refusal naming the Fillet there.
    r = fresh.clone();
    if let ferritecad_document::EditChange::AddFeature {
        feature: ferritecad_document::FeatureAddition::Fillet { edges, .. },
        ..
    } = &mut r.changes[0]
    {
        *edges = vec![history(&current)[0].edge];
    } else {
        panic!("feature request")
    }
    let repeated = refuse(&mut s, &r).details.expect("rebuild details");
    assert!(
        repeated.contains("edge deleted") && repeated.contains(&r.addition().0.to_string()),
        "{repeated}"
    );
    r = fresh.clone();
    if let ferritecad_document::EditChange::AddFeature {
        feature: ferritecad_document::FeatureAddition::Fillet { radius_mm, .. },
        ..
    } = &mut r.changes[0]
    {
        *radius_mm = ferritecad_document::Expression::constant(100.).expect("number");
    } else {
        panic!("feature request")
    }
    assert!(
        refuse(&mut s, &r)
            .details
            .expect("rebuild details")
            .contains("kernel"),
        "the kernel rejects an impossible radius"
    );
    // 0 cancel after the answer, 1 stale answer, 2 failed scene, 3 failed GPU,
    // 4 cancel during binding, 5 cancel before the answer.
    let (tx, rx) = mpsc::channel();
    let worker = cold_scene(current.clone(), CancelToken::new(), move |v| {
        tx.send(v).expect("scene")
    });
    let loaded = rx.recv().expect("scene").expect("accepted picture");
    worker.join().expect("worker");
    let mut camera = crate::ViewportInput::new();
    let next = crate::prepare_load(&camera, &current, Ok(loaded), |snapshot, _| Ok(snapshot))
        .expect("prepared accepted scene");
    let mut live = crate::LiveScene::new(
        None,
        Arc::clone(&next.prepared),
        Vec::new(),
        crate::FaceNames::default(),
        crate::EdgeNames::default(),
        crate::VertexNames::default(),
        crate::Visibility::default(),
        Vec::new(),
    );
    crate::commit_scene(&mut live, &mut camera, Ok(next)).expect("accepted scene");
    let kept = Arc::clone(&live.prepared);
    for mode in 0..6 {
        let before = state(&s);
        let (g, rx) = start(&mut s, &fresh);
        if mode == 5 {
            assert!(s.cancel());
        }
        let answer = rx.recv().expect("answer");
        match mode {
            0 => {
                s.cancel();
                assert_eq!(s.finish_apply(g, answer), Edited::Failed);
            }
            1 => {
                assert_eq!(s.finish_apply(g + 1, answer), Edited::Ignore);
                s.finish_apply(g, Err(CadError::Cancelled));
            }
            5 => {
                assert_eq!(s.finish_apply(g, answer), Edited::Failed);
                assert!(s.status.contains("Cancelled"), "{}", s.status);
            }
            _ => {
                assert!(matches!(s.finish_apply(g, answer), Edited::Show(_)));
                let candidate = s.staged_path(g).expect("candidate");
                let loaded = if mode == 2 {
                    Err(CadError::kernel("scene preparation failed"))
                } else {
                    let (tx, rx) = mpsc::channel();
                    s.draw_staged(g, move |v| tx.send(v).expect("scene"));
                    rx.recv().expect("scene")
                };
                let mut called = false;
                let next = crate::prepare_load(&camera, &candidate, loaded, |snapshot, _| {
                    called = true;
                    if mode == 3 {
                        Err(CadError::kernel("GPU preparation failed"))
                    } else {
                        Ok(snapshot)
                    }
                });
                assert_eq!(called, mode != 2, "actual preparation seam");
                if mode == 4 {
                    s.cancel();
                }
                let next = next.and_then(|next| s.bind(Bind::Staged).map(|()| next));
                let outcome = crate::commit_scene(&mut live, &mut camera, next);
                assert!(outcome.is_err(), "failed/cancelled picture must not commit");
                assert!(s.finish_scene(g, outcome));
                assert!(Arc::ptr_eq(&live.prepared, &kept));
                assert_eq!(live.document.as_deref(), Some(current.as_path()));
            }
        }
        assert_eq!(state(&s), before, "mode {mode}");
        assert_eq!(
            add_draft_state(&form),
            draft,
            "the draft survives mode {mode}"
        );
        assert_eq!(std::fs::read(&source).expect("source"), saved_bytes);
    }
    let mut form = form;
    visible_outcome(&mut form, s.outcome(ferritecad_ui::Language::English));

    // An Add after Undo is accepted: Redo goes; Save As keeps the old file.
    assert!(matches!(add(&mut s, &fresh), Edited::Show(_)));
    assert!(!s.can_redo());
    let branch = root.path().join("branch.fcad");
    saved(&mut s, SaveTarget::As(branch.clone()));
    assert_eq!(std::fs::read(&source).expect("source"), saved_bytes);
    let peer_three = root.path().join("peer-add-2.fcad");
    let peer_branch = root.path().join("peer-branch.fcad");
    peer_add(&peer_three, body, &fresh.fillet(), &peer_branch);
    pair_fillets(
        &mut map,
        1,
        &accepted[3],
        &branch,
        &peer_three,
        &peer_branch,
    );
    same_model(&branch, &peer_branch, &map, "the branch saved as");
    let (branch_stl, branch_fbx) = export_bytes(&branch, &branch, root.path(), "branch");
    assert_eq!(
        (branch_stl.clone(), branch_fbx.clone()),
        peer_bytes(&peer_branch, root.path(), "peer-branch"),
        "branch STL/FBX against the CLI"
    );
    let exact = cold(&branch, 38.75, 12.25, 9.25);
    let approx = mesh(
        &branch_stl,
        &history(&branch),
        [-5.75, 3.25, 33., 15.5],
        9.25,
    );
    artifacts(
        &format!("{name}-branch"),
        &branch_stl,
        &branch_fbx,
        exact,
        approx,
    );
}

#[test]
fn native_dirty_base_four_adds_radius_edit_history_save_branch_match_cli() {
    gate("add-fillet-history");
}

/// On an accepted unsaved constraint Apply the bound is the solved plate's: the
/// stored drawing (12.25 mm deep) allows r 5.5, the solved one (10 mm) does not.
#[test]
fn native_add_on_unsaved_constraints_is_measured_on_solved_lines() {
    if !native() {
        return;
    }
    if !ferritecad_sketch_solver::is_available() {
        ferritecad_fixtures::native_dependencies(&[(false, "PLANEGCS")]);
        return;
    }
    let (root, source, reading) = fixture(0);
    let original = std::fs::read(&source).expect("source");
    let target = crate::feature_tests::fixture_target(&reading);
    let mut s = Sessions::default();
    s.adopt(crate::sessions::test_open::open(&source).expect("session"));
    apply_constraints_native(&mut s, &solved_rectangle(&source, &reading, 10.));
    let current = s.export_path().expect("constraints");
    let reading = crate::sketch_facts::read(&current).expect("reading");
    let tgt = crate::feature_tests::fixture_target(&reading);
    assert!(tgt.constrained, "the Add form sees a constrained plate");
    // The kernel refuses an impossible radius on the solved geometry.
    let (mut form, r) = typed_add(&current, &reading, &s, [33., 15.5], "100");
    let draft = add_draft_state(&form);
    let before = state(&s);
    let (g, rx) = start(&mut s, &r);
    let error = rx.recv().expect("answer").expect_err("solved refusal");
    assert_eq!(error.kind(), ferritecad_types::ErrorKind::Kernel);
    assert!(error.to_string().contains("kernel"), "{error}");
    assert_eq!(s.finish_apply(g, Err(error)), Edited::Failed);
    visible_outcome(&mut form, s.outcome(ferritecad_ui::Language::English));
    assert_eq!(add_draft_state(&form), draft);
    assert_eq!(state(&s), before);
    // Accepted on the solved plate, same as the CLI on the same snapshot.
    let (mut form, r) = typed_add(&current, &reading, &s, [33., 15.5], "4.75");
    let exact = root.path().join("exact.fcad");
    peer_add(&current, target.body, &r.fillet(), &exact);
    assert!(matches!(add(&mut s, &r), Edited::Show(_)), "{}", s.status);
    form.finish_session_change();
    let applied = s.export_path().expect("added");
    assert_allowlist(&current, &applied, target.body, &r.fillet());
    let mut map = BTreeMap::new();
    pair_fillets(&mut map, 1, &current, &applied, &current, &exact);
    same_model(&applied, &exact, &map, "constrained Add against the CLI");
    // Solved: x from −8 to 33, y from 5.5 to 15.5, 6.75 mm tall.
    cold(&applied, 41., 10., 6.75);
    let (stl, fbx) = export_bytes(&applied, &source, root.path(), "constrained");
    assert_eq!(
        (stl.clone(), fbx.clone()),
        peer_bytes(&exact, root.path(), "peer-constrained")
    );
    let mut solved = history(&applied);
    solved[0].corner.corner_mm = [33., 15.5];
    mesh(&stl, &solved, [-8., 5.5, 33., 15.5], 6.75);
    move_native(&mut s, true);
    move_native(&mut s, false);
    assert_eq!(
        super::fillet::sql(&s.export_path().expect("Redo")),
        super::fillet::sql(&applied)
    );
    assert_eq!(std::fs::read(&source).expect("source"), original);
}

/// Vertical/Horizontal on all four Lines, the first Line's start fixed at
/// (33, 15.5), its length `depth` and the second's 41 mm.
fn solved_rectangle(
    source: &Path,
    reading: &crate::sketch_facts::Source,
    depth: f64,
) -> ferritecad_jobs::EditRequest {
    use ferritecad_document::{
        AddLineConstraint, AddSketchConstraint, LineConstraintKind, LineEndpoint, LineLengthMm,
        SketchConstraintEdits, SketchCoordinateMm,
    };
    let target = crate::feature_tests::fixture_target(reading);
    let d = Document::open_read_only(source).expect("document");
    let ObjectPayload::Sketch(sketch) = d
        .object(target.profile)
        .expect("object")
        .expect("sketch")
        .payload
    else {
        panic!("Sketch");
    };
    let lines: Vec<_> = sketch.curves.iter().map(|c| c.id).collect();
    let line = |curve, kind| AddSketchConstraint::Line(AddLineConstraint::Line { curve, kind });
    let mut add: Vec<_> = (0..4)
        .map(|i| {
            line(
                lines[i],
                if i % 2 == 0 {
                    LineConstraintKind::Vertical
                } else {
                    LineConstraintKind::Horizontal
                },
            )
        })
        .collect();
    add.push(line(
        lines[0],
        LineConstraintKind::Fixed {
            at: LineEndpoint::Start,
            x: SketchCoordinateMm::new(33.).expect("x"),
            y: SketchCoordinateMm::new(15.5).expect("y"),
        },
    ));
    add.push(line(
        lines[0],
        LineConstraintKind::Distance(LineLengthMm::new(depth).expect("depth")),
    ));
    add.push(line(
        lines[1],
        LineConstraintKind::Distance(LineLengthMm::new(41.).expect("width")),
    ));
    ferritecad_jobs::EditRequest {
        changes: crate::transaction_tests::constraint_changes(
            source,
            target.profile,
            &(SketchConstraintEdits {
                remove: Vec::new(),
                add,
            }),
        ),
        source: source.to_path_buf(),
        expected: reading.version,
        destination: PathBuf::new(),
    }
}

#[test]
fn a_refused_add_fillet_leaves_no_publication() {
    let (_root, source, reading) = fixture(0);
    let original = std::fs::read(&source).expect("source");
    let mut s = Sessions::default();
    s.adopt(test_open::topology(&source, &std::env::temp_dir()).expect("session"));
    let (_form, r) = typed_add(&source, &reading, &s, [33., 3.25], "2.375");
    let before = state(&s);
    let shapes = test_open::fail_next(&s, "fillet");
    let (g, rx) = start(&mut s, &r);
    let e = rx
        .recv()
        .expect("answer")
        .expect_err("requested kernel failure");
    assert_eq!(e.kind(), ferritecad_types::ErrorKind::Kernel);
    assert_eq!(s.finish_apply(g, Err(e)), Edited::Failed);
    assert_eq!(state(&s), before);
    assert_eq!(std::fs::read(&source).expect("source"), original);
    test_open::retry(&mut s, &r, "fillet", 1, shapes);
}

/// OCCT without PlaneGCS: the free plate adds exactly as natively; a constrained
/// plate, written by the shipped preparation, refuses without a solver.
#[test]
fn mixed_add_fillet_uses_occt_without_solver() {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
        || ferritecad_sketch_solver::is_available()
    {
        return;
    }
    gate("add-fillet-mixed");
    let (_root, source, reading) = fixture(0);
    let r = solved_rectangle(&source, &reading, 10.);
    let mut d = Document::open(&source).expect("document");
    let prepared = ferritecad_fixtures::constraint_changes(
        &d,
        crate::transaction_tests::sketch(&r),
        &crate::transaction_tests::constraints(&r),
    )
    .expect("prepared constraints");
    d.write_changes(&prepared).expect("written");
    d.close().expect("close");
    let original = std::fs::read(&source).expect("source");
    let private = tempfile::tempdir().expect("private");
    let error = open_for_view(private.path(), &source, &OperationContext::default())
        .expect_err("the constrained plate has no baseline picture without a solver");
    assert_eq!(error.kind(), ferritecad_types::ErrorKind::Unsupported);
    assert!(error.to_string().contains("planegcs"));
    assert_eq!(
        std::fs::read_dir(private.path())
            .expect("private files")
            .count(),
        0
    );
    assert_eq!(std::fs::read(source).expect("source"), original);
}

/// The window scenario's inputs: a corner by its stored position and the radius.
const WINDOW_A: ([f64; 2], &str) = ([33., 3.25], "2.375");
const WINDOW_A_RADIUS: &str = "2.75";
const WINDOW_B: ([f64; 2], &str) = ([33., 15.5], "1.5");
const WINDOW_C: ([f64; 2], &str) = ([-5.75, 15.5], "3.0625");
const WINDOW_OUTPUTS: [&str; 8] = [
    "after-add.fcad",
    "after-refusal.fcad",
    "unsaved.stl",
    "unsaved.fbx",
    "undo.stl",
    "saved.fcad",
    "branch.fcad",
    "after-saveas.fcad",
];

fn fillet_of(at: [f64; 2], radius: &str, path: &Path) -> EdgeFillet {
    let reading = crate::sketch_facts::read(path).expect("reading");
    let target = crate::feature_tests::fixture_target(&reading);
    let corner = target
        .corners
        .iter()
        .find(|c| c.corner_mm == at)
        .expect("free corner");
    EdgeFillet {
        edges: vec![corner.reference],
        radius_mm: radius.parse().expect("radius"),
    }
}

/// §30J: actual window files against a temporary CLI chain from the untouched
/// source: height 9.25, left wall −5.75, Add A, its radius, Add B (shares a Line
/// with A), the Undo state, and a branch with Add C instead of B. New UUIDs only
/// by `pair_fillets`. A missing output is refused before any peer job.
fn compare_gui(root: &Path) {
    for name in WINDOW_OUTPUTS {
        assert!(root.join(name).is_file(), "missing real GUI output: {name}");
    }
    let source = root.join("source/plate.fcad");
    let original = std::fs::read(&source).expect("source");
    let saved_bytes = std::fs::read(root.join("saved.fcad")).expect("saved");
    assert_eq!(
        std::fs::read(root.join("after-add.fcad")).expect("Add source"),
        original,
        "Add fillet wrote the user's file"
    );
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
    let target = crate::feature_tests::fixture_target(&reading);
    let body = target.body;
    let height = tmp.path().join("height.fcad");
    {
        let request = crate::tests::apply::expression_request(
            &target.base_feature.to_string(),
            "extrude_distance",
            "9.25",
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
    let mut vertices = crate::transaction_tests::stored_vertices(&reading, target.profile);
    for p in &mut vertices {
        if p.start_mm[0] == -4.5 {
            p.start_mm[0] = -5.75;
        }
    }
    let v = ferritecad_jobs::EditRequest {
        changes: crate::transaction_tests::vertex_changes(
            &(height.clone()),
            target.profile,
            &(vertices),
        ),
        source: height.clone(),
        expected: reading.version,
        destination: PathBuf::new(),
    };
    let base = tmp.path().join("base.fcad");
    sketch_peer(&height, &v, tmp.path(), &base);
    let a = tmp.path().join("a.fcad");
    peer_add(&base, body, &fillet_of(WINDOW_A.0, WINDOW_A.1, &base), &a);
    let radius = tmp.path().join("radius.fcad");
    radius_peer(
        &a,
        &ferritecad_jobs::EditRequest {
            source: a.clone(),
            expected: crate::sketch_facts::read(&a).expect("a").version,

            changes: vec![
                ferritecad_document::EditChange::constant(
                    history(&a)[0].feature,
                    ferritecad_document::ExpressionSlot::FilletRadius,
                    WINDOW_A_RADIUS.parse().expect("radius"),
                )
                .expect("validated expression"),
            ],
            destination: PathBuf::new(),
        },
        &radius,
    );
    let last = tmp.path().join("last.fcad");
    peer_add(
        &radius,
        body,
        &fillet_of(WINDOW_B.0, WINDOW_B.1, &radius),
        &last,
    );
    let peer_branch = tmp.path().join("branch.fcad");
    peer_add(
        &radius,
        body,
        &fillet_of(WINDOW_C.0, WINDOW_C.1, &radius),
        &peer_branch,
    );

    let saved_file = root.join("saved.fcad");
    let mut map = BTreeMap::new();
    pair_fillets(&mut map, 2, &source, &saved_file, &base, &last);
    same_model(&saved_file, &last, &map, "saved window file");
    let branch = root.join("branch.fcad");
    let mut branch_map = BTreeMap::new();
    pair_fillets(&mut branch_map, 2, &source, &branch, &base, &peer_branch);
    same_model(&branch, &peer_branch, &branch_map, "window branch");
    let first = history_of(&source, &saved_file)[0].to_bytes();
    assert_eq!(
        branch_map.get(&first),
        map.get(&first),
        "one session, one identity for the shared Add"
    );
    let actual = (
        std::fs::read(root.join("unsaved.stl")).expect("stl"),
        std::fs::read(root.join("unsaved.fbx")).expect("fbx"),
    );
    assert_eq!(
        actual,
        peer_bytes(&last, tmp.path(), "last-export"),
        "unsaved STL/FBX against the CLI"
    );
    assert_eq!(
        std::fs::read(root.join("undo.stl")).expect("Undo"),
        peer_bytes(&radius, tmp.path(), "undo-export").0
    );
    cold(&saved_file, 38.75, 12.25, 9.25);
    cold(&branch, 38.75, 12.25, 9.25);
    mesh(
        &actual.0,
        &history(&saved_file),
        [-5.75, 3.25, 33., 15.5],
        9.25,
    );
}

/// The comparator on a copy of `root` with one fact broken must refuse, for the
/// reason `why` names.
fn control(root: &Path, name: &str, why: &str, breaks: &dyn Fn(&Path)) {
    let copy = tempfile::tempdir().expect("control");
    for entry in walk(root) {
        let to = copy.path().join(entry.strip_prefix(root).expect("inside"));
        std::fs::create_dir_all(to.parent().expect("parent")).expect("dir");
        std::fs::copy(&entry, &to).expect("copy");
    }
    breaks(copy.path());
    // Silent: inside the gated tests any output would split the harness's
    // `test … ... ok` line the CI gates read.
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let outcome =
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| compare_gui(copy.path())));
    std::panic::set_hook(previous);
    let payload = outcome.expect_err(&format!("negative control {name} accepted"));
    let refused = payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| (*s).to_owned()))
        .unwrap_or_default();
    assert!(
        refused.contains(why),
        "control {name} refused for another reason: {refused}"
    );
}
pub(super) fn walk(root: &Path) -> Vec<PathBuf> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(root).expect("dir") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            all.extend(walk(&path));
        } else {
            all.push(path);
        }
    }
    all
}

/// The comparator's positive run and its six negative controls.
fn compare_with_controls(root: &Path) {
    compare_gui(root);
    let before = cli_runs();
    control(root, "missing", "missing real GUI output: undo.stl", &|r| {
        std::fs::remove_file(r.join("undo.stl")).expect("remove")
    });
    assert_eq!(
        cli_runs(),
        before,
        "a peer job ran before the missing output was refused"
    );
    let file = |r: &Path, name: &str| std::fs::read(r.join(name)).expect(name);
    let as_saved = |r: &Path, bytes: &[u8]| {
        for name in ["saved.fcad", "after-refusal.fcad", "after-saveas.fcad"] {
            std::fs::write(r.join(name), bytes).expect("write");
        }
    };
    control(
        root,
        "original instead of Save",
        "each Add makes one Fillet object",
        &|r| as_saved(r, &file(r, "source/plate.fcad")),
    );
    control(
        root,
        "branch instead of Save",
        "pair by the complete consumed meaning",
        &|r| as_saved(r, &file(r, "branch.fcad")),
    );
    control(
        root,
        "Save instead of branch",
        "pair by the complete consumed meaning",
        &|r| std::fs::write(r.join("branch.fcad"), file(r, "saved.fcad")).expect("write"),
    );
    control(
        root,
        "stale export",
        "unsaved STL/FBX against the CLI",
        &|r| std::fs::write(r.join("unsaved.stl"), file(r, "undo.stl")).expect("write"),
    );
    control(
        root,
        "refusal wrote the file",
        "a refusal wrote the user's file",
        &|r| std::fs::write(r.join("after-refusal.fcad"), file(r, "branch.fcad")).expect("write"),
    );
}

/// The window scenario run by the session's own forms and workers, its files laid
/// out as the window leaves them, then the comparator and its controls. This is a
/// self-check of the comparator, not window evidence.
#[test]
fn native_window_scenario_on_session_files_passes_the_comparator_and_its_controls() {
    if !native() {
        return;
    }
    let (root, source, opened) = fixture(0);
    let layout = root.path().join("layout");
    std::fs::create_dir_all(layout.join("source")).expect("layout");
    let put = |name: &str, bytes: &[u8]| std::fs::write(layout.join(name), bytes).expect(name);
    let original = std::fs::read(&source).expect("source");
    put("source/plate.fcad", &original);
    let target = crate::feature_tests::fixture_target(&opened);
    let mut s = Sessions::default();
    s.adopt(crate::sessions::test_open::open(&source).expect("session"));
    apply_native(&mut s, target.base_feature, 9.25);
    let current = s.export_path().expect("current");
    let reading = crate::sketch_facts::read(&current).expect("reading");
    let mut v = ferritecad_jobs::EditRequest {
        changes: crate::transaction_tests::vertex_changes(
            &(current),
            target.profile,
            &(crate::transaction_tests::stored_vertices(&reading, target.profile)),
        ),
        source: current,
        expected: reading.version,
        destination: PathBuf::new(),
    };
    let mut vertices = crate::transaction_tests::vertices(&v);
    for p in &mut vertices {
        if p.start_mm[0] == -4.5 {
            p.start_mm[0] = -5.75;
        }
    }
    v.changes = crate::transaction_tests::vertex_changes(
        &v.source,
        crate::transaction_tests::sketch(&v),
        &vertices,
    );
    apply_sketch_native(&mut s, v);
    let adds = |s: &mut Sessions, (at, radius): ([f64; 2], &str)| {
        let current = s.export_path().expect("current");
        let reading = crate::sketch_facts::read(&current).expect("reading");
        let (mut form, r) = typed_add(&current, &reading, s, at, radius);
        assert!(matches!(add(s, &r), Edited::Show(_)), "{}", s.status);
        form.finish_session_change();
    };
    adds(&mut s, WINDOW_A);
    let current = s.export_path().expect("A");
    let reading = crate::sketch_facts::read(&current).expect("reading");
    let (mut form, r) = typed_radius(
        &current,
        &reading,
        &s,
        history(&current)[0].feature,
        WINDOW_A_RADIUS,
    );
    assert!(matches!(apply_radius(&mut s, &r), Edited::Show(_)));
    form.finish_session_change();
    adds(&mut s, WINDOW_B);
    put("after-add.fcad", &std::fs::read(&source).expect("source"));
    let last = s.export_path().expect("B");
    let (stl, fbx) = export_bytes(&last, &source, root.path(), "unsaved");
    put("unsaved.stl", &stl);
    put("unsaved.fbx", &fbx);
    move_native(&mut s, true);
    let undo = export_bytes(
        &s.export_path().expect("Undo"),
        &source,
        root.path(),
        "undo",
    )
    .0;
    put("undo.stl", &undo);
    for _ in 0..4 {
        move_native(&mut s, true);
    }
    assert!(!s.dirty());
    for _ in 0..5 {
        move_native(&mut s, false);
    }
    saved(&mut s, SaveTarget::InPlace);
    put("saved.fcad", &std::fs::read(&source).expect("saved"));
    put(
        "after-refusal.fcad",
        &std::fs::read(&source).expect("after refusal"),
    );
    move_native(&mut s, true);
    adds(&mut s, WINDOW_C);
    assert!(!s.can_redo());
    let branch = root.path().join("branch.fcad");
    saved(&mut s, SaveTarget::As(branch.clone()));
    put("branch.fcad", &std::fs::read(&branch).expect("branch"));
    put(
        "after-saveas.fcad",
        &std::fs::read(&source).expect("previous"),
    );
    compare_with_controls(&layout);
}

#[test]
fn native_compare_real_add_fillet_gui_artifacts_with_negative_controls() {
    let Some(root) = std::env::var_os("FCAD_30J_GUI_DIR") else {
        eprintln!("skipped: requires real GUI artifacts");
        return;
    };
    assert!(native());
    compare_with_controls(Path::new(&root));
    println!("FCAD_30J_GUI_COMPARE_OK negative_controls=7 all_SQL_cells=true");
}

#[test]
fn a_viewport_pixel_supplies_the_stored_edge_and_a_stale_scene_cannot_add_it() {
    use crate::fillets::tests::{click, frame, painted, radius};
    use ferritecad_kernel::{OperationContext, TessellationParams};
    use ferritecad_ui::{PointerButton, ViewportEvent, ViewportInput};
    use ferritecad_viewport::{EdgePickId, Hovered, Marked, VertexPickId, Visibility};
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return;
    }
    let mut renderer = match crate::Renderer::new() {
        Ok(renderer) => renderer,
        Err(e) if e.kind() == ferritecad_types::ErrorKind::Unsupported => {
            ferritecad_fixtures::native_dependencies(&[(false, "GPU")]);
            return;
        }
        Err(e) => panic!("renderer: {e}"),
    };
    let root = tempfile::tempdir().expect("directory");
    let path = root.path().join("viewport.fcad");
    ferritecad_fixtures::write_plate(&path).expect("plate");
    let mut sessions = crate::cuts::tests::add_session::opened(&path);
    let reading = crate::sketch_facts::read(&path).expect("reading");
    let body = reading.fillet_bodies[0].body;
    let document = Document::open_read_only(&path).expect("document");
    let candidates: Vec<_> = (0..4)
        .map(|corner| {
            ferritecad_fixtures::feature_changes::plate_edge(&document, body, corner)
                .expect("fixture meaning")
                .meaning
                .digest
        })
        .collect();
    let mut kernel = ferritecad_occt::OcctKernel::new().expect("kernel");
    let loaded = ferritecad_scene::snapshot_of(
        &path,
        &mut kernel,
        |k, bytes| k.import_step(bytes),
        &TessellationParams::default(),
        &OperationContext::default(),
    )
    .expect("scene");
    let picture = std::sync::Arc::new(loaded.snapshot);
    let prepared = renderer
        .prepare(std::sync::Arc::clone(&picture))
        .expect("upload");
    let mut input = ViewportInput::new();
    input.resize(480, 480);
    input
        .frame(picture.bounds().expect("bounds"))
        .expect("frame");
    input.handle(ViewportEvent::PointerMoved { x: 200., y: 200. }, false);
    input.handle(ViewportEvent::PointerPressed(PointerButton::Primary), false);
    input.handle(ViewportEvent::PointerMoved { x: 260., y: 150. }, false);
    input.handle(
        ViewportEvent::PointerReleased(PointerButton::Primary),
        false,
    );
    let visibility = Visibility::new(&picture);
    let pixels = renderer
        .render(
            &prepared,
            input.camera(),
            Marked::Nothing,
            Hovered::Nothing,
            &visibility,
        )
        .expect("pixels");
    let (hit, digest) = (0..pixels.height())
        .flat_map(|y| (0..pixels.width()).map(move |x| (x, y)))
        .find_map(|(x, y)| {
            let hit = pixels.hit_at(x, y);
            if hit.edge() == EdgePickId::NOTHING || hit.vertex() != VertexPickId::NOTHING {
                return None;
            }
            let [meaning] = loaded.edges.of(hit.edge(), &picture) else {
                return None;
            };
            candidates
                .contains(&meaning.digest)
                .then_some((hit, meaning.digest))
        })
        .expect("a visible named vertical edge");
    let selection = crate::selection_at(
        hit,
        &picture,
        &loaded.faces,
        &loaded.edges,
        &loaded.vertices,
    );
    assert!(matches!(selection.marked(), Marked::Edge(_)));
    let mut scene = crate::LiveScene {
        edit_source: Some(reading.clone()),
        document: Some(path.clone()),
        prepared,
        catalogue: loaded.catalogue,
        faces: loaded.faces,
        edges: loaded.edges,
        vertices: loaded.vertices,
        visibility,
        selection,
        hovered: Hovered::Nothing,
        sketch_solves: loaded.sketch_solves,
        sketches: Default::default(),
    };
    let mut editor = crate::sketch::Editor::default();
    assert!(editor.fillets.begin(&path, &reading, body));
    let ctx = egui::Context::default();
    // The stale picture cannot contribute a reference to the form.
    scene.edit_source.as_mut().expect("source").version.content =
        ferritecad_types::ContentHash::of_bytes(b"stale scene");
    crate::edge_selection::update(
        &mut editor,
        &scene,
        &sessions,
        true,
        false,
        [false; 2],
        [true; 2],
    );
    for _ in 0..3 {
        frame(&ctx, &mut editor.fillets, false);
    }
    editor.picker().expect("edge picker").click(
        &scene,
        sessions.export_source().map(|s| s.version()),
        scene.selection.marked(),
    );
    frame(&ctx, &mut editor.fillets, false);
    assert!(painted(
        &frame(&ctx, &mut editor.fillets, false),
        "The document changed"
    ));
    scene.edit_source = Some(reading);
    crate::edge_selection::update(
        &mut editor,
        &scene,
        &sessions,
        true,
        false,
        [false; 2],
        [true; 2],
    );
    editor.picker().expect("edge picker").click(
        &scene,
        sessions.export_source().map(|s| s.version()),
        scene.selection.marked(),
    );
    frame(&ctx, &mut editor.fillets, false);
    radius(&ctx, &mut editor.fillets, "2.0");
    click(&ctx, &mut editor.fillets, "Apply");
    let request = editor
        .fillets
        .take_add_request()
        .expect("one selected edge");
    let wanted = request.fillet().edges;
    assert_eq!(wanted.len(), 1);
    assert_eq!(wanted[0].meaning.digest, digest);
    assert!(matches!(add(&mut sessions, &request), Edited::Show(_)));
    let current = sessions.export_path().expect("current");
    let d = Document::open_read_only(&current).expect("published");
    let fillet = d
        .objects()
        .expect("objects")
        .into_iter()
        .find_map(|o| match o.payload {
            ObjectPayload::Fillet(f) => Some((o.id, f)),
            _ => None,
        })
        .expect("stored feature");
    assert_eq!(fillet.1.edges, wanted);
    let edit = EditRequest {
        source: current.clone(),
        expected: crate::sketch_facts::read(&current)
            .expect("reading")
            .version,
        changes: vec![
            ferritecad_document::EditChange::constant(
                fillet.0,
                ferritecad_document::ExpressionSlot::FilletRadius,
                3.,
            )
            .expect("radius"),
        ],
        destination: PathBuf::new(),
    };
    assert!(matches!(
        apply_radius(&mut sessions, &edit),
        Edited::Show(_)
    ));
    let final_path = sessions.export_path().expect("current");
    let final_document = Document::open_read_only(&final_path).expect("final");
    let ObjectPayload::Fillet(final_fillet) = final_document
        .object(fillet.0)
        .expect("read")
        .expect("fillet")
        .payload
    else {
        panic!("Fillet")
    };
    assert_eq!(final_fillet.edges, wanted);
    assert_eq!(final_fillet.radius_mm.value(), 3.);
}

#[path = "form_picking.rs"]
pub(crate) mod form_picking;
