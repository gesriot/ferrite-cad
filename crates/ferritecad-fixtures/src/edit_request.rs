// SPDX-License-Identifier: MIT
use ferritecad_document::EditChange;
use serde_json::{Value, json};

/// Encode a test's domain changes at the CLI boundary, with explicit units.
pub fn edit_request_json(changes: &[EditChange]) -> Value {
    let mut encoded = Vec::with_capacity(changes.len());
    for change in changes {
        encoded.push(change_json(change));
        // Radius inputs take a number and a unit. Bind a shared fillet
        // parameter in the same transaction, once the rule has an ID.
        let (object, rules) = match change {
            EditChange::AddSketch { object, sketch, .. } => (object, sketch.constraints.as_slice()),
            EditChange::AddConstraint { sketch, constraint } => {
                (sketch, std::slice::from_ref(constraint))
            }
            _ => continue,
        };
        for rule in rules {
            if let ferritecad_document::SketchConstraintRule::Radius { radius, .. } = &rule.rule
                && radius.source != radius.value().to_string()
            {
                encoded.push(json!({
                    "kind":"set_expression", "object":object,
                    "slot":ferritecad_document::ExpressionSlot::Radius { constraint: rule.id },
                    "expression":radius.source,
                }));
            }
        }
    }
    json!({"request_version":1, "changes":encoded})
}

fn change_json(change: &EditChange) -> Value {
    match change {
        EditChange::AddParameter {
            object,
            name,
            dimension,
            expression,
        } => json!({
            "kind":"add_parameter", "object":object, "name":name,
            "dimension":dimension, "expression":expression,
        }),
        EditChange::SetParameter { object, expression } => json!({
            "kind":"set_parameter", "object":object, "expression":expression,
        }),
        EditChange::RenameObject { object, name } => json!({
            "kind":"rename_object", "object":object, "name":name,
        }),
        EditChange::RenameParameter { object, name } => json!({
            "kind":"rename_parameter", "object":object, "name":name,
        }),
        EditChange::SetSuppressed { object, suppressed } => {
            json!({"kind":"set_suppressed","object":object,"suppressed":suppressed})
        }
        EditChange::SetRollback {
            object,
            feature: Some(feature),
        } => {
            json!({"kind":"set_rollback","object":object,"feature":feature})
        }
        EditChange::SetRollback {
            object,
            feature: None,
        } => {
            json!({"kind":"clear_rollback","object":object})
        }
        EditChange::RemoveObject { object } => {
            json!({"kind":"remove_object","object":object})
        }
        EditChange::SetExpressionText {
            object,
            slot,
            source,
        } => json!({
            "kind":"set_expression", "object":object, "slot":slot, "expression":source,
        }),
        EditChange::AddDatumAxis { object, name, axis } => {
            json!({"kind":"add_datum_axis","object":object,"name":name,"axis":datum_axis(axis)})
        }
        EditChange::SetDatumAxis { object, axis } => {
            json!({"kind":"set_datum_axis","object":object,"axis":datum_axis(axis)})
        }
        EditChange::AddDatumPoint {
            object,
            name,
            point,
        } => {
            json!({"kind":"add_datum_point","object":object,"name":name,"point":datum_point(point)})
        }
        EditChange::SetDatumPoint { object, point } => {
            json!({"kind":"set_datum_point","object":object,"point":datum_point(point)})
        }
        EditChange::AddDatumPlane {
            object,
            name,
            plane,
        } => {
            let plane = datum_plane(plane);
            json!({"kind":"add_datum_plane", "object":object, "name":name, "plane":plane})
        }
        EditChange::SetDatumPlane { object, plane } => json!({"kind":"set_datum_plane",
            "object":object,"plane":datum_plane(plane)}),
        EditChange::SetDatumFace { object, face } => json!({"kind":"set_datum_face",
            "object":object, "face":references_json(&[*face])[0]}),
        EditChange::AddSketch {
            object,
            name,
            sketch,
        } => {
            let curves: Vec<_> = sketch.curves.iter().map(curve_json).collect();
            let constraints: Vec<_> = sketch
                .constraints
                .iter()
                .map(|constraint| {
                    change_json(&EditChange::AddConstraint {
                        sketch: *object,
                        constraint: constraint.clone(),
                    })["constraint"]
                        .clone()
                })
                .collect();
            json!({
                "kind":"add_sketch", "object":object, "name":name, "plane":sketch.plane,
                "curves":curves, "constraints":constraints
            })
        }
        EditChange::AddFeature {
            object,
            body,
            name,
            feature,
        } => {
            let feature = feature_json(feature);
            json!({
                "kind":"add_feature", "object":object, "body":body, "name":name, "feature":feature
            })
        }
        EditChange::AddBody {
            object,
            name,
            feature_object,
            feature_name,
            feature,
        } => json!({
            "kind":"add_body", "object":object, "name":name, "feature_object":feature_object,
            "feature_name":feature_name, "feature":feature_json(feature),
        }),
        EditChange::SetRegions { object, regions } => json!({
            "kind":"set_regions", "object":object, "regions":regions,
        }),
        EditChange::SetPipe {
            object,
            section,
            path,
        } => {
            json!({"kind":"set_pipe","object":object,"section":section_json(section),"path":path_json(path)})
        }
        EditChange::SetSweepProfile { object, profile } => {
            json!({"kind":"set_sweep_profile","object":object,"profile":profile})
        }
        EditChange::SetSweepPath { object, path } => {
            json!({"kind":"set_sweep_path","object":object,"path":path})
        }
        EditChange::SetHelixAxis { object, axis } => json!({
            "kind":"set_helix_axis","object":object,"axis":axis,
        }),
        EditChange::SetHelixHandedness {
            object,
            left_handed,
        } => json!({
            "kind":"set_helix_handedness","object":object,"left_handed":left_handed,
        }),
        EditChange::SetLoftProfiles { object, profiles } => json!({
            "kind":"set_loft_profiles", "object":object, "profiles":profiles,
        }),
        EditChange::SetLoftRuled { object, ruled } => json!({
            "kind":"set_loft_ruled", "object":object, "ruled":ruled,
        }),
        EditChange::SetOperation { object, operation } => json!({
            "kind":"set_operation", "object":object, "operation":operation,
        }),
        EditChange::SetReversed { object, reversed } => json!({
            "kind":"set_reversed", "object":object, "reversed":reversed,
        }),
        EditChange::SetRevolveAxis { object, axis } => json!({
            "kind":"set_revolve_axis", "object":object, "axis":axis,
        }),
        EditChange::SetRevolveExtent { object, extent } => json!({
            "kind":"set_revolve_extent", "object":object, "extent":turn_json(extent),
        }),
        EditChange::SetSplit {
            object,
            plane,
            side,
        } => json!({"kind":"set_split","object":object,
            "plane":datum_input(*plane),"side":side}),
        EditChange::RemoveSizes { object } => json!({"kind":"remove_sizes","object":object}),
        EditChange::SetSizes(table) => json!({"kind":"set_sizes","table":table}),
        EditChange::SetDrawing(sheet) => json!({"kind":"set_drawing","sheet":sheet}),
        EditChange::SetMaterial { object, material } => {
            json!({"kind":"set_material","object":object,"material":material})
        }
        EditChange::SetMotion { object, motion } => json!({"kind":"set_motion",
            "object":object,"motion":motion_json(motion)}),
        EditChange::AddStep {
            object,
            name,
            reading,
        } => json!({
            "kind":"add_step","object":object,"name":name,"file":reading.imported.source_name
        }),
        EditChange::ReplaceStep {
            object,
            replacement,
        } => json!({"kind":"replace_step","object":object,
                "file":replacement.reading.source_name}),
        EditChange::SetCopySource { object, source } => json!({"kind":"set_copy_source",
            "object":object,"source":source}),
        EditChange::SetCombineTools { object, tools } => {
            json!({"kind":"set_combine_tools","object":object,"tools":tools})
        }
        EditChange::SetKeepTools { object, keep_tools } => {
            json!({"kind":"set_keep_tools","object":object,"keep_tools":keep_tools})
        }
        EditChange::SetKeepSelection { object, selection } => json!({
            "kind":"set_keep_selection", "object":object, "selection":keep_json(selection),
        }),
        EditChange::SetFilletVariable { object, variable } => json!({
            "kind":"set_fillet_variable","object":object,
            "variable": variable.as_ref().map(variable_json),
        }),
        EditChange::SetEdges { object, edges } => json!({
            "kind":"set_edges", "object":object, "edges":references_json(edges),
        }),
        EditChange::SetHoleExtent { object, extent } => {
            json!({"kind":"set_hole_extent","object":object,
                "extent":hole_dimensions(json!(extent))})
        }
        EditChange::SetSnapStyle { object, style } => {
            json!({"kind":"set_snap_style","object":object,"style":style})
        }
        EditChange::SetGridOptions {
            object,
            cell,
            through,
        } => json!({"kind":"set_grid_options","object":object,"cell":cell,"through":through}),
        EditChange::SetThread { object, spec } => {
            json!({"kind":"set_thread","object":object,"spec":spec})
        }
        EditChange::SetHoleScrew {
            object,
            screw,
            recess,
        } => json!({"kind":"set_hole_screw","object":object,"screw":screw,"recess":recess}),
        EditChange::SetHoleHead { object, head } => {
            json!({"kind":"set_hole_head","object":object,"head":hole_dimensions(json!(head))})
        }
        EditChange::SetRib { object, side } => {
            json!({"kind":"set_rib","object":object,"side":side})
        }
        EditChange::SetBoss {
            object,
            extent,
            reversed,
        } => {
            json!({"kind":"set_boss","object":object,"extent":boss_extent(extent),"reversed":reversed})
        }
        EditChange::SetHoleDirection { object, reversed } => {
            json!({"kind":"set_hole_direction","object":object,"reversed":reversed})
        }
        EditChange::SetPatternSource { object, source } => {
            json!({"kind":"set_pattern_source","object":object,"source":source})
        }
        EditChange::SetPatternSecond { object, second } => json!({
            "kind":"set_pattern_second","object":object,"second":second.as_deref().map(rows)
        }),
        EditChange::SetPatternGeometry { object, geometry } => {
            json!({"kind":"set_pattern_geometry","object":object,"geometry":placement(geometry.clone())})
        }
        EditChange::SetDraftPlane { object, plane } => json!({
            "kind":"set_draft_plane","object":object,"plane":plane
        }),
        EditChange::SetDraftDirection { object, reversed } => json!({
            "kind":"set_draft_direction","object":object,"reversed":reversed
        }),
        EditChange::SetShellDirection { object, direction } => json!({
            "kind":"set_shell_direction","object":object,"direction":direction
        }),
        EditChange::SetFaces { object, faces } => json!({
            "kind":"set_faces", "object":object, "faces":references_json(faces),
        }),
        EditChange::SetEndCondition {
            object,
            end_condition,
        } => {
            json!({
                "kind":"set_end_condition", "object":object,
                "end_condition":end_json(end_condition)
            })
        }
        EditChange::SetExpression {
            object,
            slot,
            expression,
        } => json!({
            "kind": "set_expression", "object": object, "slot": slot,
            "value": expression.value(),
            "unit": slot.dimension().base_unit().symbol(),
        }),
        EditChange::ReplaceProjection {
            sketch,
            curve,
            source,
            ..
        } => json!({
            "kind":"replace_projection","sketch":sketch,"curve":curve,
            "result":source.result,"entity":references_json(&[source.entity])[0]
        }),
        EditChange::DetachProjection { sketch, curve } => {
            json!({"kind":"detach_projection","sketch":sketch,"curve":curve})
        }
        EditChange::AddCurve { sketch, curve } if curve.projection.is_some() => {
            let source = curve.projection.as_ref().expect("checked");
            json!({"kind":"add_projection","sketch":sketch,"curve":curve.id,"construction":curve.construction,
                "result":source.result,"entity":references_json(&[source.entity])[0]})
        }
        EditChange::AddCurve { sketch, curve } => json!({
            "kind":"add_curve", "sketch":sketch, "curve":curve_json(curve),
        }),
        EditChange::TrimCurve {
            sketch,
            curve,
            point,
        } => {
            let mut point = json!(point);
            geometry_units(&mut point, "mm");
            json!({"kind":"trim_curve","sketch":sketch,"curve":curve,"point":point})
        }
        EditChange::ExtendCurve { sketch, curve, end } => json!({
            "kind":"extend_curve","sketch":sketch,"curve":curve,"end":end,
        }),
        EditChange::FilletCorner {
            sketch,
            a,
            b,
            radius,
            parameter,
        } => json!({
            "kind":"fillet_corner","sketch":sketch,"a":a,"b":b,"radius":{"value":radius,"unit":"mm"},"parameter":parameter
        }),
        EditChange::ChamferCorner {
            sketch,
            a,
            b,
            distance,
            second,
        } => json!({
            "kind":"chamfer_corner","sketch":sketch,"a":a,"b":b,"distance":{"value":distance,"unit":"mm"},"second":second.map(|n|json!({"value":n,"unit":"mm"}))
        }),
        EditChange::MirrorCurves {
            sketch,
            curves,
            axis,
        } => json!({
            "kind":"mirror_curves","sketch":sketch,"curves":curves,"axis":axis
        }),
        EditChange::OffsetCurves {
            sketch,
            curves,
            distance,
            side,
            keep_distance,
        } => json!({
            "keep_distance":keep_distance, "kind":"offset_curves", "sketch":sketch,"curves":curves,
            "distance":{"value":distance,"unit":"mm"},"side":side,
        }),
        EditChange::RemoveCurve { sketch, curve } => json!({
            "kind":"remove_curve", "sketch":sketch, "curve":curve,
        }),
        EditChange::SetConstruction {
            sketch,
            curve,
            construction,
        } => json!({
            "kind":"set_construction", "sketch":sketch, "curve":curve, "construction":construction,
        }),
        EditChange::SetCurveGeometry {
            sketch,
            curve,
            geometry,
        } => {
            let mut geometry = serde_json::to_value(geometry).expect("fixture geometry");
            geometry_units(&mut geometry, "mm");
            json!({
                "kind":"set_curve_geometry", "sketch":sketch, "curve":curve, "geometry":geometry
            })
        }
        EditChange::AddConstraint { sketch, constraint } => {
            let mut rule = serde_json::to_value(&constraint.rule).expect("fixture rule");
            if let Some(pattern) = rule.get_mut("pattern") {
                if let Some(center) = pattern.get_mut("center") {
                    geometry_units(center, "mm");
                }
                for key in [
                    "count", "columns", "rows", "diameter", "x_step", "y_step", "step",
                ] {
                    if let Some(e) = pattern.get_mut(key) {
                        let value = e["value"].as_f64().expect("pattern value");
                        *e = if e["source"].as_str().expect("expression source")
                            != value.to_string()
                        {
                            json!({"expression": e["source"]})
                        } else if matches!(key, "count" | "columns" | "rows") {
                            json!(value)
                        } else {
                            json!({"value":value, "unit": if key=="step" {"rad"} else {"mm"}})
                        };
                    }
                }
            }
            let formula = matches!(
                constraint.rule,
                ferritecad_document::SketchConstraintRule::PointLineDistance { .. }
                    | ferritecad_document::SketchConstraintRule::RadiusDifference { .. }
            );
            for key in ["x", "y", "distance", "radius", "angle"] {
                if let Some(expression) = rule.get_mut(key) {
                    if formula {
                        *expression = json!({"expression":expression["source"]});
                        continue;
                    }
                    *expression = json!({
                        "value": expression["value"],
                        "unit": if key == "angle" {"rad"} else {"mm"}
                    });
                }
            }
            json!({
                "kind":"add_constraint", "sketch":sketch,
                "constraint":{"id":constraint.id,"rule":rule}
            })
        }
        EditChange::SetReference {
            sketch,
            constraint,
            reference,
        } => {
            json!({"kind":"set_reference","sketch":sketch,"constraint":constraint,"reference":reference})
        }
        EditChange::RemoveConstraint { sketch, constraint } => json!({
            "kind":"remove_constraint", "sketch":sketch, "constraint":constraint,
        }),
        EditChange::Assembly(edit) => assembly_edit_json(edit),
    }
}

fn assembly_edit_json(edit: &ferritecad_document::AssemblyEdit) -> Value {
    use ferritecad_document::AssemblyEdit;
    let mate_end = |end: &ferritecad_document::MateEnd| {
        json!({
            "instance": end.instance,
            "anchor": {
                "kind": end.anchor.kind_name(),
                "entity": references_json(&[end.anchor.entity()])[0],
            },
        })
    };
    let len = |v: f64| json!({"value": v, "unit": "mm"});
    let ang = |v: f64| json!({"value": v, "unit": "rad"});
    let len_lim =
        |l: ferritecad_document::MateLimits| json!({"min": len(l.min), "max": len(l.max)});
    let ang_lim =
        |l: ferritecad_document::MateLimits| json!({"min": ang(l.min), "max": ang(l.max)});
    match edit {
        AssemblyEdit::RenameAssembly { id, name } => {
            json!({"kind": "rename_assembly", "id": id, "name": name})
        }
        AssemblyEdit::RemoveAssembly { id } => {
            json!({"kind": "remove_assembly", "id": id})
        }
        AssemblyEdit::AddLocalComponent { id, name, body } => json!({
            "kind": "add_component",
            "id": id,
            "name": name,
            "source": {"kind": "local_body", "body": body},
        }),
        AssemblyEdit::AddStepComponent {
            id,
            name,
            import,
            definition_key,
        } => json!({
            "kind": "add_component",
            "id": id,
            "name": name,
            "source": {
                "kind": "step_definition",
                "import": import,
                "definition_key": definition_key,
            },
        }),
        AssemblyEdit::AddExternalComponent { id, name, part } => json!({
            "kind": "add_component",
            "id": id,
            "name": name,
            "source": {
                "kind": "external_part",
                "file": part.source_name,
                "body": part.body,
            },
        }),
        AssemblyEdit::UpdateExternalComponent { component, part } => json!({
            "kind": "update_component",
            "component": component,
            "file": part.source_name,
            "body": part.body,
        }),
        AssemblyEdit::RemoveComponent { component } => {
            json!({"kind": "remove_component", "component": component})
        }
        AssemblyEdit::AddInstance {
            id,
            component,
            name,
            placement,
            grounded,
            visible,
        } => json!({
            "kind": "add_instance",
            "id": id,
            "component": component,
            "name": name,
            "placement": placement.rows(),
            "grounded": grounded,
            "visible": visible,
        }),
        AssemblyEdit::MoveInstance {
            instance,
            placement,
            delta,
            grounded,
            visible,
            name,
        } => json!({
            "kind": "move_instance",
            "instance": instance,
            "placement": placement.map(|t| *t.rows()),
            "delta": delta.map(|t| *t.rows()),
            "grounded": grounded,
            "visible": visible,
            "name": name,
        }),
        AssemblyEdit::RemoveInstance { instance } => {
            json!({"kind": "remove_instance", "instance": instance})
        }
        AssemblyEdit::AddMate { mate } => json!({
            "kind": "add_mate",
            "mate": {
                "id": mate.id,
                "name": mate.name,
                "kind": mate.kind,
                "first": mate_end(&mate.first),
                "second": mate_end(&mate.second),
                "offset": len(mate.offset_mm),
                "slide_x": len(mate.slide_x_mm),
                "slide_y": len(mate.slide_y_mm),
                "angle": ang(mate.angle_rad),
                "flipped": mate.flipped,
                "linear_limits": mate.linear_limits.map(len_lim),
                "angular_limits": mate.angular_limits.map(ang_lim),
            }
        }),
        AssemblyEdit::UpdateMate {
            mate,
            name,
            kind,
            first,
            second,
            offset_mm,
            slide_x_mm,
            slide_y_mm,
            angle_rad,
            flipped,
            linear_limits,
            angular_limits,
        } => json!({
            "kind": "update_mate",
            "mate": mate,
            "name": name,
            "mate_kind": kind,
            "first": first.as_ref().map(mate_end),
            "second": second.as_ref().map(mate_end),
            "offset": offset_mm.map(len),
            "slide_x": slide_x_mm.map(len),
            "slide_y": slide_y_mm.map(len),
            "angle": angle_rad.map(ang),
            "flipped": flipped,
            "linear_limits": linear_limits.map(|opt| opt.map(len_lim)),
            "angular_limits": angular_limits.map(|opt| opt.map(ang_lim)),
        }),
        AssemblyEdit::RemoveMate { mate } => {
            json!({"kind": "remove_mate", "mate": mate})
        }
    }
}

fn curve_json(curve: &ferritecad_document::SketchCurve) -> Value {
    let mut geometry = serde_json::to_value(&curve.geometry).expect("fixture geometry");
    geometry_units(&mut geometry, "mm");
    json!({"id":curve.id, "construction":curve.construction, "geometry":geometry})
}

fn geometry_units(value: &mut Value, unit: &str) {
    match value {
        Value::Array(items) => {
            for item in items {
                geometry_units(item, unit);
            }
        }
        Value::Number(_) => *value = json!({"value":value, "unit":unit}),
        Value::Object(fields) => {
            for (key, value) in fields {
                geometry_units(
                    value,
                    if key.ends_with("angle") || key == "trim" {
                        "rad"
                    } else {
                        unit
                    },
                );
            }
        }
        _ => {}
    }
}

fn end_json(end: &ferritecad_document::EndCondition) -> Value {
    use ferritecad_document::EndCondition;
    match end {
        EndCondition::UpToFace {
            result,
            face,
            offset_mm,
        } => {
            return json!({
                "kind":"up_to_face", "result":result, "face":references_json(&[*face])[0],
                "offset":{"value":offset_mm.value(), "unit":"mm"},
            });
        }
        EndCondition::UpToVertex { result, vertex } => {
            return json!({
                "kind":"up_to_vertex", "result":result, "vertex":references_json(&[*vertex])[0],
            });
        }
        _ => {}
    }
    let mut value = serde_json::to_value(end).expect("end condition");
    if let Some(distance) = value.get_mut("distance") {
        *distance = json!({"value":distance["value"], "unit":"mm"});
    }
    value
}

fn feature_json(feature: &ferritecad_document::FeatureAddition) -> Value {
    use ferritecad_document::FeatureAddition as F;
    match feature {
        F::SplitBody { plane, side } => {
            json!({"kind":"split_body","plane":datum_input(*plane),"side":side})
        }
        F::MoveBody { motion } => json!({"kind":"move_body","motion":motion_json(motion)}),
        F::StepBody { import, occurrence } => {
            json!({"kind":"step_body","import":import,"occurrence":occurrence})
        }
        F::CopyBody { source, motion } => json!({"kind":"copy_body","source":source,
            "motion":motion_json(motion)}),
        F::Combine {
            tools,
            operation,
            keep_tools,
        } => json!({"kind":"combine","tools":tools,"operation":operation,"keep_tools":keep_tools}),
        F::KeepSolids { selection } => json!({"kind":"keep_solids",
            "selection":keep_json(selection)}),
        F::Extrude {
            profile,
            regions,
            end_condition,
            reversed,
            operation,
        } => json!({
            "kind":"extrude", "profile":profile, "regions":regions,
            "end_condition":end_json(end_condition),
            "reversed":reversed, "operation":operation,
        }),
        F::Pipe {
            section,
            path,
            operation,
        } => {
            json!({"kind":"pipe","section":section_json(section),"path":path_json(path),"operation":operation})
        }
        F::Sweep {
            profile,
            path,
            reversed,
            operation,
        } => {
            json!({"kind":"sweep","profile":profile,"path":path,"reversed":reversed,"operation":operation})
        }
        F::Helix {
            profile,
            axis,
            pitch,
            turns,
            left_handed,
            reversed,
            operation,
        } => json!({
            "kind":"helix","profile":profile,"axis":axis,"pitch":{"expression":pitch.source},
            "turns":{"expression":turns.source},"left_handed":left_handed,"reversed":reversed,
            "operation":operation,
        }),
        F::Loft {
            profiles,
            ruled,
            operation,
        } => json!({
            "kind":"loft", "profiles":profiles, "ruled":ruled, "operation":operation,
        }),
        F::Revolve {
            profile,
            regions,
            axis,
            extent,
            operation,
        } => json!({
            "kind":"revolve", "profile":profile, "regions":regions, "axis":axis,
            "extent":turn_json(extent), "operation":operation,
        }),
        F::Fillet {
            edges,
            radius_mm,
            variable,
        } => {
            let mut data = variable
                .as_ref()
                .map(variable_json)
                .unwrap_or_else(|| json!({}));
            data["kind"] = json!("fillet");
            data["edges"] = json!(references_json(edges));
            data["radius"] = json!({"value":radius_mm.value(),"unit":"mm"});
            data
        }
        F::Chamfer { edges, distance_mm } => {
            json!({"kind":"chamfer", "edges":references_json(edges),
            "distance":{"value":distance_mm.value(),"unit":"mm"}})
        }
        F::Rib {
            sketch,
            thickness,
            draft,
            side,
        } => {
            json!({"kind":"rib","sketch":sketch,"thickness":{"expression":thickness.source},"draft":{"expression":draft.source},"side":side})
        }
        F::Boss {
            sketch,
            diameter,
            bore,
            draft,
            fillet,
            extent,
            reversed,
        } => {
            json!({"kind":"boss","sketch":sketch,"diameter":{"expression":diameter.source},"bore":{"expression":bore.source},"draft":{"expression":draft.source},"fillet":{"expression":fillet.source},"extent":boss_extent(extent),"reversed":reversed})
        }
        F::ScrewHole {
            sketch,
            reversed,
            extent,
            screw,
            recess,
        } => hole_dimensions(
            json!({"kind":"screw_hole","sketch":sketch,"reversed":reversed,"extent":extent,"screw":screw,"recess":recess}),
        ),
        F::Hole {
            sketch,
            reversed,
            diameter,
            extent,
            head,
        } => hole_dimensions(json!({
          "kind":"hole","sketch":sketch,"reversed":reversed,"diameter":diameter,
            "extent":extent,"head":head
        })),
        F::Pattern { source, transform } => {
            use ferritecad_document::{PatternGeometry as G, PatternTransform as T};
            let (mut data, slots) = match *transform {
                T::Linear {
                    direction,
                    reversed,
                    ref count,
                    ref spacing_mm,
                    ..
                } => (
                    placement(G::Linear {
                        direction,
                        reversed,
                    }),
                    Some((count, "spacing", spacing_mm)),
                ),
                T::Circular {
                    axis,
                    reversed,
                    ref count,
                    ref angle,
                } => (
                    placement(G::Circular { axis, reversed }),
                    Some((count, "angle", angle)),
                ),
                T::AlongCurve(ref c) => (curve_json_input(c), None),
                T::Mirror { plane } => (placement(G::Mirror { plane }), None),
            };
            if let Some((count, key, value)) = slots {
                data["count"] = json!({"expression":count.source});
                data[key] = json!({"expression":value.source});
            }
            if let T::Linear {
                second: Some(second),
                ..
            } = transform
            {
                data["second"] = rows(second);
            }
            json!({"kind":"pattern","source":source,"transform":data})
        }
        F::DeleteFaces { faces } => json!({
            "kind":"delete_faces","faces":references_json(faces)
        }),
        F::Hook {
            faces,
            style,
            dimensions: d,
        } => json!({"kind":"hook","faces":references_json(faces),"style":style,"dimensions":{
            "x":{"expression":d.x.source},
            "y":{"expression":d.y.source},
            "direction":{"expression":d.direction.source},
            "length":{"expression":d.length.source},
            "thickness":{"expression":d.thickness.source},
            "width":{"expression":d.width.source},
            "reach":{"expression":d.reach.source},
            "entry":{"expression":d.entry.source},
            "release":{"expression":d.release.source},
            "clearance":{"expression":d.clearance.source},
            "count":{"expression":d.count.source},
            "pitch":{"expression":d.pitch.source}
        }}),
        F::Catch { faces, hook } => {
            json!({"kind":"catch","faces":references_json(faces),"hook":hook})
        }
        F::Grid {
            faces,
            cell,
            through,
            dimensions: d,
        } => {
            json!({"kind":"grid","faces":references_json(faces),"cell":cell,"through":through,"dimensions":{
                "size":{"expression":d.size.source},
                "wall":{"expression":d.wall.source},
                "margin":{"expression":d.margin.source},
                "depth":{"expression":d.depth.source}
            }})
        }
        F::Fingers {
            faces,
            dimensions: d,
        } => json!({"kind":"fingers","faces":references_json(faces),"dimensions":{
            "count":{"expression":d.count.source},
            "width":{"expression":d.width.source},
            "clearance":{"expression":d.clearance.source},
            "radius":{"expression":d.radius.source}
        }}),
        F::Sockets { faces, fingers } => {
            json!({"kind":"sockets","faces":references_json(faces),"fingers":fingers})
        }
        F::Lip {
            faces,
            dimensions: d,
        } => json!({
            "kind":"lip","faces":references_json(faces),"dimensions":{
                "height":{"expression":d.height.source}, "thickness":{"expression":d.thickness.source},
                "clearance":{"expression":d.clearance.source},"draft":{"expression":d.draft.source},
                "fillet":{"expression":d.fillet.source}
            }
        }),
        F::Groove { faces, lip } => {
            json!({"kind":"groove","faces":references_json(faces),"lip":lip})
        }
        F::Thread { faces, spec } => {
            json!({"kind":"thread","faces":references_json(faces),"spec":spec})
        }
        F::MoveFaces { faces, distance_mm } => json!({
            "kind":"move_faces","faces":references_json(faces),
            "distance":{"expression":distance_mm.source}
        }),
        F::Draft {
            faces,
            plane,
            reversed,
            angle,
        } => json!({
            "kind":"draft","faces":references_json(faces),"plane":plane,"reversed":reversed,
            "angle":{"expression":angle.source}
        }),
        F::Shell {
            direction,
            faces,
            thickness_mm,
        } => json!({"kind":"shell", "direction":direction,"faces":references_json(faces),
            "thickness":{"value":thickness_mm.value(),"unit":"mm"}}),
    }
}
fn turn_json(extent: &ferritecad_document::RevolveExtent) -> Value {
    match extent {
        ferritecad_document::RevolveExtent::ByAngle { angle } => {
            json!({"kind":"by_angle", "expression":angle.source})
        }
        ferritecad_document::RevolveExtent::FullTurn => json!({"kind":"full_turn"}),
        ferritecad_document::RevolveExtent::Partial { angle } => json!({"kind":"partial",
            "angle":{"value":angle.value(), "unit":"rad"}}),
        _ => unreachable!("fixture covers every current revolution extent"),
    }
}

pub fn references_json(edges: &[ferritecad_document::EntityReference]) -> Vec<Value> {
    edges
        .iter()
        .map(|edge| {
            let meaning = edge.meaning;
            json!({"id": edge.id, "producer":meaning.producer, "kind":meaning.kind,
            "digest":meaning.digest.to_string(), "selection":meaning.selection})
        })
        .collect()
}

fn variable_json(variable: &ferritecad_document::VariableFillet) -> Value {
    json!({
        "start": references_json(&[variable.start])[0],
        "end_radius": {"expression":variable.end_radius_mm.source},
    })
}

fn keep_json(selection: &ferritecad_document::KeepSelection) -> Value {
    match selection {
        ferritecad_document::KeepSelection::All => json!({"kind":"all"}),
        ferritecad_document::KeepSelection::ContainingFaces(faces) => {
            json!({"kind":"containing_faces", "faces":references_json(faces)})
        }
    }
}

fn hole_dimensions(mut data: Value) -> Value {
    if let Some(map) = data.as_object_mut() {
        if let Some(source) = map.get("source") {
            return json!({"expression":source});
        }
        for value in map.values_mut() {
            *value = hole_dimensions(value.take());
        }
    }
    data
}

fn rows(r: &ferritecad_document::PatternRows) -> Value {
    json!({"direction":r.direction, "reversed":r.reversed,
        "count":{"expression":r.count.source}, "spacing":{"expression":r.spacing_mm.source}})
}

fn placement(g: ferritecad_document::PatternGeometry) -> Value {
    use ferritecad_document::{PatternAxis as A, PatternDirection as D, PatternGeometry as G};
    let (mut data, key, r) = match g {
        G::Linear {
            direction,
            reversed,
        } => (
            json!({"kind":"linear","direction":direction,"reversed":reversed}),
            "direction",
            if let D::Edge { reference } = direction {
                Some(reference)
            } else {
                None
            },
        ),
        G::Circular { axis, reversed } => (
            json!({"kind":"circular","axis":axis,"reversed":reversed}),
            "axis",
            if let A::Edge { reference } = axis {
                Some(reference)
            } else {
                None
            },
        ),
        G::AlongCurve(c) => return curve_json_input(&c),
        G::Mirror { plane } => return json!({"kind":"mirror","plane":plane}),
    };
    if let Some(edge) = r {
        data[key]["reference"] = references_json(&[edge]).remove(0);
    }
    data
}

fn datum_input(input: ferritecad_document::DatumReference) -> serde_json::Value {
    if let ferritecad_document::DatumReference::Model { result, entity } = input {
        serde_json::json!({"kind":"model","result":result,"entity":references_json(&[entity])[0]})
    } else {
        serde_json::json!(input)
    }
}

fn datum_plane(plane: &ferritecad_document::DatumPlane) -> Value {
    use ferritecad_document::DatumPlane as D;
    match plane {
        D::Tangent {
            surface,
            base,
            angle,
        } => {
            json!({"kind":"tangent","surface":datum_input(*surface),"base":datum_input(*base),"angle":{"expression":angle.source}})
        }
        D::Angle { base, line, angle } => json!({"kind":"angle","base":datum_input(*base),
            "line":datum_input(*line),"angle":{"expression":angle.source}}),
        D::Points { points } => json!({"kind":"points","points":points.map(datum_input)}),
        D::Midplane { first, second } => json!({"kind":"midplane","first":datum_input(*first),
            "second":datum_input(*second)}),
        D::Normal { curve, end } => json!({"kind":"normal","curve":datum_input(*curve),"end":end}),

        D::Fixed { placement } => json!({"kind":"fixed", "placement":placement}),
        D::Offset { from, distance_mm } => json!({"kind":"offset", "from":from,
                    "distance":{"value":distance_mm.value(),"unit":"mm"}}),
        D::Face {
            result,
            face,
            offset_mm,
        } => json!({"kind":"face", "result":result,
                    "face":references_json(&[*face])[0],
                    "offset":{"value":offset_mm.value(),"unit":"mm"}}),
    }
}

fn motion_json(m: &ferritecad_document::Motion) -> Value {
    use ferritecad_document::Motion;
    match m {
        Motion::Scale { center, factors } => {
            let mut c = json!(center);
            if let ferritecad_document::ScaleCenter::Point { point } = center {
                c["point"] = datum_input(*point);
            }
            json!({"kind":"scale","center":c,"factors":factors.each_ref().map(|k|json!({"expression":k.source}))})
        }
        Motion::Translate { x, y, z } => json!({"kind":"translate","x":{"expression":x.source},
            "y":{"expression":y.source},"z":{"expression":z.source}}),
        Motion::Rotate { axis, angle } => json!({"kind":"rotate","axis":datum_input(*axis),
            "angle":{"expression":angle.source}}),
        Motion::Align { from, to } => json!({"kind":"align","from":datum_input(*from),
            "to":datum_input(*to)}),
    }
}

fn boss_extent(extent: &ferritecad_document::BossExtent) -> Value {
    use ferritecad_document::BossExtent;
    match extent {
        BossExtent::Height { height } => {
            json!({"kind":"height","height":{"expression":height.source}})
        }
        BossExtent::UpToFace { result, face } => {
            json!({"kind":"up_to_face","result":result,"face":references_json(&[*face])[0]})
        }
    }
}

fn section_json(s: &ferritecad_document::PipeSection) -> Value {
    use ferritecad_document::PipeSection::*;
    match s {
        Sketch { profile } => json!({"kind":"sketch","profile":profile}),
        Round {
            diameter,
            thickness,
        } => json!({"kind":"round","diameter":pipe_mm(diameter),"thickness":pipe_mm(thickness)}),
    }
}
fn pipe_mm(e: &ferritecad_document::Expression) -> Value {
    if e.source.parse::<f64>().is_ok() {
        json!({"value":e.value(),"unit":"mm"})
    } else {
        json!({"expression":e.source})
    }
}
fn path_json(path: &ferritecad_document::SpacePath) -> Value {
    use ferritecad_document::SpacePath::*;
    match path {
        Edges { seed, reversed } => {
            json!({"kind":"edges","seed":datum_input(*seed),"reversed":reversed})
        }
        Points {
            points,
            radius,
            closed,
        } => json!({
            "kind": "points", "closed": closed, "radius": pipe_mm(radius),
            "points": points.iter().map(|p| json!({
                "id": p.id, "xyz": p.xyz.each_ref().map(pipe_mm),
                "anchor": p.anchor.map(datum_input), "radius": p.radius.as_ref().map(pipe_mm),
            })).collect::<Vec<_>>()
        }),
    }
}
fn datum_axis(a: &ferritecad_document::DatumAxis) -> Value {
    use ferritecad_document::DatumAxis as A;
    let mut v = json!(a);
    match *a {
        A::Points { first, second } | A::Planes { first, second } => {
            v["first"] = datum_input(first);
            v["second"] = datum_input(second);
        }
        A::Cylinder { face } => v["face"] = datum_input(face),
        A::Normal { point, plane } => {
            v["point"] = datum_input(point);
            v["plane"] = datum_input(plane);
        }
    }
    v
}
fn datum_point(p: &ferritecad_document::DatumPoint) -> Value {
    use ferritecad_document::DatumPoint as D;
    match p {
        D::Coordinates { xyz } => {
            json!({"kind":"coordinates","xyz":xyz.each_ref().map(|n|json!({"expression":n.source}))})
        }
        D::Vertex { vertex } => json!({"kind":"vertex","vertex":datum_input(*vertex)}),
        D::Center { circle } => json!({"kind":"center","circle":datum_input(*circle)}),
        D::Intersection { axis, plane } => {
            json!({"kind":"intersection","axis":datum_input(*axis),"plane":datum_input(*plane)})
        }
    }
}
fn curve_json_input(c: &ferritecad_document::CurvePattern) -> Value {
    let expr = |v: &ferritecad_document::Expression| json!({"expression":v.source});
    json!({"kind":"along_curve","path":datum_input(c.path),"tangent":c.tangent,"reversed":c.reversed,
    "count":c.count.as_ref().map(expr),"spacing":c.spacing_mm.as_ref().map(expr),"offset":expr(&c.offset_mm),"skipped":c.skipped})
}
