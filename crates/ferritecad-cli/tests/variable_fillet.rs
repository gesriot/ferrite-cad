// SPDX-License-Identifier: MIT
#[path = "support/document_edit.rs"]
mod document_edit;
#[path = "../../ferritecad-fixtures/tests/support/fillet_model.rs"]
mod fillet_model;
use document_edit::{edit, inspect};
use ferritecad_document::*;
use ferritecad_kernel::{OperationContext, TessellationParams};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{Dimension, Result, StableEntityId, Unit};
use fillet_model::*;
use std::{f64::consts::PI, path::Path, process::Command};

fn base(path: &Path) -> Result<Stock> {
    stock(path, Unit::Millimeter, "A")
}
fn switch(variable: Option<VariableFillet>) -> EditChange {
    EditChange::SetFilletVariable {
        object: id(7),
        variable,
    }
}
fn end(value: f64) -> Result<EditChange> {
    EditChange::constant(id(7), ExpressionSlot::FilletEndRadius, value)
}
fn rounded(path: &Path) -> Result<()> {
    let Stock {
        mut doc,
        edge,
        start,
        ..
    } = base(path)?;
    doc.write_changes(&[add(edge, 1., Some(variable(start, 3.)))])?;
    doc.close()
}
fn expected(r: f64) -> f64 {
    24000. - removed(60., 1., r)
}
fn volume(path: &Path, expected: f64) -> Result<()> {
    let doc = Document::open_read_only(path)?;
    let mut k = OcctKernel::new()?;
    let b = ferritecad_eval::rebuild_cold(&doc, &mut k, &OperationContext::default())?;
    assert!(b.all_built(), "{:?}", b.report());
    let v = k.shape_stats(b.shape(id(2)).expect("body"))?.1;
    assert!((v - expected).abs() < 1e-5, "{v} vs {expected}");
    b.release_all(&mut k);
    doc.close()
}

fn rejected(path: &Path, changes: &[EditChange], kind: &str, message: &str) {
    let err = &edit(path, &path.with_file_name("refused.fcad"), changes, 2)["error"];
    assert_eq!(err["kind"], kind, "{err}");
    assert_eq!(err["message"], message);
}

fn failed(path: &Path, changes: &[EditChange], kind: &str, reason: &str) {
    let f = id(7);
    let body = id(2);
    let err = &edit(path, &path.with_file_name("refused.fcad"), changes, 2)["error"];
    assert_eq!(err["kind"], kind, "{err}");
    assert_eq!(
        err["details"],
        format!("{f}: {reason}\n{body}: depends on {f}")
    );
    assert_eq!(err["rebuild"]["failed"][0]["message"], reason);
    let summary = err["message"].as_str().expect("readable refusal");
    assert!(!summary.contains(&f.to_string()), "{summary}");
    assert!(!summary.contains(&body.to_string()), "{summary}");
}

#[test]
fn inspect_and_cold_rebuild_in_both_length_units() -> Result<()> {
    if !native() {
        return Ok(());
    }
    for unit in [Unit::Millimeter, Unit::Inch] {
        let dir = tempfile::tempdir()?;
        let src = dir.path().join("box.fcad");
        let dst = dir.path().join("rounded.fcad");
        let Stock {
            doc, edge, start, ..
        } = stock(&src, unit, "A")?;
        doc.close()?;
        let change = add(
            edge,
            1.,
            Some(VariableFillet {
                start,
                end_radius_mm: Expression::new("3 mm", 3.)?,
            }),
        );
        edit(&src, &dst, &[change], 0);
        let facts = inspect(&dst);
        let row = &facts["fillets"][0];
        assert_eq!(
            row["start"],
            serde_json::json!({
                "id":start.id,"producer":id(3),"kind":"vertex",
                "selection":"one","digest":start.meaning.digest.to_string(),
            })
        );
        assert_eq!(
            row["end_radius"],
            serde_json::json!({
                "expression":{"source":"3 mm","value":3.},
                "display_value":3./unit.per_base_unit(),"display_unit":unit.symbol(),
            })
        );
        assert_eq!(row["display_value"], 1. / unit.per_base_unit());
        assert_eq!(row["display_unit"], unit.symbol());
        let result = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .args(["rebuild", "--json", "--cold"])
            .arg(&dst)
            .output()?;
        assert!(result.status.success());
        let cold = serde_json::from_slice::<serde_json::Value>(&result.stdout).expect("json");
        for key in ["fillets", "feature_results", "rebuild"] {
            assert_eq!(cold["result"][key], facts[key]);
        }
        let result = Command::new(env!("CARGO_BIN_EXE_ferritecad"))
            .args(["rebuild", "--cold"])
            .arg(&dst)
            .output()?;
        assert!(result.status.success());
        let text = String::from_utf8_lossy(&result.stdout);
        assert!(
            text.contains("radius 1 mm to 3 mm on 1 edge from 1 edge reference"),
            "{text}"
        );
        volume(&dst, expected(3.))?;
    }
    Ok(())
}
#[test]
fn both_mode_changes_and_end_slot_round_trip_through_edit() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("box.fcad");
    let dst = dir.path().join("constant.fcad");
    let Stock {
        doc,
        edge,
        end: vertex,
        ..
    } = base(&src)?;
    doc.close()?;
    edit(&src, &dst, &[add(edge, 1., None)], 0);
    let msg = format!(
        "cannot edit object {}: invalid input: a constant fillet has no end radius",
        id(7)
    );
    rejected(&dst, &[end(2.)?], "input", &msg);
    let variable_path = dir.path().join("var.fcad");
    edit(
        &dst,
        &variable_path,
        &[switch(Some(variable(vertex, 2.)))],
        0,
    );
    volume(&variable_path, expected(2.))?;
    let set = dir.path().join("set.fcad");
    edit(&variable_path, &set, &[end(3.)?], 0);
    volume(&set, expected(3.))?;
    let back = dir.path().join("restored.fcad");
    edit(&set, &back, &[switch(None)], 0);
    assert_eq!(inspect(&back)["fillets"], inspect(&dst)["fillets"]);
    volume(&back, expected(1.))
}
#[test]
fn length_parameter_rebuilds_the_round() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let from = dir.path().join("plate.fcad");
    let to = dir.path().join("two.fcad");
    let Stock {
        doc, edge, start, ..
    } = base(&from)?;
    doc.close()?;
    edit(
        &from,
        &to,
        &[
            EditChange::AddParameter {
                object: id(10),
                name: "a".into(),
                dimension: Dimension::Length,
                expression: "2 mm".into(),
            },
            add(
                edge,
                1.,
                Some(VariableFillet {
                    start,
                    end_radius_mm: Expression::new("a", 2.)?,
                }),
            ),
        ],
        0,
    );
    volume(&to, expected(2.))?;
    let out = dir.path().join("three.fcad");
    edit(
        &to,
        &out,
        &[EditChange::SetParameter {
            object: id(10),
            expression: "3 mm".into(),
        }],
        0,
    );
    assert_eq!(
        inspect(&out)["fillets"][0]["end_radius"]["expression"]["source"],
        "a"
    );
    volume(&out, expected(3.))
}

#[test]
fn one_undo_and_redo_per_variable_change() -> Result<()> {
    use ferritecad_jobs::{DocumentSession, HistoryLimits, LiveDocument, StepCommit};
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    let Stock {
        doc, edge, start, ..
    } = base(&path)?;
    doc.close()?;
    let ctx = OperationContext::default();
    let mut live = LiveDocument::open(
        DocumentSession::open_in(dir.path(), &path, HistoryLimits::default())?,
        OcctKernel::new()?,
        |_, _| unreachable!("no imports"),
        TessellationParams::default(),
        &ctx,
    )?;
    for (change, expected) in [
        (add(edge, 1., Some(variable(start, 3.))), expected(3.)),
        (end(2.)?, expected(2.)),
        (switch(None), expected(1.)),
        (switch(Some(variable(start, 3.))), expected(3.)),
        (EditChange::RemoveObject { object: id(7) }, 24000.),
    ] {
        let old = live.session().current().version();
        let before = std::fs::read(live.session().current().path())?;
        assert_eq!(
            live.apply(old, vec![change], &ctx)?.commit_step()?,
            StepCommit::Accepted
        );
        let new = live.session().current().version();
        assert_ne!(old, new);
        let after = std::fs::read(live.session().current().path())?;
        volume(live.session().current().path(), expected)?;
        live.undo(&ctx)?.commit_step()?;
        assert_eq!(live.session().current().version(), old);
        assert_eq!(std::fs::read(live.session().current().path())?, before);
        live.redo(&ctx)?.commit_step()?;
        assert_eq!(live.session().current().version(), new);
        assert_eq!(std::fs::read(live.session().current().path())?, after);
    }
    Ok(())
}

#[test]
fn suppress_rollback_and_insert_before_variable_fillet() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("plate.fcad");
    rounded(&path)?;
    let hidden = dir.path().join("hidden.fcad");
    edit(
        &path,
        &hidden,
        &[EditChange::SetSuppressed {
            object: id(7),
            suppressed: true,
        }],
        0,
    );
    volume(&hidden, 24000.)?;
    let rolled = dir.path().join("rolled.fcad");
    edit(
        &path,
        &rolled,
        &[EditChange::SetRollback {
            object: id(2),
            feature: Some(id(3)),
        }],
        0,
    );
    volume(&rolled, 24000.)?;
    let [sketch, hole] = drill(20., 4.)?;
    let tip = dir.path().join("tip.fcad");
    edit(
        &rolled,
        &tip,
        &[
            sketch,
            hole,
            EditChange::SetRollback {
                object: id(2),
                feature: None,
            },
        ],
        0,
    );
    assert_eq!(
        inspect(&tip)["fillets"][0]["previous_feature_id"],
        id(12).to_string()
    );
    volume(&tip, expected(3.) - 40. * PI)
}

fn drill(x: f64, diameter: f64) -> Result<[EditChange; 2]> {
    Ok([
        EditChange::AddSketch {
            object: id(11),
            name: None,
            sketch: Sketch {
                plane: id(1),
                curves: vec![SketchCurve {
                    projection: None,
                    id: ferritecad_types::StableEntityId::new(),
                    construction: false,
                    geometry: SketchGeometry::Point {
                        at: Point2::new(x, 20.)?,
                    },
                }],
                constraints: vec![],
            },
        },
        EditChange::AddFeature {
            object: id(12),
            body: id(2),
            name: None,
            feature: FeatureAddition::Hole {
                sketch: id(11),
                reversed: true,
                diameter: Expression::constant(diameter)?,
                extent: HoleExtent::ThroughAll,
                head: HoleHead::Simple,
            },
        },
    ])
}

#[test]
fn variable_requires_one_edge_and_one_vertex() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("plate.fcad");
    let Stock {
        doc, edge, start, ..
    } = base(&src)?;
    doc.close()?;
    let message = "invalid input: a variable fillet needs exactly one edge with selection one";
    let all = |r: EntityReference| {
        EntityReference::new(ReferenceMeaning {
            selection: Selection::AllDescendants,
            ..r.meaning
        })
    };
    rejected(
        &src,
        &[add(all(edge), 1., Some(variable(start, 3.)))],
        "input",
        message,
    );
    rejected(
        &src,
        &[add(edge, 1., Some(variable(all(start), 3.)))],
        "input",
        "invalid input: a variable fillet start vertex needs selection one",
    );
    let wrong = EntityReference::new(edge.meaning);
    rejected(
        &src,
        &[add(edge, 1., Some(variable(wrong, 3.)))],
        "input",
        &format!("invalid input: reference {} must name a vertex", wrong.id),
    );
    let dst = dir.path().join("out.fcad");
    edit(&src, &dst, &[add(edge, 1., Some(variable(start, 3.)))], 0);
    let other = stock(&dir.path().join("other.fcad"), Unit::Millimeter, "B")?;
    rejected(
        &dst,
        &[EditChange::SetEdges {
            object: id(7),
            edges: vec![edge, other.edge],
        }],
        "input",
        message,
    );
    Ok(())
}
#[test]
fn end_radius_must_be_positive() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("plate.fcad");
    rounded(&src)?;
    rejected(
        &src,
        &[end(0.)?],
        "input",
        "invalid input: a fillet end radius must be positive, found 0 mm",
    );
    Ok(())
}
fn contour_refusal(case: &str, message: &str) -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("plate.fcad");
    let Stock {
        doc, edge, start, ..
    } = stock(&src, Unit::Millimeter, case)?;
    doc.close()?;
    failed(
        &src,
        &[add(edge, 1., Some(variable(start, 2.)))],
        "input",
        &format!("invalid input: rounding the selected edges: {message}"),
    );
    Ok(())
}
#[test]
fn tangent_chain_is_refused() -> Result<()> {
    contour_refusal("tangent", "a variable fillet cannot follow a tangent chain")
}
#[test]
fn closed_rim_is_refused() -> Result<()> {
    contour_refusal("ring", "a variable fillet needs an open edge")
}
#[test]
fn start_must_lie_on_the_edge() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("box.fcad");
    let Stock { doc, edge, .. } = base(&src)?;
    doc.close()?;
    let other = stock(&dir.path().join("other.fcad"), Unit::Millimeter, "B")?;
    failed(
        &src,
        &[add(edge, 1., Some(variable(other.end, 2.)))],
        "input",
        "invalid input: rounding the selected edges: the fillet start vertex \
         is not an endpoint of the selected edge",
    );
    Ok(())
}
#[test]
fn clipped_round_is_refused_even_on_a_valid_solid() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("box.fcad");
    rounded(&src)?;
    failed(
        &src,
        &[end(12.)?],
        "kernel",
        "geometry kernel failure: rounding the selected edges: the variable fillet \
         reached a face outside the selected edge's endpoint faces",
    );
    Ok(())
}
#[test]
fn deleted_start_fails_the_edit_and_reopens_for_repair() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("box.fcad");
    let Stock {
        mut doc,
        edge,
        start,
        end,
    } = base(&src)?;
    doc.write_changes(&[add(edge, 1., Some(variable(start, 3.)))])?;
    doc.close()?;
    let changes = [
        EditChange::RemoveCurve {
            sketch: id(4),
            curve: StableEntityId::from_bytes(id(23).to_bytes())?,
        },
        EditChange::AddCurve {
            sketch: id(4),
            curve: SketchCurve {
                projection: None,
                id: StableEntityId::new(),
                construction: false,
                geometry: SketchGeometry::Line {
                    start: Point2::new(0., 40.)?,
                    end: Point2::new(0., 0.)?,
                },
            },
        },
    ];
    let message = format!(
        "unresolved topology reference: feature {}, reference {}: \
         unknown name: the producer minted no name with this digest",
        id(7),
        start.id
    );
    failed(&src, &changes, "topology", &message);
    let mut doc = Document::open(&src)?;
    doc.write_changes(&changes)?;
    doc.close()?;
    assert_eq!(inspect(&src)["rebuild"]["failed"][0]["message"], message);
    let dst = dir.path().join("repaired.fcad");
    edit(&src, &dst, &[switch(Some(variable(end, 3.)))], 0);
    volume(&dst, expected(3.))
}

#[test]
fn add_requires_both_endpoint_fields_and_only_null_clears_the_pair() -> Result<()> {
    if !native() {
        return Ok(());
    }
    use document_edit::edit_json;
    use ferritecad_fixtures::edit_request_json;
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("plate.fcad");
    let dst = dir.path().join("out.fcad");
    let Stock {
        doc, edge, start, ..
    } = base(&src)?;
    doc.close()?;
    for missing in ["start", "end_radius"] {
        let mut request = edit_request_json(&[add(edge, 1., Some(variable(start, 3.)))]);
        request["changes"][0]["feature"]
            .as_object_mut()
            .expect("feature")
            .remove(missing);
        let err = &edit_json(&src, &dst, &request, 2)["error"];
        assert_eq!(err["kind"], "input");
        assert_eq!(
            err["message"],
            "invalid input: a variable fillet needs both start and end_radius"
        );
    }
    let mut request = edit_request_json(&[switch(None)]);
    request["changes"][0]
        .as_object_mut()
        .expect("change")
        .remove("variable");
    let err = &edit_json(&src, &dst, &request, 2)["error"];
    assert_eq!(err["kind"], "input");
    assert_eq!(err["message"], "invalid input: invalid edit request JSON");
    Ok(())
}

#[test]
fn unknown_edge_is_a_topology_error_before_resolving_the_start() -> Result<()> {
    if !native() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let src = dir.path().join("plate.fcad");
    let Stock {
        doc,
        mut edge,
        start,
        ..
    } = base(&src)?;
    doc.close()?;
    edge.meaning.digest = ferritecad_types::ContentHash::of_bytes(b"missing edge");
    let reason = format!(
        "unresolved topology reference: feature {}, reference {}: \
         unknown name: the producer minted no name with this digest",
        id(7),
        edge.id
    );
    failed(
        &src,
        &[add(edge, 1., Some(variable(start, 3.)))],
        "topology",
        &reason,
    );
    Ok(())
}
