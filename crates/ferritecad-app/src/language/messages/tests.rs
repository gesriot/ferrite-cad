// SPDX-License-Identifier: MIT
use super::*;
use std::{collections::BTreeSet, fs, path::Path};

const RU: Language = Language::Russian;
const EN: Language = Language::English;

// Rust joins a continued string literal without the indentation on the next line.
fn producer_source(file: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let source = fs::read_to_string(root.join(file)).expect("diagnostic source");
    source.split("\\\n").map(str::trim_start).collect()
}

// Sample every field of the producer's actual Rust format literal. Checking the
// source path as well as the rendered text catches changes even in rare errors
// that require a corrupt document or an unavailable device to reproduce.
fn example(literal: &str) -> (String, Vec<String>) {
    let mut chunks = literal.split('{');
    let mut text = chunks.next().expect("format prefix").to_owned();
    let mut values = Vec::new();
    for (i, chunk) in chunks.enumerate() {
        let (_, suffix) = chunk.split_once('}').expect("closed field");
        let field = format!("метка{i}");
        text.push_str(&field);
        text.push_str(suffix);
        values.push(field);
    }
    (text, values)
}

#[test]
fn every_message_matches_the_producer_and_renders_its_fields() {
    let mut seen = BTreeSet::new();
    for group in catalog::GROUPS {
        let source = producer_source(group.source);
        let literals: BTreeSet<_> = source.split('"').collect();
        for &(en, ru) in group.messages {
            assert!(seen.insert(en), "duplicate diagnostic {en:?}");
            assert!(
                literals.contains(en),
                "{} no longer produces {en:?}",
                group.source
            );
            let actual = literals.get(en).expect("diagnostic literal");
            let (text, fields) = example(actual);
            let expected = render(ru, &fields.iter().map(String::as_str).collect::<Vec<_>>())
                .expect("valid translation fields");
            assert!(
                expected.chars().any(|c| ('А'..='я').contains(&c)),
                "{en:?} has no Russian text"
            );
            assert_eq!(lookup(&text).as_deref(), Some(expected.as_str()), "{en:?}");
            assert_eq!(diagnostic(EN, &text), text);
        }
    }
}

#[test]
fn refusals_keep_values_and_change_with_the_window_language() {
    let inputs = crate::quantity::Inputs::default();
    let failure = inputs
        .value("1 / (2 - 2)", ferritecad_types::Unit::Unitless, None)
        .expect_err("zero divisor");
    let en = failure.to_string();
    let pair = localized(&failure);
    assert_eq!(pair.as_str(EN), en);
    assert!(
        pair.as_str(RU).contains("Деление на ноль"),
        "{en} -> {}",
        pair.as_str(RU)
    );
    assert_eq!(failure.to_string(), en);
    let scale = ferritecad_jobs::drawing::scale("1:0").expect_err("invalid value");
    assert_eq!(
        error(RU, &scale),
        "Укажите положительный масштаб, например 1:2."
    );
    assert_eq!(error(EN, &scale), scale.to_string());
    let filename = "radius {1} (through all).fcad";
    let input = format!("{filename} is not a regular file.");
    assert_eq!(
        diagnostic(RU, &input),
        format!("«{filename}» не является обычным файлом.")
    );
    assert!(diagnostic(RU, ferritecad_jobs::STL_SOURCE_IS_DESTINATION).contains("STL"));
    assert!(!diagnostic(RU, ferritecad_jobs::STL_SOURCE_IS_DESTINATION).contains("source"));
}

#[test]
fn prefixed_diagnostics_retain_the_cause_and_identifiers() {
    let message = ferritecad_jobs::drawing::scale("0").expect_err("invalid value");
    for e in [
        CadError::constraint(message.to_string()),
        CadError::kernel(message.to_string()),
        CadError::topology(message.to_string()),
        CadError::unsupported(message.to_string()),
        CadError::rendering(message.to_string()),
    ] {
        assert_eq!(error(RU, &e), error(RU, &message));
    }
    let ids = format!("123: {message}\n456: depends on 123");
    assert_eq!(identifiers(EN, &ids), ids);
    assert_eq!(
        identifiers(RU, &ids),
        format!("123: {}\n456: зависит от 123", error(RU, &message))
    );
}

#[test]
fn constraint_links_use_the_current_sketch_labels() {
    use ferritecad_document::{
        Point2, SketchConstraintRule as Rule, SketchCurve, SketchGeometry, SketchLabels,
        SketchPointRef, SketchPointSelector,
    };
    use ferritecad_types::StableEntityId;
    let curves = [0., 1.].map(|x| SketchCurve {
        id: StableEntityId::new(),
        construction: false,
        projection: None,
        geometry: SketchGeometry::Point {
            at: Point2::new(x, 2.).expect("point"),
        },
    });
    let labels = SketchLabels::from_parts(&curves, &[], Default::default());
    let [a, b] = curves
        .each_ref()
        .map(|c| SketchPointRef::new(c.id, SketchPointSelector::At));
    let rule = labels.rule(&Rule::Coincident { a, b });
    assert_eq!(sketch(EN, &rule), rule);
    assert_eq!(sketch(RU, &rule), "Совпадение · Точка 1 и Точка 2");
    assert_eq!(
        sketch(RU, &labels.rule(&Rule::Horizontal { a, b })),
        "Горизонтальность · Точка 1 – Точка 2"
    );
}

#[test]
fn print_failure_keeps_the_name_and_mesh_diagnostic() -> ferritecad_types::Result<()> {
    use ferritecad_export::{
        ExportColourOrigin, ExportDefinitionIdentity, ExportGeometry, ExportMaterial, ExportMesh,
        ExportOccurrence, ExportSceneBuilder, ExportSource, ExportTransform, three_mf,
    };
    let mesh = ExportMesh::new(
        vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]],
        vec![[0., 0., 1.]; 3],
        vec![[0, 1, 2]],
        vec![0],
        vec![ExportMaterial::new(
            "ABS",
            [0.; 3],
            ExportColourOrigin::Source,
        )?],
    )?;
    let object = ferritecad_types::ObjectId::new();
    let source = ExportSource::Body { object };
    let mut scene = ExportSceneBuilder::new();
    let part = scene.definition(
        source.clone(),
        ExportDefinitionIdentity::Object(object),
        Some("Cap. 2".into()),
        Default::default(),
        ExportGeometry::Mesh(mesh),
    )?;
    scene.node(
        None,
        part,
        ExportTransform::IDENTITY,
        None,
        None,
        ExportOccurrence::Object(object),
    )?;
    let failure = three_mf(&scene.finish()?, &[source]).expect_err("open mesh");
    assert_eq!(error(EN, &failure), failure.to_string());
    assert_eq!(
        error(RU, &failure),
        "Не удаётся напечатать «Cap. 2». Сетка не замкнута. Каждое ребро должно соединять два треугольника."
    );
    Ok(())
}

#[test]
fn structured_refusals_preserve_converted_units() {
    use ferritecad_document::{CircleRadiusMm, Point2, SketchGeometry};
    use ferritecad_types::Unit;
    let error = SketchGeometry::Circle {
        center: Point2::new(0., 0.).expect("circle center"),
        radius: -25.4,
    }
    .validate()
    .expect_err("invalid value");
    let display = error.description().render(Unit::Inch, Unit::Degree);
    assert_eq!(
        diagnostic(RU, &display),
        "Радиус окружности – укажите значение больше нуля. Введено -1 in"
    );
    for unit in [Unit::Millimeter, Unit::Inch] {
        let error = CircleRadiusMm::new(0.).expect_err("invalid value");
        let display = error.description().render(unit, Unit::Degree);
        let ru = diagnostic(RU, &display);
        assert!(
            ru.contains("Радиус окружности") && ru.contains(unit.symbol()),
            "{display} -> {ru}"
        );
    }
}

// Check in both directions for modules with a complete set of literal refusals.
// This also detects a deleted entry and a newly introduced direct diagnostic.
#[test]
fn new_literal_refusals_in_forms_require_a_translation() {
    let keys: BTreeSet<_> = catalog::GROUPS
        .iter()
        .flat_map(|g| g.messages.iter().map(|pair| pair.0))
        .collect();
    for file in [
        "ferritecad-document/src/assembly.rs",
        "ferritecad-document/src/boss.rs",
        "ferritecad-document/src/candidate/assembly.rs",
        "ferritecad-document/src/candidate/tree.rs",
        "ferritecad-document/src/curve_edit/corners.rs",
        "ferritecad-document/src/curve_edit/cuts.rs",
        "ferritecad-document/src/curve_edit/mirror.rs",
        "ferritecad-document/src/curve_edit/offset.rs",
        "ferritecad-document/src/pattern.rs",
        "ferritecad-document/src/polygon.rs",
        "ferritecad-document/src/reference_dimension.rs",
        "ferritecad-document/src/sketch_pattern.rs",
        "ferritecad-document/src/sketch_profile.rs",
        "ferritecad-document/src/spline.rs",
        "ferritecad-document/src/step_body.rs",
        "ferritecad-document/src/text.rs",
        "ferritecad-eval/src/assembly.rs",
        "ferritecad-eval/src/cold/along.rs",
        "ferritecad-eval/src/cold/helix.rs",
        "ferritecad-eval/src/cold/pattern.rs",
        "ferritecad-eval/src/cold/rib.rs",
        "ferritecad-eval/src/convert.rs",
        "ferritecad-eval/src/datum/geometry.rs",
        "ferritecad-eval/src/dirty.rs",
        "ferritecad-eval/src/measurement.rs",
        "ferritecad-export/src/fbx/contract.rs",
        "ferritecad-export/src/fbx/mod.rs",
        "ferritecad-export/src/fbx/syntax.rs",
        "ferritecad-export/src/lib.rs",
        "ferritecad-export/src/scene.rs",
        "ferritecad-export/src/three_mf.rs",
        "ferritecad-export/src/three_mf/zip.rs",
        "ferritecad-jobs/src/assembly.rs",
        "ferritecad-jobs/src/basic_shapes.rs",
        "ferritecad-jobs/src/drawing.rs",
        "ferritecad-jobs/src/drawing/dimensions.rs",
        "ferritecad-jobs/src/dxf.rs",
        "ferritecad-jobs/src/dxf/paths.rs",
        "ferritecad-jobs/src/live.rs",
        "ferritecad-jobs/src/replacement.rs",
        "ferritecad-jobs/src/sizes.rs",
        "ferritecad-kernel/src/kernel.rs",
        "ferritecad-kernel/src/profile.rs",
        "ferritecad-kernel/src/request.rs",
        "ferritecad-scene/src/prepare/between.rs",
        "ferritecad-topology/src/derivation.rs",
        "ferritecad-topology/src/description.rs",
    ] {
        let source = producer_source(file);
        let source = source
            .split("#[cfg(test)]\nmod tests")
            .next()
            .expect("module");
        for call in source.split("CadError::").skip(1) {
            let Some((method, rest)) = call.split_once('(') else {
                continue;
            };
            if !method
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
            {
                continue;
            }
            let rest = rest.trim_start();
            let arg = rest.strip_prefix("format!(").unwrap_or(rest).trim_start();
            if let Some(literal) = arg.strip_prefix('"').and_then(|s| s.split('"').next()) {
                assert!(
                    keys.contains(literal),
                    "{file} lacks a translation for {literal:?}"
                );
            }
        }
    }
}

#[test]
fn directed_angle_messages_explain_both_limits() {
    use ferritecad_types::DirectedAngle;
    for (value, words) in [
        (f64::from_bits(1), "слишком мал"),
        (181., "против часовой стрелки"),
    ] {
        let failure = DirectedAngle::from_degrees(value).expect_err("invalid angle");
        assert!(error(RU, &failure).contains(words));
        assert_eq!(error(EN, &failure), failure.to_string());
    }
}
