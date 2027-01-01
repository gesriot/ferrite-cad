// SPDX-License-Identifier: MIT
//! §30W: the window's New and every tab form, on the real owners without a window.
use super::*;
use crate::last_tabs::{Folder, LastTabs};
use crate::restores::Restores;
use ferritecad_ui::{NewChoice, NewContent};

impl Window {
    fn literal_new(&mut self, content: NewContent) {
        let form = self.creates.form().expect("New form");
        form.content = content;
        form.width = " 50x ".into();
        form.depth = " 30.0 ".into();
        form.height = " 7e0 ".into();
    }
    fn assert_literal_new(&mut self, content: NewContent) {
        let form = self.creates.form().expect("held New lost on late cancel");
        assert_eq!(form.content, content);
        assert_eq!(
            (&*form.width, &*form.depth, &*form.height),
            (" 50x ", " 30.0 ", " 7e0 ")
        );
    }
    fn create_returned_form(&mut self, content: NewContent) {
        self.assert_literal_new(content);
        if content == NewContent::SamplePlate {
            assert!(
                self.answer_new(NewChoice::Create).is_none(),
                "invalid literal was silently fixed"
            );
            self.creates.form().expect("kept").width = " 50.0 ".into();
        }
        let request = self
            .answer_new(NewChoice::Create)
            .expect("returned form submits");
        self.create_from_new(request, Ok(()))
            .expect("original creation job");
        assert!(self.sessions.untitled() && self.sessions.dirty());
        assert!(!self.creates.making_new());
        let source = self.sessions.export_path().expect("created");
        let reading = crate::sketch_facts::read(&source).expect("created model");
        if content == NewContent::SamplePlate {
            assert_eq!(
                ferritecad_fixtures::expression_slot(
                    &reading,
                    ferritecad_document::ExpressionSlot::ExtrudeDistance
                )
                .expression
                .value(),
                7.
            );
            assert_eq!(
                crate::transaction_tests::stored_vertices(
                    &reading,
                    crate::transaction_tests::line_sketch(&reading)
                )
                .iter()
                .map(|v| v.start_mm)
                .collect::<Vec<_>>(),
                vec![[0., 0.], [50., 0.], [50., 30.], [0., 30.]]
            );
        } else {
            assert!(
                reading
                    .expression_slots
                    .iter()
                    .filter(|s| s.slot == ferritecad_document::ExpressionSlot::ExtrudeDistance)
                    .cloned()
                    .collect::<Vec<_>>()
                    .is_empty()
            );
        }
    }
}

#[test]
fn idle_empty_and_sample_new_back_late_abort_and_original_create_are_executable() {
    for content in [NewContent::Empty, NewContent::SamplePlate] {
        let mut w = Window::new(Drawn::Mock, None);
        assert!(w.begin_new());
        w.literal_new(content);
        assert!(w.begin_quit());
        assert!(!w.begin_quit());
        assert!(matches!(w.plan(), Plan::Review { forms, .. } if forms.len() == 1));
        w.stop_quit();
        w.create_returned_form(content);
        assert_eq!(w.tabs.count(), 1);
    }
}

fn two_forms(w: &mut Window, root: &Path) -> (TabId, TabId, ObjectId, ObjectId) {
    let a_file = root.join("a.fcad");
    let b_file = root.join("b.fcad");
    plate(&a_file, 12.);
    plate(&b_file, 15.);
    w.open(&a_file);
    let a = w.sessions.tab();
    w.apply(18.);
    w.open_extrude_form();
    let af = w.feature();
    w.type_distance(af, " 26x ");
    w.open(&b_file);
    let b = w.sessions.tab();
    w.apply(22.);
    w.open_extrude_form();
    let bf = w.feature();
    w.type_distance(bf, " Bx ");
    w.round(a);
    (a, b, af, bf)
}

fn open_empty_form(w: &mut Window) {
    assert!(w.begin_new());
    w.literal_new(NewContent::Empty);
}

fn finish_returned_triangle(w: &mut Window) {
    w.assert_literal_new(NewContent::Empty);
    let request = w.answer_new(NewChoice::Create).expect("Empty");
    if w.drawn == Drawn::Native {
        w.create_from_new(request, Ok(())).expect("create Empty");
    } else {
        // Same DocumentSession creation job with an explicit mock factory. This
        // is owner/action evidence; the separate true-stub gate proves refusal.
        let (tx, rx) = mpsc::channel();
        let root = w.private.path().to_path_buf();
        let g = crate::start_new(
            &mut w.creates,
            &Loads::default(),
            &Exports::default(),
            &mut w.input,
            request,
            move |content, _, cancel| {
                let context = OperationContext::default().with_cancel(cancel.clone());
                std::thread::spawn(move || {
                    let result = DocumentSession::create_document_in(
                        &root,
                        HistoryLimits::default(),
                        content,
                        || Ok(MockKernel::new()),
                        &context,
                    )
                    .and_then(|session| {
                        let (scene, session, _) = test_open::observed(session)?;
                        Ok(crate::creates::Candidate { scene, session })
                    });
                    tx.send(result).expect("answer");
                })
            },
        )
        .expect("original job starts");
        let candidate = crate::creates::finish_create(&mut w.creates, &mut w.input, g, wait(&rx))
            .expect("mock candidate");
        w.bind_candidate(candidate, Ok(())).expect("show Empty");
    }
    crate::sweeps::tests::window::creation::draw_triangle(w);
    let reading =
        crate::sketch_facts::read(&w.sessions.export_path().expect("New model")).expect("read");
    assert_eq!(
        crate::transaction_tests::stored_vertices(
            &reading,
            crate::transaction_tests::line_sketch(&reading)
        )
        .iter()
        .map(|v| v.start_mm)
        .collect::<Vec<_>>(),
        vec![[0., 0.], [20., 0.], [20., 10.]]
    );
    assert_eq!(
        ferritecad_fixtures::expression_slot(
            &reading,
            ferritecad_document::ExpressionSlot::ExtrudeDistance
        )
        .expression
        .value(),
        10.
    );
}

#[test]
fn cancel_preserves_new_and_every_parked_form() {
    let root = tempfile::tempdir().expect("root");
    let mut w = Window::new(Drawn::Mock, None);
    let (a, b, af, bf) = two_forms(&mut w, root.path());
    open_empty_form(&mut w);
    assert!(w.begin_quit());
    assert!(
        matches!(w.plan(), Plan::Review {forms, documents, ..} if forms.len() == 3 && documents.len() == 2)
    );
    w.stop_quit();
    assert_eq!(w.sessions.tab(), a);
    w.assert_literal_new(NewContent::Empty);
    assert!(w.answer_new(NewChoice::Cancel).is_none());
    assert_eq!(w.distance_draft(), Some((af, " 26x ")));
    w.round(b);
    assert_eq!(w.distance_draft(), Some((bf, " Bx ")));
}

const NEW_OUTPUTS: &[&str] = &[
    "a.fcad",
    "b.fcad",
    "a-unsaved.stl",
    "a-unsaved.fbx",
    "n-created.fcad",
    "n.fcad",
    "n-unsaved.stl",
    "n-unsaved.fbx",
    "tabs/last-window",
];

fn compare_new_outputs(root: &Path) {
    use super::super::super::checkpoints::{all_sql, ids_and_refs, stl_facts};
    use crate::creates::tests::read_semantics;
    for name in NEW_OUTPUTS
        .iter()
        .copied()
        .chain(["inputs/a.fcad", "inputs/b.fcad"])
    {
        assert!(root.join(name).is_file(), "missing real GUI output: {name}");
    }
    let origin = root.join("n-created.fcad");
    let saved = root.join("n.fcad");
    assert_ne!(
        document_id(&origin),
        document_id(&root.join("a.fcad")),
        "New copied A"
    );
    assert_ne!(
        document_id(&origin),
        document_id(&root.join("b.fcad")),
        "New copied B"
    );
    close_form::compare_close(root);
    let peer_root = tempfile::tempdir().expect("peer");
    let request = peer_root.path().join("request.json");
    std::fs::write(
        &request,
        r#"{"request_version":1,"points_mm":[[0,0],[20,0],[20,10]],"height_mm":10}"#,
    )
    .expect("request");
    let template = peer_root.path().join("created.fcad");
    cli(&[
        "create-sketch-extrude".as_ref(),
        request.as_os_str(),
        "-o".as_ref(),
        template.as_os_str(),
    ]);
    crate::sweeps::tests::window::creation::cli_triangle(peer_root.path());
    let independently_created = peer_root.path().join("cli.fcad");
    assert_eq!(
        peer_stl(&origin, peer_root.path(), "original-geometry"),
        peer_stl(&template, peer_root.path(), "template-geometry"),
        "original triangle template STL"
    );
    assert_eq!(
        read_semantics(&origin).0,
        read_semantics(&independently_created).0,
        "New creation differs from CLI route"
    );
    assert_ne!(
        read_semantics(&origin).1,
        read_semantics(&independently_created).1,
        "independent creations reused UUIDs"
    );
    let reading = crate::sketch_facts::read(&origin).expect("origin");
    let peer = peer_root.path().join("edited.fcad");
    {
        let request = crate::tests::apply::expression_request(
            &ferritecad_fixtures::expression_slot(
                &reading,
                ferritecad_document::ExpressionSlot::ExtrudeDistance,
            )
            .object
            .to_string(),
            "extrude_distance",
            "7",
            "mm",
        );
        cli(&[
            "edit".as_ref(),
            origin.as_os_str(),
            "--expect-version".as_ref(),
            reading.version.content.to_string().as_ref(),
            "--request".as_ref(),
            request.path().as_os_str(),
            "--output".as_ref(),
            peer.as_os_str(),
        ])
    };
    assert_eq!(
        all_sql(&saved, &[], false),
        all_sql(&peer, &[], false),
        "New all SQL/source except write stamp"
    );
    assert_eq!(
        ids_and_refs(&saved),
        ids_and_refs(&origin),
        "New UUID/reference changed after creation"
    );
    assert_eq!(document_id(&saved), document_id(&origin));
    let expected = peer_bytes(&peer, peer_root.path(), "new-peer");
    assert_eq!(
        std::fs::read(root.join("n-unsaved.stl")).expect("STL"),
        expected.0,
        "New unsaved STL differs from CLI"
    );
    assert_eq!(
        std::fs::read(root.join("n-unsaved.fbx")).expect("FBX"),
        expected.1,
        "New unsaved FBX differs from CLI"
    );
    assert_eq!(
        peer_bytes(&saved, peer_root.path(), "new-saved"),
        expected,
        "Save changed New exports"
    );
    let (_, height, volume) = stl_facts(&expected.0);
    assert!(
        (height - 7.).abs() < 1e-4 && (volume - 700.).abs() < 1e-2,
        "New cold geometry {height} {volume}"
    );
    let listed = Folder::at(&root.join("tabs"))
        .expect("folder")
        .read()
        .expect("list")
        .expect("published");
    // The native Save dialog can spell /private/tmp as /tmp on macOS.
    // LastTabs preserves the chosen spelling; compare the actual files in order.
    let actual: Vec<_> = listed
        .paths
        .iter()
        .map(|path| std::fs::canonicalize(path).expect("listed file"))
        .collect();
    let expected: Vec<_> = [root.join("a.fcad"), saved, root.join("b.fcad")]
        .iter()
        .map(|path| std::fs::canonicalize(path).expect("expected file"))
        .collect();
    assert_eq!(actual, expected, "final LastTabs");
    let records = RecoveryStore::open(&root.join("recovery"))
        .expect("store")
        .list()
        .expect("records");
    assert_eq!(records.active, 0);
    assert_eq!(records.recoverable().count(), 0);
}

/// The same comparator refuses broken copies of the actual owner/window files.
fn compare_new_with_controls(root: &Path) {
    compare_new_outputs(root);
    let control = |name: &str, why: &str, breaks: &dyn Fn(&Path)| {
        super::super::control_of(compare_new_outputs, root, name, why, breaks);
    };
    let before = cli_runs();
    control(
        "missing New export",
        "missing real GUI output: n-unsaved.fbx",
        &|r| {
            std::fs::remove_file(r.join("n-unsaved.fbx")).expect("remove");
        },
    );
    assert_eq!(cli_runs(), before, "peer ran before output preflight");
    control(
        "wrong New SQL",
        "New all SQL/source except write stamp",
        &|r| {
            rusqlite::Connection::open(r.join("n.fcad"))
                .expect("SQL")
                .execute(
                    "UPDATE objects SET name='altered' WHERE id=(SELECT id FROM objects LIMIT 1)",
                    [],
                )
                .expect("alter SQL");
        },
    );
    control(
        "New export replaced",
        "New unsaved FBX differs from CLI",
        &|r| {
            std::fs::copy(r.join("a-unsaved.fbx"), r.join("n-unsaved.fbx")).expect("replace");
        },
    );
    control("changed B", "B was written", &|r| {
        std::fs::copy(r.join("a.fcad"), r.join("b.fcad")).expect("replace");
    });
    control("wrong LastTabs", "final LastTabs", &|r| {
        Folder::at(&r.join("tabs"))
            .expect("folder")
            .publish(&LastTabs::default())
            .expect("publish");
    });
}

fn native_new_recipe(root: &Path) {
    make_inputs(root);
    let store = RecoveryStore::open(&root.join("recovery")).expect("store");
    let folder = Folder::at(&root.join("tabs")).expect("folder");
    let mut restores = Restores::new(Ok(folder));
    let mut w = Window::new(Drawn::Native, Some(&store));
    w.open(&root.join("a.fcad"));
    let a = w.sessions.tab();
    w.apply(18.);
    w.open_extrude_form();
    let af = w.feature();
    w.type_distance(af, " 26x ");
    w.open(&root.join("b.fcad"));
    let b = w.sessions.tab();
    w.apply(22.);
    let source = w.sessions.export_path().expect("B");
    let reading = crate::sketch_facts::read(&source).expect("B");
    w.creates.sketch = crate::sketch::tests::analytic_apply::typed_circle(
        &source,
        &reading,
        crate::sketch_mode::tests::curve_edits::sketch_id(&reading),
        ["-3.5", "4.25"],
        "8",
    )
    .0;
    let b_form = format!("{:?}", w.creates.sketch);
    w.round(a);
    open_empty_form(&mut w);
    assert!(w.begin_quit());
    w.choose(Action::SaveAll);
    assert_eq!(w.plan(), Plan::SaveNext(a));
    assert!(w.write_tab(a, SaveTarget::InPlace).published);
    assert_eq!(height_of(&root.join("a.fcad")), 18.);
    assert_eq!(w.plan(), Plan::SaveNext(b));
    w.stop_quit();
    assert!(w.tabs.has_aside() && w.tabs.has_draft(b));
    assert_eq!(w.sessions.tab(), a);
    finish_returned_triangle(&mut w);
    let n = w.sessions.tab();
    assert!(
        w.save(SaveTarget::As(root.join("n-created.fcad")))
            .published
    );
    let new_ids = super::super::super::checkpoints::ids_and_refs(&root.join("n-created.fcad"));
    w.open_extrude_form();
    let nf = w.feature();
    w.type_distance(nf, "7");
    assert!(w.apply_extrude_form());
    export_bytes(
        &w.sessions.export_path().expect("New"),
        &w.sessions.suggestion().expect("alias"),
        root,
        "n-unsaved",
    );
    assert!(w.save(SaveTarget::As(root.join("n.fcad"))).published);
    assert_eq!(
        super::super::super::checkpoints::ids_and_refs(&root.join("n.fcad")),
        new_ids
    );
    w.round(b);
    assert_eq!(
        format!("{:?}", w.creates.sketch),
        b_form,
        "B form overwritten by New"
    );
    // Undo/Redo restored B's own draft, independently of the New history.
    crate::sketch::tests::press(&mut w.creates.sketch, "Undo");
    crate::sketch::tests::press(&mut w.creates.sketch, "Redo");
    assert_eq!(format!("{:?}", w.creates.sketch), b_form);
    w.round(a);
    assert_eq!(
        w.distance_draft(),
        Some((af, " 26x ")),
        "underlying A form lost"
    );
    assert!(!w.sessions.dirty());
    w.type_distance(af, "26");
    assert!(w.apply_extrude_form());
    export_bytes(
        &w.sessions.export_path().expect("A"),
        &w.sessions.suggestion().expect("alias"),
        root,
        "a-unsaved",
    );
    w.open_extrude_form();
    w.type_distance(af, " 99x ");
    let private = w.private.path().to_path_buf();
    assert!(w.begin_quit());
    w.choose(Action::SaveAll);
    assert_eq!(w.plan(), Plan::SaveNext(a));
    assert!(w.write_tab(a, SaveTarget::InPlace).published);
    assert_eq!(w.plan(), Plan::SaveNext(b));
    w.stop_quit();
    assert!(w.begin_quit());
    w.decide_quit();
    assert!(w.end_quit(&mut restores));
    assert_eq!(w.tabs.count(), 3);
    assert!(w.tabs.order().contains(&n));
    w.creates.stop_all();
    w.sessions.stop_all();
    w.tabs.stop_all();
    assert_eq!(
        std::fs::read_dir(private).expect("private").count(),
        0,
        "final private cleanup"
    );
}

#[test]
fn native_returned_new_creates_then_publishes_and_matches_cli_sql_uuid_cold_geometry_exports() {
    if !native() {
        return;
    }
    let root = tempfile::tempdir().expect("root");
    native_new_recipe(root.path());
    compare_new_with_controls(root.path());
    if let Some(artifacts) = std::env::var_os("FCAD_QUIT_NEW_ARTIFACTS") {
        let dest = PathBuf::from(artifacts);
        std::fs::create_dir_all(&dest).expect("artifacts");
        for name in ["n-unsaved.stl", "n-unsaved.fbx"] {
            std::fs::copy(root.path().join(name), dest.join(name)).expect("artifact");
        }
    }
}

#[test]
fn mixed_returned_new_creates_with_occt_without_solver_and_keeps_both_forms() {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
        || ferritecad_sketch_solver::is_available()
    {
        return;
    }
    let root = tempfile::tempdir().expect("root");
    let file = root.path().join("a.fcad");
    plate(&file, 12.);
    let mut w = Window::new(Drawn::Native, None);
    w.open(&file);
    let a = w.sessions.tab();
    w.open_extrude_form();
    let af = w.feature();
    w.type_distance(af, " a literal ");
    assert!(w.begin_new());
    w.literal_new(NewContent::SamplePlate);
    assert!(w.begin_quit());
    w.stop_quit();
    w.create_returned_form(NewContent::SamplePlate);
    assert!(!w.scene.catalogue.is_empty(), "OCCT picture never executed");
    w.round(a);
    assert_eq!(w.distance_draft(), Some((af, " a literal ")));
}

#[test]
fn native_compare_real_quit_new_gui_outputs() {
    let Some(root) = std::env::var_os("FCAD_30W_GUI_DIR") else {
        return;
    };
    assert!(native(), "GUI comparator requires native kernel");
    compare_new_with_controls(Path::new(&root));
    println!("\nFCAD_30W_GUI_COMPARE_OK all_SQL_cells=true");
}
