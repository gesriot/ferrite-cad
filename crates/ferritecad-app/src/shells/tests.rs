// SPDX-License-Identifier: MIT
use super::shell_model::{Blank, Model, id};
use super::*;
use crate::sessions::tests::tabs::{Drawn, Window};
use crate::sketch_mode::tests::{
    widgets::{Ui, text},
    window::{apply, enter, open, version},
};
use ferritecad_document::{Document, Shell};
use ferritecad_kernel::{FaceSurface, GeometryKernel, OperationContext, SubShapeKind};
use ferritecad_occt::OcctKernel;
use ferritecad_topology::generative::Name;
use ferritecad_ui::ModelEdit;
use std::{f64::consts::PI, fs, process::Command};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

struct Fixture {
    dir: tempfile::TempDir,
    path: PathBuf,
    body: ObjectId,
    base: ObjectId,
    top: EntityReference,
    bottom: EntityReference,
    side: EntityReference,
}

impl Fixture {
    fn new(blank: Blank) -> Self {
        let dir = tempfile::tempdir().expect("fixture directory");
        let path = dir.path().join("blank.fcad");
        let Model {
            document,
            body,
            base,
            top,
            bottom,
            side,
        } = Model::new(
            &path,
            &mut OcctKernel::new().expect("native kernel available"),
            blank,
        )
        .expect("build the blank");
        document.close().expect("close the blank");
        Self {
            dir,
            path,
            body,
            base,
            top,
            bottom,
            side,
        }
    }
    fn addition(
        &self,
        object: ObjectId,
        faces: Vec<EntityReference>,
        thickness_mm: Expression,
        direction: ShellDirection,
    ) -> EditChange {
        EditChange::AddFeature {
            body: self.body,
            object,
            name: Some("Shell".into()),
            feature: FeatureAddition::Shell {
                direction,
                faces,
                thickness_mm,
            },
        }
    }
    fn saved(&self, face: EntityReference, thickness: Expression) -> Window {
        let mut d = Document::open(&self.path).expect("open the blank for writing");
        d.write_changes(&[self.addition(id(20), vec![face], thickness, ShellDirection::Inward)])
            .expect("store a Shell");
        d.close().expect("close the saved Shell");
        let mut w = open(&self.path, Drawn::Native);
        enter(&mut w, id(20), ModelEdit::EditShell);
        w
    }
    fn peer(&self, changes: &[EditChange], code: i32) -> serde_json::Value {
        let input = self.dir.path().join("request.json");
        let dst = self.dir.path().join("peer.fcad");
        fs::write(
            &input,
            ferritecad_fixtures::edit_request_json(changes).to_string(),
        )
        .expect("write peer request");
        let v = Document::open_read_only(&self.path)
            .expect("open the peer source")
            .content_version()
            .expect("version of the peer source");
        let output = Command::new(crate::creates::tests::ferritecad())
            .arg("edit")
            .arg(&self.path)
            .arg("--expect-version")
            .arg(v.to_string())
            .arg("--request")
            .arg(input)
            .arg("-o")
            .arg(&dst)
            .arg("--json")
            .output()
            .expect("run CLI edit");
        assert_eq!(output.status.code(), Some(code), "{output:?}");
        assert_eq!(dst.exists(), code == 0);
        serde_json::from_slice(&output.stdout).expect("JSON reply")
    }
}

fn constant(mm: f64) -> Expression {
    Expression::constant(mm).expect("finite thickness")
}
fn path(w: &Window) -> PathBuf {
    w.sessions
        .export_source()
        .expect("accepted document")
        .path()
        .to_owned()
}
fn near(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-7, "{a} vs {b}");
}

fn face_in(scene: &crate::LoadedScene, want: EntityReference) -> ferritecad_viewport::FacePickId {
    let p = &scene.snapshot;
    for (definition, mesh) in p.meshes().iter().enumerate() {
        for ordinal in 0..mesh.face_count() {
            let face = p.face_of(definition, ordinal).expect("numbered mesh face");
            if let [m] = scene.faces.of(face, p)
                && m.producer == want.meaning.producer
                && m.digest == want.meaning.digest
            {
                return face;
            }
        }
    }
    panic!("missing unique face {:?}", want.meaning);
}

fn pick(w: &mut Window, ui: &mut Ui, reference: EntityReference) {
    let scene = w.picture(&path(w)).expect("viewport picture");
    let face = face_in(&scene, reference);
    let v = Some(version(w));
    w.creates.sketch.shells.picker().expect("picker").receive(
        Kind::Face,
        Kind::Face.pick(
            v,
            v,
            Some(scene.faces.of(face, &scene.snapshot)),
            ferritecad_ui::Language::English,
        ),
    );
    ui.settle(w);
}

fn request(w: &mut Window, ui: &mut Ui, button: &str) -> EditRequest {
    ui.press(w, button, true);
    w.creates
        .sketch
        .shells
        .take_request()
        .expect("one widget request")
}

fn payload(path: &Path, feature: ObjectId) -> Shell {
    let obj = Document::open_read_only(path)
        .expect("open the published file")
        .object(feature)
        .expect("read the feature")
        .expect("stored feature");
    let ObjectPayload::Shell(shell) = obj.payload else {
        panic!("Shell")
    };
    shell
}

/// Sum planar faces directly. The disk's only curved face is a full cylinder
/// between its two measured planar caps.
fn measure(path: &Path, feature: ObjectId) -> (f64, f64, BTreeSet<Name>) {
    let d = Document::open_read_only(path).expect("open the published file");
    let mut k = OcctKernel::new().expect("native kernel available");
    let built = ferritecad_eval::rebuild_cold(&d, &mut k, &OperationContext::default())
        .expect("cold rebuild");
    assert!(built.all_built(), "{:?}", built.report());
    let shape = built.shape(feature).expect("built Shell");
    let volume = k.shape_stats(shape).expect("volume of the solid").1;
    let mut area = 0.;
    let mut caps = Vec::new();
    let mut radii = Vec::new();
    for face in k
        .shape_topology(shape)
        .expect("complete topology")
        .entities(SubShapeKind::Face)
    {
        match k.face_surface(face).expect("analytic face") {
            FaceSurface::Plane => {
                let (p, normal, a) = k.face_plane(face).expect("planar face");
                area += a;
                if normal[2].abs() > 0.999999 {
                    caps.push(p[2]);
                }
            }
            FaceSurface::Cylinder { radius } => radii.push(radius),
            other => panic!("unexpected surface {other:?}"),
        }
    }
    if !radii.is_empty() {
        let [r] = radii[..] else {
            panic!("one cylinder")
        };
        let [z0, z1] = caps[..] else {
            panic!("two caps")
        };
        area += 2. * PI * r * (z1 - z0).abs();
    }
    let names = built.topology().features[&feature]
        .bindings
        .keys()
        .copied()
        .collect();
    built.release_all(&mut k);
    (volume, area, names)
}

fn check_box(scene: &crate::LoadedScene, cold: &crate::LoadedScene) {
    for p in [&scene.snapshot, &cold.snapshot] {
        assert_eq!(p.meshes().len(), 1);
        assert_eq!(
            (p.face_count(), p.edge_count(), p.vertex_count()),
            (12, 24, 16)
        );
    }
    crate::feature_parity::check_boxes(scene, cold);
}

fn apply_shell(w: &mut Window, request: EditRequest, closed: bool) -> bool {
    if closed {
        crate::sketch_mode::tests::window::apply_checking_scene(w, request, Ok(()), check_box)
    } else {
        apply(w, request)
    }
}

fn creation(
    blank: Blank,
    direction: ShellDirection,
    closed: bool,
    thickness: f64,
    volume: f64,
    area: f64,
) {
    let f = Fixture::new(blank);
    let before = fs::read(&f.path).expect("initial document bytes");
    let mut w = open(&f.path, Drawn::Native);
    enter(&mut w, f.body, ModelEdit::Shell);
    let mut ui = Ui::new(&mut w);
    if direction == ShellDirection::Outward {
        ui.press(&mut w, "Outward", false);
    }
    let faces = match blank {
        _ if closed => {
            assert!(
                text(&ui.settle(&mut w))
                    .iter()
                    .any(|line| line.contains("cavity will be closed"))
            );
            vec![]
        }
        Blank::Box => vec![f.top],
        Blank::Cylinder => vec![f.top, f.side],
    };
    for reference in &faces {
        pick(&mut w, &mut ui, *reference);
    }
    if thickness != 1. {
        ui.type_value(&mut w, "1", &thickness.to_string());
    }
    let change = request(&mut w, &mut ui, "Apply");
    let [EditChange::AddFeature { object, .. }] = change.changes[..] else {
        panic!("one addition")
    };
    assert!(apply_shell(&mut w, change, closed));
    assert_eq!(
        fs::read(&f.path).expect("original file before Save"),
        before
    );
    let saved = f.dir.path().join("window.fcad");
    assert!(
        w.save(ferritecad_jobs::SaveTarget::As(saved.clone()))
            .published
    );
    // Supply the newly minted Shell ID to both builds so derived names can be
    // compared literally. Openings and amounts come from the independent model.
    let addition = f.addition(object, faces.clone(), constant(thickness), direction);
    f.peer(&[addition], 0);
    let peer = f.dir.path().join("peer.fcad");
    for p in [&peer, &saved] {
        let shell = payload(p, object);
        assert_eq!(shell.previous, f.base);
        assert_eq!(shell.direction, direction);
        assert_eq!(shell.thickness_mm, constant(thickness));
        let meanings =
            |refs: &[EntityReference]| refs.iter().map(|r| r.meaning).collect::<BTreeSet<_>>();
        assert_eq!(meanings(&shell.faces), meanings(&faces));
    }
    let (v, a, n) = measure(&saved, object);
    let (pv, pa, pn) = measure(&peer, object);
    near(v, volume);
    near(v, pv);
    near(a, area);
    near(a, pa);
    assert_eq!(n, pn);
    println!("Shell parity: {v} mm³, {a} mm², {} names", n.len());
}

#[test]
fn native_box_opened_at_the_top_matches_the_cold_cli_shell() {
    if native() {
        creation(
            Blank::Box,
            ShellDirection::Inward,
            false,
            2.,
            7152.,
            1200. + 2800. + 264. + 936. + 2. * (36. + 26.) * 18.,
        );
    }
}

#[test]
fn native_cylinder_opened_at_the_top_and_side_matches_the_cold_cli_disk() {
    if native() {
        creation(
            Blank::Cylinder,
            ShellDirection::Inward,
            false,
            1.,
            100. * PI,
            220. * PI,
        );
    }
}

#[test]
fn native_outward_and_closed_shells_match_cold_cli() {
    if !native() {
        return;
    }
    let original = 2. * (40. * 30. + (40. + 30.) * 20.);
    let outer = 2. * (44. * 34. + (44. + 34.) * 24.);
    let inner = 2. * (36. * 26. + (36. + 26.) * 16.);
    creation(
        Blank::Box,
        ShellDirection::Outward,
        false,
        2.,
        8912.,
        outer + original - 2. * 40. * 30. - 2. * (44. + 34.) * 2.,
    );
    creation(
        Blank::Box,
        ShellDirection::Outward,
        true,
        2.,
        11904.,
        outer + original,
    );
    creation(
        Blank::Box,
        ShellDirection::Inward,
        true,
        2.,
        9024.,
        original + inner,
    );
}

#[test]
fn native_edit_switches_direction_and_opens_or_closes_in_one_transaction() {
    if !native() {
        return;
    }
    use ShellDirection::{Inward, Outward};
    for (from, to, opening, volume) in [
        (Inward, Outward, true, 8912.),
        (Outward, Inward, false, 9024.),
        (Inward, Inward, false, 9024.),
    ] {
        let f = Fixture::new(Blank::Box);
        let object = id(20);
        let wall = Expression::new("1 mm + 1 mm", 2.).expect("saved formula");
        let mut doc = Document::open(&f.path).expect("open blank");
        let before = if opening { vec![] } else { vec![f.top] };
        let initial = [f.addition(object, before, wall.clone(), from)];
        doc.write_changes(&initial).expect("store shell");
        doc.close().expect("close shell");
        let mut w = open(&f.path, Drawn::Native);
        w.open_from_tree(object, ModelEdit::EditShell);
        let mut ui = Ui::new(&mut w);
        let original = fs::read(path(&w)).expect("saved bytes");
        ui.press(&mut w, "Apply", true);
        assert!(w.creates.sketch.shells.take_request().is_none());
        assert!(
            w.creates
                .sketch
                .shells
                .form
                .as_ref()
                .expect("draft")
                .changes(ferritecad_ui::Language::English)
                .expect("unchanged")
                .is_empty()
        );
        assert_eq!(original, fs::read(path(&w)).expect("unchanged bytes"));
        let mut expected = Vec::new();
        if from != to {
            ui.press(
                &mut w,
                if to == Inward { "Inward" } else { "Outward" },
                false,
            );
            expected.push(EditChange::SetShellDirection {
                object,
                direction: to,
            });
        }
        if from != to {
            let form = w
                .creates
                .sketch
                .shells
                .form
                .as_ref()
                .expect("changed draft");
            assert!(!form.unchanged());
            assert_eq!(
                form.changes(ferritecad_ui::Language::English)
                    .expect("direction only"),
                expected
            );
        }
        let faces = if opening {
            pick(&mut w, &mut ui, f.top);
            vec![f.top]
        } else {
            ui.press(&mut w, "Remove face", false);
            vec![]
        };
        expected.push(EditChange::SetFaces {
            object,
            faces: faces.clone(),
        });
        let req = request(&mut w, &mut ui, "Apply");
        assert_eq!(req.changes.len(), expected.len());
        assert!(apply_shell(&mut w, req, !opening));
        f.peer(&expected, 0);
        let peer = f.dir.path().join("peer.fcad");
        let saved = path(&w);
        for file in [&saved, &peer] {
            let shell = payload(file, object);
            assert_eq!(shell.direction, to);
            assert_eq!(shell.thickness_mm, wall);
            assert_eq!(
                shell.faces.iter().map(|r| r.meaning).collect::<Vec<_>>(),
                faces.iter().map(|r| r.meaning).collect::<Vec<_>>()
            );
        }
        let (v, a, n) = measure(&saved, object);
        let (pv, pa, pn) = measure(&peer, object);
        near(v, volume);
        near(v, pv);
        near(a, pa);
        assert_eq!(n, pn);
    }
}

#[test]
fn native_editing_openings_sends_only_faces_and_removes_the_floor() {
    if !native() {
        return;
    }
    let f = Fixture::new(Blank::Box);
    let mut w = f.saved(f.top, constant(2.));
    let mut ui = Ui::new(&mut w);
    pick(&mut w, &mut ui, f.bottom);
    let req = request(&mut w, &mut ui, "Apply");
    let [EditChange::SetFaces { object, faces }] = &req.changes[..] else {
        panic!("only openings")
    };
    assert_eq!(*object, id(20));
    assert_eq!(
        faces.iter().map(|r| r.meaning).collect::<Vec<_>>(),
        [f.top.meaning, f.bottom.meaning]
    );
    assert!(apply(&mut w, req));
    near(measure(&path(&w), id(20)).0, 5280.);
}

#[test]
fn native_editing_the_wall_sends_only_thickness() {
    if !native() {
        return;
    }
    let f = Fixture::new(Blank::Box);
    let mut w = f.saved(f.top, constant(2.));
    let mut ui = Ui::new(&mut w);
    ui.type_value(&mut w, "2", "2.00");
    ui.press(&mut w, "Apply", true);
    assert!(w.creates.sketch.shells.take_request().is_none());
    ui.type_value(&mut w, "2.00", "1");
    let req = request(&mut w, &mut ui, "Apply");
    assert_eq!(
        req.changes,
        [
            EditChange::constant(id(20), ExpressionSlot::ShellThickness, 1.)
                .expect("finite thickness")
        ]
    );
    assert!(apply(&mut w, req));
    near(measure(&path(&w), id(20)).0, 24000. - 38. * 28. * 19.);
}

#[test]
fn native_formula_is_shown_and_survives_editing_the_openings() {
    if !native() {
        return;
    }
    let f = Fixture::new(Blank::Box);
    let formula = Expression::new("1 mm + 1 mm", 2.).expect("formula and evaluated value");
    let mut w = f.saved(f.top, formula.clone());
    let mut ui = Ui::new(&mut w);
    let labels = text(&ui.settle(&mut w));
    assert!(labels.iter().any(|s| s == "1 mm + 1 mm"));
    assert!(labels.iter().any(|s| s == "Thickness (mm)"));
    ui.press(&mut w, "Apply", true);
    assert!(w.creates.sketch.shells.take_request().is_none());
    pick(&mut w, &mut ui, f.bottom);
    let req = request(&mut w, &mut ui, "Apply");
    assert!(matches!(&req.changes[..], [EditChange::SetFaces { .. }]));
    assert!(apply(&mut w, req));
    assert_eq!(payload(&path(&w), id(20)).thickness_mm, formula);
}

#[test]
fn native_edit_shell_repairs_an_unknown_saved_face() {
    if !native() {
        return;
    }
    let f = Fixture::new(Blank::Box);
    let mut unknown = f.top;
    unknown.meaning.digest = ferritecad_types::ContentHash::of_bytes(b"unknown opening");
    let mut w = f.saved(unknown, constant(2.));
    let mut ui = Ui::new(&mut w);
    assert!(text(&ui.settle(&mut w)).contains(&"Face of Extrude – missing".to_owned()));
    ui.press(&mut w, "Remove face", false);
    pick(&mut w, &mut ui, f.top);
    let req = request(&mut w, &mut ui, "Apply");
    assert!(apply(&mut w, req));
    near(measure(&path(&w), id(20)).0, 7152.);
}

#[test]
fn native_too_thick_wall_shows_the_exact_cli_refusal_and_keeps_the_form() {
    if !native() {
        return;
    }
    let f = Fixture::new(Blank::Box);
    let mut w = f.saved(f.top, constant(2.));
    let mut ui = Ui::new(&mut w);
    ui.type_value(&mut w, "2", "15");
    let req = request(&mut w, &mut ui, "Apply");
    let old = version(&w);
    let cli = f.peer(
        &[
            EditChange::constant(id(20), ExpressionSlot::ShellThickness, 15.)
                .expect("finite thickness"),
        ],
        2,
    );
    assert!(!apply(&mut w, req));
    let reason = cli["error"]["message"]
        .as_str()
        .expect("CLI refusal message");
    // Every model form frames a refused apply the same way around the library text.
    let shown = format!("Could not apply the change: {reason}");
    assert_eq!(w.sessions.status, shown);
    assert!(text(&ui.settle(&mut w)).contains(&shown));
    assert!(w.creates.sketch.shells.active());
    ui.type_value(&mut w, "15", "2");
    assert!(!text(&ui.settle(&mut w)).contains(&shown));
    assert!(w.creates.sketch.shells.active());
    assert_eq!(version(&w), old);
}

#[test]
fn native_add_and_apply_each_restore_the_exact_bytes_on_undo_and_redo() {
    if !native() {
        return;
    }
    let f = Fixture::new(Blank::Box);
    let mut w = open(&f.path, Drawn::Native);
    let mut ui = Ui::new(&mut w);
    enter(&mut w, f.body, ModelEdit::Shell);
    pick(&mut w, &mut ui, f.top);
    let add = request(&mut w, &mut ui, "Apply");
    let feature = add.changes[0].object();
    let bytes = |w: &Window| {
        (
            version(w),
            fs::read(path(w)).expect("accepted version bytes"),
        )
    };
    let roundtrip = |w: &mut Window, req| {
        let before = bytes(w);
        assert!(apply(w, req));
        let after = bytes(w);
        assert_ne!(before, after);
        w.step(true);
        assert_eq!(bytes(w), before);
        w.step(false);
        assert_eq!(bytes(w), after);
    };
    roundtrip(&mut w, add);
    enter(&mut w, feature, ModelEdit::EditShell);
    ui.type_value(&mut w, "1", "2");
    let edit = request(&mut w, &mut ui, "Apply");
    roundtrip(&mut w, edit);
}

#[path = "picking_tests.rs"]
mod picking;

#[test]
fn native_cancelling_a_completed_shell_candidate_releases_its_shapes() {
    if !native() {
        return;
    }
    let f = Fixture::new(Blank::Box);
    let mut w = Window::new(Drawn::Native, None);
    let (scene, tab, probe) = crate::sessions::test_open::native_counted(w.private.path(), &f.path)
        .expect("observed native session");
    let shown = tab.current().path().to_owned();
    w.present(
        &shown,
        Ok(scene),
        crate::sessions::Bind::Open(Box::new(tab)),
        Ok(()),
    )
    .expect("present the initial scene");
    enter(&mut w, f.body, ModelEdit::Shell);
    let mut ui = Ui::new(&mut w);
    pick(&mut w, &mut ui, f.top);
    let req = request(&mut w, &mut ui, "Apply");
    let baseline = probe.lock().expect("kernel probe").live;
    let prior = version(&w);
    let (tx, rx) = std::sync::mpsc::channel();
    let address = w
        .sessions
        .apply(req.expected, req.changes, move |_, answer| {
            tx.send(answer).expect("deliver owner reply")
        })
        .expect("submit to the owning session");
    let answer = rx
        .recv_timeout(std::time::Duration::from_secs(60))
        .expect("owner reply")
        .expect("built candidate before cancellation");
    assert_eq!(probe.lock().expect("kernel probe").calls.shell, 1);
    assert!(probe.lock().expect("kernel probe").live > baseline);
    assert!(w.sessions.cancel());
    assert_eq!(
        w.sessions.finish_apply(address, Ok(answer)),
        crate::sessions::Edited::Failed
    );
    assert_eq!(version(&w), prior);
    assert_eq!(probe.lock().expect("kernel probe").live, baseline);
    assert!(!w.sessions.can_undo());
}

#[test]
fn native_shell_is_offered_on_a_solid_body_and_adds_after_its_rollback_marker() {
    if !native() {
        return;
    }
    let f = Fixture::new(Blank::Box);
    let mut doc = Document::open(&f.path).expect("open the blank");
    let wall = id(20);
    doc.write_changes(&[
        f.addition(wall, vec![f.top], constant(2.), ShellDirection::Inward),
        EditChange::SetRollback {
            object: f.body,
            feature: Some(f.base),
        },
    ])
    .expect("set the rollback marker");
    doc.close().expect("close the rolled-back file");
    let mut w = open(&f.path, Drawn::Native);
    let source = w
        .scene
        .edit_source
        .as_ref()
        .expect("accepted model catalogue");
    for row in &source.model_tree.rows {
        let offered = crate::commands::actions(source, row.id);
        assert_eq!(offered.contains(&ModelEdit::Shell), row.id.0 == f.body);
        assert_eq!(offered.contains(&ModelEdit::EditShell), row.id.0 == wall);
    }
    enter(&mut w, f.body, ModelEdit::Shell);
    let mut ui = Ui::new(&mut w);
    pick(&mut w, &mut ui, f.top);
    let add = request(&mut w, &mut ui, "Apply");
    let new = add.changes[0].object();
    // Check the insertion through the document writer. A second opening
    // on a thin wall need not be a buildable shape.
    let copy = f.dir.path().join("insertion.fcad");
    fs::copy(&f.path, &copy).expect("copy the independent blank");
    let mut doc = Document::open(&copy).expect("writable insertion peer");
    doc.write_changes(&add.changes).expect("insert at rollback");
    doc.close().expect("close the insertion peer");
    assert_eq!(payload(&copy, new).previous, f.base);
    assert_eq!(payload(&copy, wall).previous, new);
}

use crate::holes::direct;
#[path = "../../../ferritecad-fixtures/tests/support/draft_model.rs"]
mod draft_model;
mod drafting;
mod face_edits;

#[test]
fn preview_shell_cancel() {
    if !native() {
        return;
    }
    let f = Fixture::new(Blank::Box);
    let mut w = open(&f.path, Drawn::Native);
    enter(&mut w, f.body, ModelEdit::Shell);
    let mut ui = Ui::new(&mut w);
    pick(&mut w, &mut ui, f.top);
    ui.type_value(&mut w, "1", "2");
    crate::sessions::preview::tests::cancel_changed(&mut w, &mut ui);
}

#[test]
fn clear_forms_12_edit_wall_and_switch_between_step_and_whole_part() {
    if !native() {
        return;
    }
    let Some(mut gpu) = crate::feature_input::tests::renderer() else {
        return;
    };
    let f = Fixture::new(Blank::Box);
    let mut doc = Document::open(&f.path).expect("base");
    doc.write_changes(&[
        f.addition(id(20), vec![f.top], constant(2.), ShellDirection::Inward),
        EditChange::AddFeature {
            object: id(21),
            body: f.body,
            name: Some("Move".into()),
            feature: FeatureAddition::MoveBody {
                motion: ferritecad_document::Motion::Translate {
                    x: constant(50.),
                    y: constant(0.),
                    z: constant(0.),
                },
            },
        },
    ])
    .expect("later operation");
    doc.close().expect("close");
    let mut w = open(&f.path, Drawn::Native);
    enter(&mut w, id(20), ModelEdit::EditShell);
    let scene = crate::sessions::tests::add_fillet::form_picking::live_scene(&mut gpu, &f.path);
    let mut input = crate::feature_input::tests::ready(&mut gpu, &mut w, &scene);
    let mut ui = Ui::new(&mut w);
    ui.type_value(&mut w, "2", "3");
    let step = crate::sessions::preview::tests::compute(&mut w, &mut ui).expect("wall preview");
    ui.press(&mut w, "Whole part", false);
    input.sync(
        &mut w.creates.sketch,
        &mut w.sessions,
        &scene,
        ferritecad_ui::Language::English,
        |_, _| panic!("whole part needs no picking scene"),
    );
    assert!(!input.active());
    crate::edge_selection::update(
        &mut w.creates.sketch,
        &scene,
        &w.sessions,
        true,
        false,
        [true; 2],
        [false; 2],
    );
    assert!(
        text(&ui.settle(&mut w))
            .iter()
            .any(|label| label.contains("View only"))
    );
    assert!(
        !ui.preview
            .as_ref()
            .expect("whole model request")
            .changes
            .iter()
            .any(|change| matches!(change, EditChange::SetRollback { .. }))
    );
    let whole = crate::sessions::preview::tests::compute(&mut w, &mut ui).expect("whole preview");
    assert_eq!(
        whole.bounds().expect("whole").0[0] - step.bounds().expect("step").0[0],
        50.
    );
    assert!(!w.sessions.dirty());
    ui.press(&mut w, "This step", false);
    ui.settle(&mut w);
    assert!(
        ui.preview
            .as_ref()
            .expect("step again")
            .changes
            .iter()
            .any(|c| matches!(c,EditChange::SetRollback{feature:Some(x),..} if *x == id(20)))
    );
}

#[test]
fn lip_preview_and_edit_keep_the_clearance_on_the_driving_feature() -> Result<()> {
    use super::lip_model::{id as part, profile, stock};
    use ferritecad_kernel::NamingInput;
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("round.fcad");
    let doc = stock(&source, profile(0, 3., 6.)?)?;
    let mut k = OcctKernel::new()?;
    let model = ferritecad_eval::rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    let mut cap = |n| {
        ferritecad_fixtures::datum_planes::sweep_face(
            &model,
            &mut k,
            part(n),
            NamingInput::Cap { end: false },
        )
    };
    let faces = [cap(4)?, cap(7)?];
    model.release_all(&mut k);
    doc.close()?;
    let mut w = open(&source, Drawn::Native);
    enter(&mut w, part(3), ModelEdit::Lip);
    let scene = w.picture(&path(&w)).expect("picture");
    let picker = w.creates.sketch.shells.picker().expect("picker");
    for (i, item) in scene.catalogue.iter().enumerate() {
        if let ferritecad_scene::SceneItem::Body(body) = item.item {
            picker.index_body_faces(&scene.snapshot, i, &scene.faces, body);
        }
    }
    let mut ui = Ui::new(&mut w);
    pick(&mut w, &mut ui, faces[0]);
    assert!(ui.preview.is_none());
    pick(&mut w, &mut ui, faces[1]);
    let original = version(&w);
    let preview = crate::sessions::preview::tests::compute(&mut w, &mut ui).expect("pair preview");
    assert_eq!(preview.meshes().len(), 2);
    assert_eq!(version(&w), original);
    let req = request(&mut w, &mut ui, "Apply");
    let changes = req.changes.clone();
    assert_eq!(changes.len(), 2);
    let lip = changes[0].object();
    let groove = changes[1].object();
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    crate::feature_parity::compare(
        &mut w,
        &source,
        &changes,
        groove,
        10,
        62. * 42. * 5. - 33. * PI * 1.4 * 1.7,
    )?;
    enter(&mut w, lip, ModelEdit::EditLip);
    ui.type_value(&mut w, "0.2", "0.35");
    let req = request(&mut w, &mut ui, "Apply");
    assert_eq!(
        req.changes,
        [EditChange::constant(
            lip,
            ExpressionSlot::LipClearance,
            0.35
        )?]
    );
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    enter(&mut w, groove, ModelEdit::EditGroove);
    assert!(
        text(&ui.settle(&mut w))
            .iter()
            .any(|t| t.contains("dimensions and clearance"))
    );
    Ok(())
}

#[test]
fn snap_style_and_clearance_change_both_preview_meshes_and_allow_high_strain() -> Result<()> {
    use ferritecad_fixtures::snap::{faces, id as part, stock};
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("snap.fcad");
    let mut doc = Document::create(&source)?;
    stock(&mut doc, 3., 20.)?;
    doc.write_changes(&[EditChange::SetMaterial {
        object: part(2),
        material: Some(ferritecad_document::Material::new("PC/ABS", 1150.)?),
    }])?;
    let mut k = OcctKernel::new()?;
    let [base, wall] = faces(&doc, &mut k)?;
    doc.close()?;
    let mut w = Window::new(Drawn::Native, None);
    let (scene, tab) =
        crate::sessions::open_for_view(w.private.path(), &source, &OperationContext::default())?;
    let model = tab.current().path().to_owned();
    let mut accepted = None;
    w.present_with(
        &model,
        Ok(scene),
        crate::sessions::Bind::Open(Box::new(tab)),
        |s, _| {
            accepted = Some(s);
            Ok(())
        },
    )?;
    enter(&mut w, part(2), ModelEdit::Snap);
    let snapshot = accepted.expect("accepted picture");
    let v = Some(version(&w));
    w.creates
        .sketch
        .shells
        .picker()
        .expect("face picker")
        .bind_snapshot(&w.scene, &snapshot, v);
    w.creates.sketch.shells.bind_stock(&w.scene, &snapshot);
    let mut ui = Ui::new(&mut w);
    pick(&mut w, &mut ui, base);
    assert!(ui.preview.is_none());
    pick(&mut w, &mut ui, wall);
    assert!(
        text(&ui.settle(&mut w))
            .iter()
            .any(|s| s.contains("PC/ABS") && !s.contains("Warning"))
    );
    ui.type_value(&mut w, "1.5", "3");
    assert!(
        text(&ui.settle(&mut w))
            .iter()
            .any(|s| s.contains("Warning") && s.contains("PC/ABS"))
    );
    let preview = crate::sessions::preview::tests::compute(&mut w, &mut ui).expect("pair");
    assert_eq!(preview.meshes().len(), 2);
    let req = request(&mut w, &mut ui, "Apply");
    let hook = req.changes[0].object();
    let catch = req.changes[1].object();
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    enter(&mut w, hook, ModelEdit::EditHook);
    ui.press(&mut w, "Ledge", true);
    ui.type_value(&mut w, "0.2", "0.35");
    let req = request(&mut w, &mut ui, "Apply");
    assert_eq!(
        req.changes,
        [
            EditChange::SetSnapStyle {
                object: hook,
                style: ferritecad_document::SnapStyle::Ledge
            },
            EditChange::constant(hook, ExpressionSlot::SnapClearance, 0.35)?
        ]
    );
    assert!(apply(&mut w, req), "{}", w.sessions.status);
    enter(&mut w, catch, ModelEdit::EditCatch);
    assert!(
        text(&ui.settle(&mut w))
            .iter()
            .any(|s| s.contains("dimensions and clearance"))
    );
    Ok(())
}
