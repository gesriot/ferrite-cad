// SPDX-License-Identifier: MIT
use ferritecad_eval::{DegradedBody, FailedFeature, RebuildReport, SkippedFeature};
#[test]
fn tree_occurrences_show_errors_root_dependencies_and_body_fallback() {
    let root = tempfile::tempdir().expect("directory");
    let path = root.path().join("broken.fcad");
    let chain = ferritecad_fixtures::write_fillet_chain(&path, 25.0).expect("fixture");
    let document = ferritecad_document::Document::open_read_only(&path).expect("document");
    let objects = document.objects().expect("objects");
    let mut tree =
        ferritecad_document::ModelTree::from_dependencies(&objects, document.dependencies());
    let report = RebuildReport {
        suppressed: Vec::new(),
        failed: vec![FailedFeature {
            reason: None,
            id: chain.first,
            kind: "kernel".into(),
            message: "radius does not fit".into(),
        }],
        skipped: vec![
            SkippedFeature {
                id: chain.second,
                cause: chain.first,
            },
            SkippedFeature {
                id: chain.body,
                cause: chain.first,
            },
        ],
        degraded_bodies: vec![DegradedBody {
            id: chain.body,
            rolled_back_to: Some(chain.extrude),
            cause: chain.first,
        }],
    };
    let statuses =
        ferritecad_scene::project_rebuild_status(&mut tree, &objects, &report, Default::default());
    assert_eq!(
        statuses.len(),
        3,
        "forms include both failed and skipped objects"
    );
    for (id, expected) in [
        (chain.first, "Failed: radius does not fit"),
        (chain.second, "not built: depends on Fillet1"),
        (chain.body, "Rolled back to Extrude1 because of Fillet1"),
    ] {
        let status = &statuses
            .iter()
            .find(|(object, _)| *object == id)
            .expect("unbuilt object status")
            .1;
        assert_eq!(status, expected);
        for row in tree.rows.iter().filter(|row| row.id.0 == id) {
            assert_eq!(&row.note, status, "tree and form share one sentence");
        }
    }
    assert_eq!(tree.unbuilt_features, 2);
    let rows = |id| {
        let rows: Vec<_> = tree.rows.iter().filter(|row| row.id.0 == id).collect();
        assert!(!rows.is_empty(), "the tree shows {id}");
        rows
    };
    for row in rows(chain.first) {
        assert!(row.note.contains("radius does not fit"));
        assert!(row.name.starts_with('⚠'));
    }
    for row in rows(chain.second) {
        assert_eq!(row.note, "not built: depends on Fillet1");
        assert!(row.name.starts_with('⚠'));
    }
    for row in rows(chain.body) {
        assert!(
            row.note
                .contains("Rolled back to Extrude1 because of Fillet1")
        );
        assert!(row.name.starts_with('⚠'));
    }
    for row in rows(chain.extrude) {
        assert!(!row.name.starts_with('⚠'), "a built feature is not marked");
    }
}
