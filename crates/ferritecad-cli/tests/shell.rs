// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;
#[path = "../../ferritecad-fixtures/tests/support/shell_model.rs"]
mod shell_model;

use document_edit::{edit, edit_json, inspect};
use ferritecad_document::*;
use ferritecad_eval::{RebuildResult, rebuild_cold};
use ferritecad_fixtures::datum_planes::circle;
use ferritecad_kernel::{GeometryKernel, OperationContext, SubShapeKind};
use ferritecad_occt::OcctKernel;
use ferritecad_topology::generative::Name;
use ferritecad_types::{ObjectId, Result};
use serde_json::Value;
use shell_model::{Blank, Model, id};
use std::collections::BTreeMap;
use std::f64::consts::PI;
use std::path::{Path, PathBuf};

fn native() -> bool {
    ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")])
}

struct Fixture {
    dir: tempfile::TempDir,
    source: PathBuf,
    body: ObjectId,
    base: ObjectId,
    top: EntityReference,
    bottom: EntityReference,
    side: EntityReference,
    blank: Blank,
}

impl Fixture {
    fn new(blank: Blank) -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("base.fcad");
        let model = Model::new(&source, &mut OcctKernel::new()?, blank)?;
        model.document.close()?;
        Ok(Self {
            dir,
            source,
            body: model.body,
            base: model.base,
            top: model.top,
            bottom: model.bottom,
            side: model.side,
            blank,
        })
    }

    fn shell(&self) -> Result<EditChange> {
        let (faces, wall) = match self.blank {
            Blank::Cylinder => (vec![self.top, self.side], 1.),
            Blank::Box => (vec![self.top], 2.),
        };
        Ok(EditChange::AddFeature {
            object: id(20),
            body: self.body,
            name: Some("Shell".into()),
            feature: FeatureAddition::Shell {
                direction: ShellDirection::Inward,
                faces,
                thickness_mm: Expression::constant(wall)?,
            },
        })
    }

    fn insert(&self) -> Result<[EditChange; 3]> {
        Ok([
            EditChange::SetRollback {
                object: self.body,
                feature: Some(self.base),
            },
            self.shell()?,
            EditChange::SetRollback {
                object: self.body,
                feature: None,
            },
        ])
    }

    fn cut(&self, support: ObjectId, end_condition: EndCondition) -> Result<[EditChange; 3]> {
        let plane = DatumPlane::Face {
            result: support,
            face: self.top,
            offset_mm: Expression::constant(0.)?,
        };
        self.cut_from(plane, true, end_condition)
    }

    fn cut_from(
        &self,
        plane: DatumPlane,
        reversed: bool,
        end_condition: EndCondition,
    ) -> Result<[EditChange; 3]> {
        let (center, radius) = match self.blank {
            Blank::Box => ([20., 15.], 3.),
            Blank::Cylinder => ([0., 0.], 2.),
        };
        Ok([
            EditChange::AddDatumPlane {
                object: id(21),
                name: Some("Cut plane".into()),
                plane,
            },
            EditChange::AddSketch {
                object: id(22),
                name: None,
                sketch: circle(id(21), center, radius)?,
            },
            EditChange::AddFeature {
                object: id(23),
                body: self.body,
                name: Some("Cut".into()),
                feature: FeatureAddition::Extrude {
                    profile: id(22),
                    regions: vec![],
                    operation: SolidOperation::Cut,
                    reversed,
                    end_condition,
                },
            },
        ])
    }

    fn apply(&self, src: &Path, label: &str, changes: &[EditChange]) -> PathBuf {
        let path = self.dir.path().join(label).with_extension("fcad");
        edit(src, &path, changes, 0);
        path
    }
}

fn cold<T>(
    path: &Path,
    check: impl FnOnce(&RebuildResult, &mut OcctKernel) -> Result<T>,
) -> Result<T> {
    let doc = Document::open_read_only(path)?;
    let mut kernel = OcctKernel::new()?;
    let built = rebuild_cold(&doc, &mut kernel, &OperationContext::default())?;
    assert!(built.all_built(), "{:?}", built.report());
    let result = check(&built, &mut kernel);
    built.release_all(&mut kernel);
    result
}

fn measure(path: &Path, feature: ObjectId) -> Result<(f64, BTreeMap<Name, usize>)> {
    cold(path, |built, kernel| {
        let shape = built.shape(feature).expect("feature built");
        assert!(kernel.is_valid(shape)?);
        assert_eq!(kernel.solid_count(shape)?, 1);
        let (_, volume) = kernel.shape_stats(shape)?;
        let names = built.topology().features[&feature]
            .bindings
            .iter()
            .map(|(name, handles)| (*name, handles.len()))
            .collect();
        Ok((volume, names))
    })
}

fn near(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() < 1e-7,
        "{actual} versus {expected}"
    );
}

fn plane(path: &Path, support: ObjectId, face: EntityReference) -> Value {
    let facts = inspect(path);
    let row = facts["datum_planes"]
        .as_array()
        .expect("planes")
        .iter()
        .find(|r| r["object"] == id(21).to_string())
        .expect("lid plane");
    assert_eq!(row["computed"]["origin"]["z"], 20.);
    assert_eq!(row["definition"]["result"], support.to_string());
    assert_eq!(
        row["definition"]["face"]["digest"],
        face.meaning.digest.to_string()
    );
    row.clone()
}

fn through(blank: Blank, expected: f64) -> Result<()> {
    if !native() {
        return Ok(());
    }
    let f = Fixture::new(blank)?;
    let alone = f.apply(&f.source, "shell", &[f.shell()?]);
    let cut = f.apply(&f.source, "cut", &f.cut(f.base, EndCondition::ThroughAll)?);
    let after = f.apply(&cut, "inserted", &f.insert()?);
    assert_eq!(plane(&cut, f.base, f.top), plane(&after, f.base, f.top));
    near(measure(&after, id(23))?.0, expected);
    assert_eq!(measure(&alone, id(20))?.1, measure(&after, id(20))?.1);
    Ok(())
}

#[test]
fn inserting_shell_preserves_the_cylinder_support_and_the_through_cut_drills_the_disk() -> Result<()>
{
    through(Blank::Cylinder, (100. - 2.0_f64.powi(2)) * PI)
}

#[test]
fn inserting_shell_preserves_the_box_support_and_the_through_cut_drills_its_floor() -> Result<()> {
    through(Blank::Box, 7152. - 18. * PI)
}

fn refused(
    f: &Fixture,
    original: &Path,
    feature: ObjectId,
    name: &str,
    kind: &str,
) -> Result<String> {
    let before = measure(original, feature)?;
    let version = inspect(original)["content_version"].clone();
    let reply = edit(
        original,
        &f.dir.path().join("refused.fcad"),
        &f.insert()?,
        2,
    );
    let error = &reply["error"];
    assert_eq!(error["kind"], kind);
    let failures = error["rebuild"]["failed"]
        .as_array()
        .expect("failed features");
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0]["id"], feature.to_string());
    assert_eq!(failures[0]["kind"], kind);
    assert!(error["message"].as_str().expect("message").contains(name));
    assert!(
        error["details"]
            .as_str()
            .expect("details")
            .contains(&feature.to_string())
    );
    assert_eq!(inspect(original)["content_version"], version);
    assert_eq!(measure(original, feature)?, before);
    Ok(failures[0]["message"].as_str().expect("reason").into())
}

#[test]
fn a_blind_cut_from_the_cylinder_lid_geometrically_refuses_the_insert() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let f = Fixture::new(Blank::Cylinder)?;
    let cut = f.apply(
        &f.source,
        "cut",
        &f.cut(
            f.base,
            EndCondition::Blind {
                distance: Expression::constant(3.)?,
            },
        )?,
    );
    near(measure(&cut, id(23))?.0, 1988. * PI);
    plane(&cut, f.base, f.top);
    assert_eq!(
        refused(&f, &cut, id(23), "Cut", "unsupported")?,
        "unsupported: cutting one shape out of another: the tool removed no material, so this is not a cut"
    );
    Ok(())
}

#[test]
fn a_fillet_resolves_the_lid_edge_in_its_new_predecessor_and_refuses_the_insert() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let f = Fixture::new(Blank::Cylinder)?;
    let edge = cold(&f.source, |b, _| {
        let naming = &b.topology().features[&f.base];
        let top = b
            .topology()
            .resolve(EntityKind::Face, id(24), f.base, &[f.top])?[0];
        let side = b
            .topology()
            .resolve(EntityKind::Face, id(24), f.base, &[f.side])?[0];
        let mutual: Vec<_> = naming
            .topology
            .entities(SubShapeKind::Edge)
            .filter(|e| {
                let faces = &naming.topology.adjacent_faces[e];
                faces.contains(&top) && faces.contains(&side)
            })
            .collect();
        assert_eq!(mutual.len(), 1);
        Ok(EntityReference::new(ReferenceMeaning {
            producer: f.base,
            kind: EntityKind::Edge,
            digest: naming.entities[&mutual[0]].digest,
            selection: Selection::One,
        }))
    })?;
    let filleted = f.apply(
        &f.source,
        "fillet",
        &[EditChange::AddFeature {
            object: id(24),
            body: f.body,
            name: Some("Fillet".into()),
            feature: FeatureAddition::Fillet {
                variable: None,
                edges: vec![edge],
                radius_mm: Expression::constant(1.)?,
            },
        }],
    );
    let reason = refused(&f, &filleted, id(24), "Fillet", "topology")?;
    assert!(
        reason.ends_with("edge deleted from the consumed result"),
        "{reason}"
    );
    Ok(())
}

#[test]
fn inserting_shell_preserves_the_named_cut_end_in_its_explicit_support() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let f = Fixture::new(Blank::Cylinder)?;
    let shell = id(20);
    let cut = id(23);
    let below_disk = DatumPlane::Offset {
        from: id(1),
        distance_mm: Expression::constant(-1.)?,
    };
    let offset_mm = Expression::constant(0.)?;
    let lid = |result| EndCondition::UpToFace {
        result,
        face: f.top,
        offset_mm: offset_mm.clone(),
    };
    let drilled = f.apply(
        &f.source,
        "to-lid",
        &f.cut_from(below_disk, false, lid(f.base))?,
    );
    let section = PI * (10.0_f64.powi(2) - 2.0_f64.powi(2));
    near(measure(&drilled, cut)?.0, section * 20.);

    let inserted = f.apply(&drilled, "inserted", &f.insert()?);
    let facts = inspect(&inserted);
    let cut_row = facts["features"]
        .as_array()
        .expect("features")
        .iter()
        .find(|row| row["feature_id"] == cut.to_string())
        .expect("stored cut");
    assert_eq!(cut_row["previous_feature_id"], shell.to_string());
    assert_eq!(cut_row["end_condition"]["result"], f.base.to_string());
    // The top and side openings leave a disk one millimetre thick.
    near(measure(&inserted, cut)?.0, section);

    let reply = edit(
        &inserted,
        &f.dir.path().join("deleted-lid.fcad"),
        &[EditChange::SetEndCondition {
            object: cut,
            end_condition: lid(shell),
        }],
        2,
    );
    let error = &reply["error"];
    assert_eq!(error["kind"], "topology");
    let reason = format!(
        "unresolved topology reference: feature {cut}, reference {}: \
         face deleted from the consumed result",
        f.top.id
    );
    assert_eq!(
        error["rebuild"]["failed"],
        serde_json::json!([{ "id": cut.to_string(), "kind": "topology", "message": reason }])
    );
    Ok(())
}

#[test]
fn suppressing_shell_switches_the_datum_between_rim_and_whole_cap() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let f = Fixture::new(Blank::Box)?;
    let shell = f.apply(&f.source, "shell", &[f.shell()?]);
    let cut = f.apply(&shell, "cut", &f.cut(id(20), EndCondition::ThroughAll)?);
    let support = plane(&cut, id(20), f.top);
    let mut path = cut;
    for (state, area, volume) in [
        (true, 1200., 24000. - 180. * PI),
        (false, 264., 7152. - 18. * PI),
    ] {
        path = f.apply(
            &path,
            if state { "suppressed" } else { "restored" },
            &[EditChange::SetSuppressed {
                object: id(20),
                suppressed: state,
            }],
        );
        assert_eq!(support, plane(&path, id(20), f.top));
        cold(&path, |b, kernel| {
            let face = b
                .topology()
                .resolve(EntityKind::Face, id(21), id(20), &[f.top])?[0];
            near(kernel.face_plane(face)?.2, area);
            Ok(())
        })?;
        near(measure(&path, id(23))?.0, volume);
    }
    Ok(())
}

#[test]
fn shell_names_survive_equivalent_through_and_blind_extents_on_an_earlier_cut() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let f = Fixture::new(Blank::Box)?;
    let cut = f.apply(
        &f.source,
        "through",
        &f.cut(f.base, EndCondition::ThroughAll)?,
    );
    let housing = f.apply(&cut, "shell", &[f.shell()?]);
    let blind = f.apply(
        &housing,
        "blind",
        &[EditChange::SetEndCondition {
            object: id(23),
            end_condition: EndCondition::Blind {
                distance: Expression::constant(25.)?,
            },
        }],
    );
    let (a, names) = measure(&housing, id(20))?;
    let (b, blind_names) = measure(&blind, id(20))?;
    near(a, b);
    assert!(!names.is_empty());
    assert_eq!(names, blind_names);
    Ok(())
}

#[test]
fn faces_and_wall_thickness_are_editable_and_a_saved_failed_shell_can_be_repaired() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let f = Fixture::new(Blank::Box)?;
    let added = f.apply(&f.source, "housing", &[f.shell()?]);
    let mut doc = Document::open(&added)?;
    let mut missing = f.top;
    missing.meaning.digest = ferritecad_types::ContentHash::of_bytes(b"unknown face");
    doc.write_changes(&[EditChange::SetFaces {
        object: id(20),
        faces: vec![missing],
    }])?;
    doc.close()?;
    let facts = inspect(&added);
    assert_eq!(facts["rebuild"]["failed"][0]["id"], id(20).to_string());
    assert_eq!(facts["rebuild"]["failed"][0]["kind"], "topology");
    let repaired = f.apply(
        &added,
        "fixed",
        &[
            EditChange::SetFaces {
                object: id(20),
                faces: vec![f.top, f.bottom],
            },
            EditChange::constant(id(20), ExpressionSlot::ShellThickness, 1.)?,
        ],
    );
    let row = &inspect(&repaired)["shells"][0];
    assert_eq!(row["display_value"], 1.);
    assert_eq!(row["faces"].as_array().expect("references").len(), 2);
    near(measure(&repaired, id(20))?.0, 24000. - 38. * 28. * 20.);
    Ok(())
}

#[test]
fn shell_units_and_named_openings_match_in_inspect_and_rebuild() -> Result<()> {
    use ferritecad_types::Unit;
    use std::process::Command;
    if !native() {
        return Ok(());
    }
    for (unit, expected) in [(Unit::Inch, 0.07874015748031496), (Unit::Millimeter, 2.)] {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("base.fcad");
        let m = Model::with_document(
            Document::create_with(&source, unit, Unit::Degree)?,
            &mut OcctKernel::new()?,
            Blank::Box,
        )?;
        m.document.close()?;
        let housing = dir.path().join("housing.fcad");
        edit(
            &source,
            &housing,
            &[EditChange::AddFeature {
                object: id(20),
                body: m.body,
                name: Some("Housing".into()),
                feature: FeatureAddition::Shell {
                    direction: ShellDirection::Inward,
                    faces: vec![m.top],
                    thickness_mm: Expression::constant(2.)?,
                },
            }],
            0,
        );
        let facts = inspect(&housing);
        let row = &facts["shells"][0];
        assert_eq!(row["direction"], "inward");
        assert_eq!(row["display_value"], expected);
        assert_eq!(row["display_unit"], unit.symbol());
        assert_eq!(row["faces"][0]["producer"], m.base.to_string());
        assert_eq!(row["faces"][0]["digest"], m.top.meaning.digest.to_string());
        let words = format!("wall thickness {expected} {}", unit.symbol());
        for cmd in ["inspect", "rebuild"] {
            let mut command = Command::new(env!("CARGO_BIN_EXE_ferritecad"));
            command.arg(cmd).arg(&housing);
            if cmd == "rebuild" {
                command.arg("--cold");
            }
            let out = command.output()?;
            assert!(out.status.success());
            let text = String::from_utf8_lossy(&out.stdout);
            assert!(text.contains(&words), "{text}");
            if cmd == "rebuild" {
                assert!(text.contains("on 1 face from 1 face reference"));
            }
        }
    }
    Ok(())
}

#[test]
fn each_shell_edit_and_deletion_has_one_reversible_revision() -> Result<()> {
    use ferritecad_jobs::{DocumentSession, HistoryLimits, LiveDocument, StepCommit};
    use ferritecad_kernel::TessellationParams;
    if !native() {
        return Ok(());
    }
    let f = Fixture::new(Blank::Box)?;
    let ctx = OperationContext::default();
    let mut live = LiveDocument::open(
        DocumentSession::open_in(f.dir.path(), &f.source, HistoryLimits::default())?,
        OcctKernel::new()?,
        |_, _| unreachable!("no imported shapes"),
        TessellationParams::default(),
        &ctx,
    )?;
    for (step, expected) in [
        (f.shell()?, 7152.),
        (
            direction(ShellDirection::Outward),
            44. * 34. * 22. - 40. * 30. * 20.,
        ),
        (
            EditChange::SetFaces {
                object: id(20),
                faces: vec![],
            },
            44. * 34. * 24. - 40. * 30. * 20.,
        ),
        (
            direction(ShellDirection::Inward),
            40. * 30. * 20. - 36. * 26. * 16.,
        ),
        (
            EditChange::SetFaces {
                object: id(20),
                faces: vec![f.top, f.bottom],
            },
            5280.,
        ),
        (
            EditChange::constant(id(20), ExpressionSlot::ShellThickness, 1.)?,
            24000. - 38. * 28. * 20.,
        ),
        (EditChange::RemoveObject { object: id(20) }, 24000.),
    ] {
        let prior = live.session().current().version();
        let before = std::fs::read(live.session().current().path())?;
        assert_eq!(
            live.apply(prior, vec![step], &ctx)?.commit_step()?,
            StepCommit::Accepted
        );
        let after = std::fs::read(live.session().current().path())?;
        let version = live.session().current().version();
        assert_ne!(version, prior);
        cold(live.session().current().path(), |b, k| {
            near(k.shape_stats(b.shape(f.body).expect("body"))?.1, expected);
            Ok(())
        })?;
        live.undo(&ctx)?.commit_step()?;
        assert_eq!(live.session().current().version(), prior);
        assert_eq!(std::fs::read(live.session().current().path())?, before);
        live.redo(&ctx)?.commit_step()?;
        assert_eq!(live.session().current().version(), version);
        assert_eq!(std::fs::read(live.session().current().path())?, after);
    }
    Ok(())
}

#[test]
fn shell_edits_reject_invalid_faces_and_thickness_before_publication() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let f = Fixture::new(Blank::Box)?;
    let shell = f.apply(&f.source, "shell", &[f.shell()?]);
    let mut edge = f.top;
    edge.meaning.kind = EntityKind::Edge;
    let duplicate = EntityReference::new(f.top.meaning);
    let mut unknown = f.top;
    unknown.meaning.digest = ferritecad_types::ContentHash::of_bytes(b"absent");
    for (i, (change, kind, reason)) in [
        (
            EditChange::SetFaces {
                object: id(20),
                faces: vec![edge],
            },
            "input",
            format!("reference {} must name a face", edge.id),
        ),
        (
            EditChange::SetFaces {
                object: id(20),
                faces: vec![f.top, duplicate],
            },
            "input",
            format!("reference {} repeats a face meaning", duplicate.id),
        ),
        (
            EditChange::constant(id(20), ExpressionSlot::ShellThickness, 0.)?,
            "input",
            "a wall thickness must be positive, found 0 mm".into(),
        ),
        (
            EditChange::SetFaces {
                object: id(20),
                faces: vec![unknown],
            },
            "topology",
            "unknown name: the producer minted no name with this digest".into(),
        ),
        (
            EditChange::constant(id(20), ExpressionSlot::ShellThickness, 16.)?,
            "kernel",
            format!("Shell {} at wall thickness 16 mm", id(20)),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let reply = edit(
            &shell,
            &f.dir.path().join(format!("refusal-{i}.fcad")),
            &[change],
            2,
        );
        let err = &reply["error"];
        assert_eq!(err["kind"], kind, "{err}");
        let msg = err.to_string();
        assert!(msg.contains(&reason), "{msg}");
        println!("Shell refusal {i}: {}", err["message"]);
    }
    Ok(())
}

#[test]
fn shell_requires_one_split_face_or_the_explicit_set_of_all_descendants() -> Result<()> {
    use ferritecad_fixtures::result_sets::{plate, slot};
    if !native() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let path = root.path().join("split.fcad");
    let mut doc = Document::create(&path)?;
    let p = plate(&mut doc)?;
    let split = slot(&doc, &p, &mut OcctKernel::new()?)?;
    doc.write_changes(&split.changes)?;
    doc.close()?;
    let mut face = split.split;
    for (selection, code) in [(Selection::One, 2), (Selection::AllDescendants, 0)] {
        face.meaning.selection = selection;
        let dest = root.path().join(if code == 2 {
            "refused.fcad"
        } else {
            "two.fcad"
        });
        let reply = edit(
            &path,
            &dest,
            &[EditChange::AddFeature {
                object: id(20),
                body: p.body,
                name: Some("Housing".into()),
                feature: FeatureAddition::Shell {
                    direction: ShellDirection::Inward,
                    faces: vec![face],
                    thickness_mm: Expression::constant(1.)?,
                },
            }],
            code,
        );
        if code == 2 {
            assert_eq!(reply["error"]["kind"], "topology");
            let failed = &reply["error"]["rebuild"]["failed"][0];
            assert_eq!(failed["id"], id(20).to_string());
            assert!(
                failed["message"]
                    .as_str()
                    .expect("error")
                    .ends_with("face split into 2 faces; selection one refuses to choose")
            );
        } else {
            cold(&dest, |b, k| {
                let h = b.shape(id(20)).expect("shell");
                assert!(k.is_valid(h)?);
                assert_eq!(k.solid_count(h)?, 2);
                // Each 28 x 40 x 10 member opens its 28 x 10 front face.
                near(k.shape_stats(h)?.1, 2. * (28. * 40. * 10. - 26. * 39. * 8.));
                Ok(())
            })?;
        }
    }
    Ok(())
}

fn direction(direction: ShellDirection) -> EditChange {
    EditChange::SetShellDirection {
        object: id(20),
        direction,
    }
}

fn sealed(body: ObjectId) -> Result<EditChange> {
    Ok(EditChange::AddFeature {
        body,
        object: id(20),
        name: Some("Cover".into()),
        feature: FeatureAddition::Shell {
            direction: ShellDirection::Outward,
            faces: vec![],
            thickness_mm: Expression::constant(2.)?,
        },
    })
}

#[test]
fn inspect_and_cold_rebuild_show_the_same_closed_wall_in_both_units() -> Result<()> {
    use ferritecad_types::Unit;
    use std::process::Command;
    if !native() {
        return Ok(());
    }
    for unit in [Unit::Millimeter, Unit::Inch] {
        let root = tempfile::tempdir()?;
        let from = root.path().join("base.fcad");
        let wall = root.path().join("wall.fcad");
        let m = Model::with_document(
            Document::create_with(&from, unit, Unit::Degree)?,
            &mut OcctKernel::new()?,
            Blank::Box,
        )?;
        m.document.close()?;
        edit(&from, &wall, &[sealed(m.body)?], 0);
        let facts = inspect(&wall);
        let row = &facts["shells"][0];
        assert_eq!(row["faces"], serde_json::json!([]));
        assert_eq!(row["direction"], "outward");
        let t = if unit == Unit::Inch { 2. / 25.4 } else { 2. };
        assert_eq!(row["display_value"], t);
        assert_eq!(row["display_unit"], unit.symbol());
        let report = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .args(["rebuild", "--cold", "--json"])
            .arg(&wall)
            .output()?;
        assert!(report.status.success());
        let json = serde_json::from_slice::<Value>(&report.stdout).expect("rebuild");
        for key in ["shells", "feature_results", "rebuild"] {
            assert_eq!(json["result"][key], facts[key]);
        }
        let report = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .args(["rebuild", "--cold"])
            .arg(&wall)
            .output()?;
        assert!(report.status.success());
        let text = String::from_utf8_lossy(&report.stdout);
        let line = text
            .lines()
            .find(|l| l.contains("wall thickness"))
            .expect("wall");
        let expected = format!(
            "12 named faces; outward wall thickness {t} {}, closed; 1 solid",
            unit.symbol()
        );
        assert!(line.ends_with(&expected), "{line}");
    }
    Ok(())
}

#[test]
fn unknown_direction_on_creation_and_edit_refuses_the_whole_request() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let f = Fixture::new(Blank::Box)?;
    let housing = f.apply(&f.source, "shell", &[f.shell()?]);
    let mut add = ferritecad_fixtures::edit_request_json(&[sealed(f.body)?]);
    add["changes"][0]["feature"]["direction"] = "both".into();
    let mut set = ferritecad_fixtures::edit_request_json(&[direction(ShellDirection::Inward)]);
    set["changes"][0]["direction"] = "both".into();
    for (source, request) in [(&f.source, add), (&housing, set)] {
        let reply = edit_json(source, &f.dir.path().join("reject.fcad"), &request, 2);
        let err = &reply["error"];
        assert_eq!(err["kind"], "input", "{err}");
        assert_eq!(err["message"], "invalid input: invalid edit request JSON");
        let cause = err["causes"][0].as_str().expect("JSON parse error");
        assert_eq!(
            cause.split(" at line ").next(),
            Some("unknown variant `both`, expected `inward` or `outward`")
        );
    }
    Ok(())
}

#[test]
fn only_shell_accepts_an_empty_selection_and_a_wall_direction() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let f = Fixture::new(Blank::Box)?;
    let draft = f.apply(
        &f.source,
        "draft",
        &[EditChange::AddFeature {
            object: id(20),
            body: f.body,
            name: None,
            feature: FeatureAddition::Draft {
                faces: vec![f.side],
                plane: id(1),
                reversed: false,
                angle: Expression::constant(0.05)?,
            },
        }],
    );
    for (request, reason) in [
        (
            EditChange::SetFaces {
                object: id(20),
                faces: vec![],
            },
            "a draft needs 1 to 1000 faces, found 0",
        ),
        (
            direction(ShellDirection::Outward),
            "only a Shell has a wall direction",
        ),
    ] {
        let reply = edit(&draft, &f.dir.path().join("bad.fcad"), &[request], 2);
        assert_eq!(reply["error"]["kind"], "input");
        assert_eq!(
            reply["error"]["message"],
            format!("cannot edit object {}: invalid input: {reason}", id(20))
        );
    }
    Ok(())
}

#[test]
fn a_closed_wall_requires_one_member_and_accepts_an_upstream_selection() -> Result<()> {
    use ferritecad_fixtures::result_sets::{extrusion, rectangle};
    if !native() {
        return Ok(());
    }
    let f = Fixture::new(Blank::Box)?;
    let two = f.apply(
        &f.source,
        "two",
        &[
            EditChange::AddSketch {
                object: id(30),
                name: None,
                sketch: rectangle(id(1), [50., 0.], [55., 5.])?,
            },
            EditChange::AddFeature {
                object: id(31),
                body: f.body,
                name: None,
                feature: extrusion(id(30), SolidOperation::Add, 5.)?,
            },
        ],
    );
    let reply = edit(&two, &f.dir.path().join("bad.fcad"), &[sealed(f.body)?], 2);
    let error = &reply["error"];
    assert_eq!(error["kind"], "topology", "{error}");
    let failed = &error["rebuild"]["failed"][0];
    assert_eq!(failed["id"], id(20).to_string());
    assert_eq!(
        failed["message"],
        "unresolved topology reference: hollowing a solid: \
         a closed shell needs exactly one solid, found 2"
    );
    let selected = f.apply(
        &two,
        "one",
        &[
            EditChange::AddFeature {
                object: id(32),
                body: f.body,
                name: None,
                feature: FeatureAddition::KeepSolids {
                    selection: KeepSelection::ContainingFaces(vec![f.top]),
                },
            },
            sealed(f.body)?,
        ],
    );
    near(
        measure(&selected, id(20))?.0,
        44. * 34. * 24. - 40. * 30. * 20.,
    );
    Ok(())
}

#[test]
fn suppress_rollback_and_insert_before_a_closed_shell() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let f = Fixture::new(Blank::Box)?;
    let wall = f.apply(&f.source, "wall", &[sealed(f.body)?]);
    let hidden = f.apply(
        &wall,
        "hide",
        &[EditChange::SetSuppressed {
            object: id(20),
            suppressed: true,
        }],
    );
    let back = f.apply(
        &wall,
        "back",
        &[EditChange::SetRollback {
            object: f.body,
            feature: Some(f.base),
        }],
    );
    for file in [&hidden, &back] {
        cold(file, |b, k| {
            near(
                k.shape_stats(b.shape(f.body).expect("solid"))?.1,
                40. * 30. * 20.,
            );
            if file == &hidden {
                assert_eq!(b.report().suppressed, [id(20)]);
                assert_eq!(b.shape(id(20)), b.shape(f.base));
            } else {
                assert!(b.report().suppressed.is_empty());
                assert_eq!(b.shape(f.body), b.shape(f.base));
            }
            Ok(())
        })?;
    }
    let inserted = f.apply(
        &back,
        "new",
        &[
            EditChange::AddFeature {
                object: id(30),
                body: f.body,
                name: None,
                feature: FeatureAddition::KeepSolids {
                    selection: KeepSelection::All,
                },
            },
            EditChange::SetRollback {
                object: f.body,
                feature: None,
            },
        ],
    );
    assert_eq!(
        inspect(&inserted)["shells"][0]["previous_feature_id"],
        id(30).to_string()
    );
    near(
        measure(&inserted, id(20))?.0,
        44. * 34. * 24. - 40. * 30. * 20.,
    );
    Ok(())
}

#[test]
fn refuse_the_inverted_disk_and_allow_repair_of_the_saved_failure() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let f = Fixture::new(Blank::Cylinder)?;
    let disk = f.apply(&f.source, "disk", &[f.shell()?]);
    let change = direction(ShellDirection::Outward);
    let reply = edit(
        &disk,
        &f.dir.path().join("bad.fcad"),
        std::slice::from_ref(&change),
        2,
    );
    assert_eq!(reply["error"]["kind"], "kernel");
    let failed = &reply["error"]["rebuild"]["failed"];
    let message = format!(
        "geometry kernel failure: Shell {} at wall thickness 1 mm: geometry kernel failure: \
         hollowing a solid: the outward wall has a retained face with the wrong orientation",
        id(20)
    );
    assert_eq!(
        failed,
        &serde_json::json!([{"id":id(20),"kind":"kernel","message":message}])
    );
    let mut doc = Document::open(&disk)?;
    doc.write_changes(&[change])?;
    doc.close()?;
    assert_eq!(&inspect(&disk)["rebuild"]["failed"], failed);
    let repaired = f.apply(
        &disk,
        "fixed",
        &[EditChange::SetFaces {
            object: id(20),
            faces: vec![f.top],
        }],
    );
    near(
        measure(&repaired, id(20))?.0,
        PI * (11. * 11. * 21. - 10. * 10. * 20.),
    );
    Ok(())
}
