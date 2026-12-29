// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_eval::MeasureTarget;
use ferritecad_kernel::Measurement;
use serde_json::{Value, json};

fn values(
    built: &RebuildResult,
    kernel: &mut OcctKernel,
    target: MeasureTarget,
    unit: ferritecad_types::Unit,
) -> Value {
    use Measurement::*;
    let result = match built.measure(kernel, target, unit) {
        Ok(measured) => measured.geometry,
        Err(error) => return json!({"unavailable":error.to_string()}),
    };
    match result {
        Body {
            dimensions,
            volume,
            area,
            solids,
            cavities,
            cavity_volume,
            ..
        } => json!({
            "dimensions":dimensions,"volume":volume,"area":area,"solids":solids,
            "cavities":cavities,"cavity_volume":cavity_volume,
        }),
        Face {
            surface,
            area,
            radius,
        } => json!({"surface":surface,"area":area,"radius":radius}),
        Edge { length, radius } => json!({"length":length,"radius":radius}),
        Vertex { point } => json!({"point":point}),
    }
}

pub(super) fn bodies(
    doc: &Document,
    objects: &[ObjectRecord],
    built: &RebuildResult,
    kernel: &mut OcctKernel,
) -> Value {
    let unit = doc.meta().display_length_unit;
    let model = built.topology();
    // Suppressed tips reuse their predecessor. Use the same published names as the scene.
    let displayed: std::collections::BTreeMap<_, _> = model
        .features
        .iter()
        .filter(|(id, _)| !model.is_inherited_result(**id))
        .filter_map(|(&id, names)| Some((names.shape()?, (id, names))))
        .collect();
    let mut bodies = Vec::new();
    for o in objects {
        let ObjectPayload::Body(_) = &o.payload else {
            continue;
        };
        let target = MeasureTarget {
            body: o.id,
            entity: None,
        };
        let properties = values(built, kernel, target, unit);
        let mut entities = Vec::new();
        if let Some(shape) = built.shape(o.id)
            && let Some(&(feature, names)) = displayed.get(&shape)
        {
            for name in names.bindings.keys() {
                let target = MeasureTarget {
                    body: o.id,
                    entity: Some((feature, name.kind, name.digest)),
                };
                entities.push(json!({
                    "reference":format!("{}:{}:{}:{}",name.kind.as_str(),o.id,feature,name.digest),
                    "feature_id":feature, "kind":name.kind.as_str(),"digest":name.digest,
                    "producer":built.topology().producer(&name.digest),
                    "properties":values(built,kernel,target,unit),
                }));
            }
        }
        bodies.push(json!({"reference":format!("body:{}",o.id),"body_id":o.id,"properties":properties,"entities":entities}));
    }
    let mut occurrences = Vec::new();
    for o in objects {
        if let ObjectPayload::ImportedStep(step) = &o.payload {
            let parents: std::collections::BTreeSet<_> = step
                .scene
                .instances
                .iter()
                .filter_map(|i| i.parent)
                .collect();
            for (n, instance) in step.scene.instances.iter().enumerate() {
                if !parents.contains(&(n as u32)) {
                    occurrences.push(json!({"reference":format!("step:{}",instance.occurrence),
                        "definition":instance.definition,"name":instance.name}));
                }
            }
        }
    }
    json!({"length_unit":unit.symbol(),"bodies":bodies,"occurrences":occurrences})
}
