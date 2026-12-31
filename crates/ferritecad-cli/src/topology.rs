// SPDX-License-Identifier: MIT
//! Deterministic descriptions of complete feature output names.
use std::fmt::Write;
use std::process::ExitCode;

use ferritecad_document::{Document, ObjectRecord};
use ferritecad_eval::{RebuildResult, rebuild_cold};
use ferritecad_kernel::{GeometryKernel, OperationContext};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{CadError, Result};

use crate::{DocumentArgs, EXIT_FAILED};

pub fn print_topology(args: DocumentArgs) -> Result<ExitCode> {
    let document = Document::open_read_only(&args.path)?;
    let mut kernel = OcctKernel::new()?;
    let built = rebuild_cold(&document, &mut kernel, &OperationContext::default())?;
    let status = if built.all_built() {
        ExitCode::SUCCESS
    } else {
        EXIT_FAILED.into()
    };
    let text = report(&built, &mut kernel, true, &document.objects()?);
    built.release_all(&mut kernel);
    print!("{}", text?);
    Ok(status)
}

pub(crate) fn inspect_names(document: &Document) -> String {
    let mut dimensions = String::new();
    let result = (|| {
        let mut kernel = OcctKernel::new()?;
        let built = rebuild_cold(document, &mut kernel, &OperationContext::default())?;
        dimensions = reference_values(document, Some(&built))?;
        let text = report(&built, &mut kernel, true, &document.objects()?);
        built.release_all(&mut kernel);
        text
    })();
    if result.is_err() {
        dimensions = reference_values(document, None).unwrap_or_default();
    }
    dimensions + &result.unwrap_or_else(|error| format!("topology names unavailable: {error}\n"))
}

fn reference_values(document: &Document, built: Option<&RebuildResult>) -> Result<String> {
    use ferritecad_document::{ObjectPayload, SketchConstraintRule, SketchLabels, SketchUnits};
    let mut text = String::new();
    let units = SketchUnits::from(document.meta());
    for object in document.objects()? {
        let ObjectPayload::Sketch(sketch) = object.payload else {
            continue;
        };
        if !sketch.constraints.iter().any(|c| c.rule.is_reference()) {
            continue;
        }
        let curves = crate::render::measurement_curves(&sketch, object.id, built);
        let labels = SketchLabels::new(&sketch, units);
        for c in &sketch.constraints {
            if let SketchConstraintRule::Reference { measurement } = c.rule {
                let value = curves
                    .as_deref()
                    .and_then(|cs| {
                        measurement
                            .display_value(cs, units.length_unit(), units.angle_unit())
                            .ok()
                    })
                    .map(|(value, unit)| format!("{value} {}", unit.symbol()))
                    .unwrap_or_else(|| "unavailable".into());
                writeln!(text, "  {} {} ({value})", c.id, labels.constraint(c.id))
                    .expect("String write");
            }
        }
    }
    Ok(text)
}

/// Every feature's names in order, each with its derivation when `described`.
///
/// `rebuild --cold` leaves the derivations out: they list every node of each
/// name's graph, and a model of fifty bodies would print megabytes of them.
pub(crate) fn report(
    built: &RebuildResult,
    kernel: &mut impl GeometryKernel,
    described: bool,
    objects: &[ObjectRecord],
) -> Result<String> {
    let model = built.topology();
    let labels = model.labels(objects);
    let mut text = String::from("topology names\n");
    for (feature, names) in &model.features {
        write!(text, "  feature {feature}").expect("String write");
        if let Some(shape) = names.shape() {
            let count = kernel.solid_count(shape)?;
            let noun = if count == 1 { "solid" } else { "solids" };
            write!(text, "; {count} {noun}").expect("String write");
        }
        text.push('\n');
        for (name, entities) in &names.bindings {
            let producer = model.producer(&name.digest).ok_or_else(|| {
                CadError::topology(format!("name {} has no published producer", name.digest))
            })?;
            writeln!(
                text,
                "    producer={producer} kind={} digest={} entities={}",
                name.kind,
                name.digest,
                entities.len()
            )
            .expect("writing to a String cannot fail");
            if described {
                writeln!(text, "      {}", model.describe(*feature, *name)?)
                    .expect("writing to a String cannot fail");
            }
            let kind = match name.kind {
                ferritecad_kernel::SubShapeKind::Edge => ferritecad_document::EntityKind::Edge,
                ferritecad_kernel::SubShapeKind::Face => ferritecad_document::EntityKind::Face,
                ferritecad_kernel::SubShapeKind::Vertex => ferritecad_document::EntityKind::Vertex,
                _ => continue,
            };
            if let Some(label) = labels.geometry(producer, kind, name.digest) {
                writeln!(text, "      {label}").expect("String write");
            }
        }
    }
    if let Some(eval_asm) = built.assembly() {
        for comp in eval_asm.components.values() {
            let (Some(naming), Some(shown)) = (&comp.external_naming, comp.shown_feature) else {
                continue;
            };
            let Some(names) = naming.feature(shown) else {
                continue;
            };
            write!(text, "  component {} ({})", comp.name, comp.id).expect("String write");
            if let Some(shape) = comp.shape {
                let count = kernel.solid_count(shape)?;
                let noun = if count == 1 { "solid" } else { "solids" };
                write!(text, "; {count} {noun}").expect("String write");
            }
            text.push('\n');
            for (name, entities) in &names.bindings {
                let producer = naming.producer(&name.digest).ok_or_else(|| {
                    CadError::topology(format!("name {} has no published producer", name.digest))
                })?;
                writeln!(
                    text,
                    "    producer={producer} kind={} digest={} entities={}",
                    name.kind,
                    name.digest,
                    entities.len()
                )
                .expect("writing to a String cannot fail");
                if described {
                    writeln!(text, "      {}", naming.describe(shown, *name)?)
                        .expect("writing to a String cannot fail");
                }
            }
        }
    }
    let report = built.report();
    for failed in &report.failed {
        writeln!(text, "  feature {} failed: {}", failed.id, failed.message)
            .expect("writing to a String cannot fail");
    }
    for skipped in &report.skipped {
        writeln!(
            text,
            "  feature {} skipped: depends on {}",
            skipped.id, skipped.cause
        )
        .expect("writing to a String cannot fail");
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferritecad_document::CacheStore;
    use ferritecad_eval::{CacheOutcome, rebuild_cached};
    use ferritecad_kernel::{GeometryKernel, mock::MockKernel};

    fn cold_and_cache_report(kernel: &mut impl GeometryKernel) {
        let directory = tempfile::tempdir().expect("directory");
        let document = ferritecad_fixtures::open_plate(directory.path()).expect("plate");
        let mut cache = CacheStore::open(
            directory.path().join("names.cache"),
            document.meta().document_id,
            kernel.identity().id(),
            kernel.identity().version(),
        )
        .expect("cache");
        let context = OperationContext::default();
        let (cold, misses) =
            rebuild_cached(&document, kernel, &mut cache, &context).expect("cold rebuild");
        assert!(cold.all_built());
        assert!(
            misses
                .iter()
                .all(|event| event.outcome == CacheOutcome::Miss)
        );
        let expected = report(&cold, kernel, true, &document.objects().expect("objects"))
            .expect("cold report");
        assert_eq!(expected.matches(" entities=1").count(), 26);
        cold.release_all(kernel);
        let (warm, hits) =
            rebuild_cached(&document, kernel, &mut cache, &context).expect("cached rebuild");
        assert!(warm.all_built());
        assert!(hits.iter().all(|event| event.outcome == CacheOutcome::Hit));
        assert_eq!(
            report(&warm, kernel, true, &document.objects().expect("objects"))
                .expect("warm report"),
            expected
        );
        warm.release_all(kernel);
    }

    #[test]
    fn output_names_have_the_same_order_and_description_after_a_cache_hit() {
        cold_and_cache_report(&mut MockKernel::new());
    }

    #[test]
    fn native_output_names_have_the_same_order_and_description_after_a_cache_hit() {
        if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
            return;
        }
        cold_and_cache_report(&mut OcctKernel::new().expect("native kernel"));
    }
}
