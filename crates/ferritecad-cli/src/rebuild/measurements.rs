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
                    "feature_id":feature, "kind":name.kind.as_str(),"digest":name.digest,
                    "producer":built.topology().producer(&name.digest),
                    "properties":values(built,kernel,target,unit),
                }));
            }
        }
        bodies.push(json!({"body_id":o.id,"properties":properties,"entities":entities}));
    }
    json!({"length_unit":unit.symbol(),"bodies":bodies})
}
