// SPDX-License-Identifier: MIT
//! §30V: real window owners and egui widgets, without an OS window.
use super::*;
use crate::last_tabs::Folder;
use crate::restores::Restores;

#[test]
fn native_cancelled_quit_returns_form_for_apply_export_save_and_final_quit() {
    if !native() {
        return;
    }
    let root = tempfile::tempdir().expect("root");
    make_inputs(root.path());
    let store = RecoveryStore::open(&root.path().join("recovery")).expect("store");
    let folder = Folder::at(&root.path().join("tabs")).expect("folder");
    let mut restores = Restores::new(Ok(folder.clone()));
    let mut w = Window::new(Drawn::Native, Some(&store));
    w.open(&root.path().join("a.fcad"));
    let a = w.sessions.tab();
    w.apply(18.);
    w.open_extrude_form();
    let f = w.feature();
    w.type_distance(f, " 26x ");
    w.open(&root.path().join("b.fcad"));
    let b = w.sessions.tab();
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
    w.create(ferritecad_jobs::NewDocument::Empty).expect("C");
    let c = w.sessions.tab();
    w.round(a);
    assert!(w.begin_quit());
    w.choose(Action::SaveAll);
    assert_eq!(w.plan(), Plan::SaveNext(a));
    assert!(w.write_tab(a, SaveTarget::InPlace).published);
    assert_eq!(w.plan(), Plan::SaveNext(c));
    w.stop_quit();
    assert_eq!(w.tabs.count(), 3);
    w.round(b);
    assert_eq!(format!("{:?}", w.creates.sketch), b_form);
    w.round(a);
    assert_eq!(w.distance_draft(), Some((f, " 26x ")));
    assert!(!w.sessions.dirty());
    w.type_distance(f, "26");
    assert!(w.apply_extrude_form());
    let alias = w.sessions.suggestion().expect("alias");
    export_bytes(
        &w.sessions.export_path().expect("A"),
        &alias,
        root.path(),
        "a-unsaved",
    );
    w.open_extrude_form();
    w.type_distance(f, " 99x ");
    let private = w
        .sessions
        .private_directory()
        .expect("private")
        .to_path_buf();
    assert!(w.begin_quit());
    assert!(w.write_tab(a, SaveTarget::InPlace).published);
    w.decide_quit();
    assert!(w.end_quit(&mut restores));
    w.sessions.stop_all();
    w.tabs.stop_all();
    assert!(!private.exists());
    close_form::compare_close(root.path());
    let listed = folder.read().expect("list").expect("published");
    assert_eq!(
        listed.paths,
        [root.path().join("a.fcad"), root.path().join("b.fcad")]
    );
    assert_eq!(listed.active, Some(0), "A stays visible");
    assert_eq!(record_dirs(&root.path().join("recovery")), 0);
    if let Ok(dir) = std::env::var("FCAD_QUIT_DRAFT_ARTIFACTS") {
        for ext in ["stl", "fbx"] {
            std::fs::copy(
                root.path().join(format!("a-unsaved.{ext}")),
                Path::new(&dir).join(format!("quit-draft-a.{ext}")),
            )
            .expect("artifact");
        }
    }
}

#[test]
fn mixed_quit_with_occt_without_solver_returns_form_on_cancel() {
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
    w.apply(18.);
    w.open_extrude_form();
    let f = w.feature();
    w.type_distance(f, " 26x ");
    assert!(w.begin_quit());
    assert!(matches!(w.plan(), Plan::Review {forms, ..} if forms.len() == 1));
    w.stop_quit();
    assert_eq!(w.distance_draft(), Some((f, " 26x ")));
    assert_eq!(height_in(&w.sessions), 18.);
}

#[test]
fn native_compare_real_quit_draft_gui_outputs() {
    let Ok(dir) = std::env::var("FCAD_30V_GUI_DIR") else {
        return;
    };
    assert!(native(), "GUI comparator requires native geometry");
    let root = Path::new(&dir);
    close_form::compare_close(root);
    let folder = Folder::at(&root.join("tabs")).expect("tabs");
    assert_eq!(
        folder
            .read()
            .expect("list")
            .expect("successful Quit list")
            .paths,
        [root.join("a.fcad"), root.join("b.fcad")]
    );
    assert_eq!(
        record_dirs(&root.join("recovery")),
        0,
        "successful Quit left recovery leases"
    );
    println!("\nFCAD_30V_GUI_COMPARE_OK all_SQL_cells=true");
}

#[test]
fn every_saved_form_family_returns_whole_after_confirmed_quit_is_aborted() {
    close_form::form_families(true);
}
