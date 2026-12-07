// SPDX-License-Identifier: MIT
use ferritecad_document::{Document, EndCondition, Expression};
use ferritecad_fixtures::feature_changes::{body, circular_tool, edge_addition};
use serde_json::json;

fn inspect_display_lengths(unit: ferritecad_types::Unit, height: f64, amount: f64) {
    use ferritecad_fixtures::feature_changes::base_profile;
    use ferritecad_jobs::{CreateDocumentRequest, NewDocument, PlateSize, create_document};
    use ferritecad_kernel::{NamingInput, OperationContext, mock::MockKernel};

    let root = tempfile::tempdir().expect("directory");
    let path = root.path().join("plate.fcad");
    let size = PlateSize {
        width: 80.,
        depth: 60.,
        height: 25.4,
    };
    let context = OperationContext::default();
    create_document(
        CreateDocumentRequest::new(&path, NewDocument::SamplePlate(size), "test")
            .displaying(unit, ferritecad_types::Unit::Degree),
        &context,
    )
    .expect("create plate");
    let mut doc = Document::open(&path).expect("plate");
    let body = body(&doc).expect("body");
    let (base, _, _) = base_profile(&doc, body).expect("base extrusion");
    let mut kernel = MockKernel::new();
    let built = ferritecad_eval::rebuild_cold(&doc, &mut kernel, &context).expect("plate geometry");
    let face = ferritecad_fixtures::datum_planes::sweep_face(
        &built,
        &mut kernel,
        base,
        NamingInput::Cap { end: true },
    )
    .expect("end cap");
    built.release_all(&mut kernel);
    let symmetric = EndCondition::Symmetric {
        distance: Expression::constant(25.4).expect("depth"),
    };
    let to_face = EndCondition::UpToFace {
        result: base,
        face,
        offset_mm: Expression::constant(2.54).expect("offset"),
    };
    let mut changes = circular_tool(&doc, body, [16., 16.], 2., symmetric)
        .expect("symmetric cut")
        .changes;
    changes.extend(
        circular_tool(&doc, body, [32., 16.], 2., to_face)
            .expect("face cut")
            .changes,
    );
    changes.push(edge_addition(&doc, body, 0, 2.54, false).expect("fillet"));
    changes.push(edge_addition(&doc, body, 2, 2.54, true).expect("chamfer"));
    doc.write_changes(&changes).expect("write features");
    doc.close().expect("close fixture");

    let facts = serde_json::to_value(super::inspect(&path).expect("inspect")).expect("encode");
    let unit = unit.symbol();
    assert_eq!(facts["display_units"]["length"], unit);
    if ferritecad_occt::is_available() {
        assert_eq!(facts["rebuild"]["failed"], json!([]));
        assert_eq!(facts["rebuild"]["skipped"], json!([]));
    }
    let features = facts["features"].as_array().expect("extrusions");
    for (kind, field, expected) in [
        ("blind", "distance", height),
        ("symmetric", "distance", height),
        ("up_to_face", "offset", amount),
    ] {
        let end = features
            .iter()
            .map(|f| &f["end_condition"])
            .find(|end| end["kind"] == kind)
            .expect("stored end condition");
        assert_eq!(
            end[field],
            json!({"value": expected, "unit": unit}),
            "{kind}"
        );
    }
    for kind in ["fillets", "chamfers"] {
        let row = &facts[kind][0];
        assert_eq!(row["expression"]["value"], 2.54, "{kind} in millimetres");
        assert_eq!(row["display_unit"], unit, "{kind}");
        assert_eq!(row["display_value"], amount, "{kind}");
    }
}

#[test]
fn inspect_displays_saved_lengths_in_inches() {
    inspect_display_lengths(ferritecad_types::Unit::Inch, 1.0, 0.1);
}

#[test]
fn inspect_displays_saved_lengths_in_centimetres() {
    inspect_display_lengths(ferritecad_types::Unit::Centimeter, 2.54, 0.254);
}
