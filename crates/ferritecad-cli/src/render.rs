// SPDX-License-Identifier: MIT
//! Human-readable output for the inspection commands.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use ferritecad_document::{
    Access, Dependency, Document, ObjectPayload, ObjectRecord, ValidationReport,
};
use ferritecad_types::{ObjectId, Result};

pub(crate) fn measurement_curves(
    s: &ferritecad_document::Sketch,
    id: ObjectId,
    built: Option<&ferritecad_eval::RebuildResult>,
) -> Option<Vec<ferritecad_document::SketchCurve>> {
    if !s.constraints.iter().any(|c| c.rule.is_reference()) {
        return None;
    }
    if let Some(view) = built.and_then(|b| b.sketch_presentation(id)) {
        return Some(
            view.curves()
                .iter()
                .map(|c| ferritecad_document::SketchCurve {
                    id: c.id(),
                    construction: c.is_construction(),
                    projection: None,
                    geometry: c.geometry().clone(),
                })
                .collect(),
        );
    }
    if s.has_projections() {
        return None;
    }
    Some(
        ferritecad_eval::solve_sketch(s, id)
            .ok()?
            .map_or_else(|| s.curves.clone(), |(s, _)| s.curves),
    )
}

pub fn inspect(document: &Document) -> Result<()> {
    let meta = document.meta();

    println!("document {}", document.path().display());
    println!("  id                 {}", meta.document_id);
    println!("  content version    {}", document.content_version()?);
    println!("  generator          {}", meta.generator);
    println!("  created            {}", meta.created_at);
    println!("  modified           {}", meta.modified_at);
    println!(
        "  display units      {} / {}",
        meta.display_length_unit, meta.display_angle_unit
    );
    match document.access() {
        Access::ReadWrite => println!("  access             read-write"),
        Access::ReadOnly { reason } => println!("  access             read-only, {reason}"),
        other => println!("  access             {other:?}"),
    }

    let cache = document.cache_path();
    println!(
        "  cache sidecar      {} ({})",
        cache.display(),
        if cache.exists() { "present" } else { "absent" }
    );

    let objects = document.objects()?;
    let consumed = ferritecad_document::consumed_bodies(&objects);
    println!("\nobjects ({})", objects.len());
    for object in &objects {
        println!(
            "  {} {:<16} {}",
            object.id,
            object.payload.type_name(),
            object.name.as_deref().unwrap_or("-")
        );
        if let ObjectPayload::Sketch(s) = &object.payload {
            for curve in &s.curves {
                if let ferritecad_document::SketchGeometry::Text { at, text } = &curve.geometry {
                    let units = ferritecad_document::SketchUnits::from(meta);
                    println!(
                        "      text {} {:?} · {} · height {} · angle {} · anchor ({}, {}) · {:?} · spacing {}",
                        curve.id,
                        text.string(),
                        text.font().name,
                        units.length(text.height.value()),
                        units.angle(text.angle.value()),
                        units.length(at.x),
                        units.length(at.y),
                        text.align,
                        units.length(text.spacing_mm)
                    );
                }
                if let Some(p) = &curve.projection {
                    let m = p.entity.meaning;
                    println!(
                        "      curve {} projects {} {} from result {} (producer {})",
                        curve.id,
                        m.kind.as_str(),
                        m.digest,
                        p.result,
                        m.producer
                    );
                }
            }
        }
        if consumed.contains(&object.id) {
            println!("      consumed by Combine");
        }
        if let Some(detail) = describe(&object.payload, meta, &objects) {
            println!("      {detail}");
        }
    }

    let deps = document.dependencies()?;
    println!("\ndependencies ({})", deps.len());
    for dep in &deps {
        println!(
            "  {} -> {} [{}]",
            dep.dependent,
            dep.dependency,
            dep.role.as_str()
        );
    }

    if let Some(assembly) = document.assembly()? {
        print_assembly(document, &assembly);
    }

    print!("\n{}", crate::topology::inspect_names(document));

    println!("\nevaluation order");
    let names = name_index(&objects);
    for (position, id) in document.evaluation_order()?.iter().enumerate() {
        println!("  {:>3}. {} {}", position + 1, id, label(&names, *id));
    }

    Ok(())
}

fn print_assembly(document: &Document, assembly: &ferritecad_document::Assembly) {
    use ferritecad_document::ComponentSource;
    println!("\nassembly {} ({})", assembly.name, assembly.id);
    println!("  components ({})", assembly.components.len());
    for comp in &assembly.components {
        match &comp.source {
            ComponentSource::LocalBody { body } => {
                println!("    {} {} [local_body body={body}]", comp.id, comp.name);
            }
            ComponentSource::StepDefinition {
                import,
                definition_key,
                ..
            } => {
                println!(
                    "    {} {} [step_definition import={import} key={definition_key}]",
                    comp.id, comp.name
                );
            }
            ComponentSource::ExternalPart {
                source_hash,
                source_name,
                body,
                ..
            } => {
                let status = document.external_source_status(source_name.as_deref(), *source_hash);
                println!(
                    "    {} {} [external_part file={} body={body} status={} hash={source_hash}]",
                    comp.id,
                    comp.name,
                    source_name.as_deref().unwrap_or("-"),
                    status.as_str(),
                );
            }
        }
    }
    let tree = assembly.analyze_tree().ok();
    let comp_names: BTreeMap<ObjectId, &str> = assembly
        .components
        .iter()
        .map(|c| (c.id, c.name.as_str()))
        .collect();
    let inst_names: BTreeMap<ferritecad_types::OccurrenceId, &str> = assembly
        .instances
        .iter()
        .map(|i| (i.id, i.name.as_str()))
        .collect();
    let mate_names: BTreeMap<ObjectId, &str> = assembly
        .mates
        .iter()
        .map(|m| (m.id, m.name.as_str()))
        .collect();
    println!("  instances ({})", assembly.instances.len());
    for inst in &assembly.instances {
        let comp = comp_names.get(&inst.component).copied().unwrap_or("?");
        let node = tree.as_ref().and_then(|t| t.node(inst.id));
        let indent = "  ".repeat(node.map_or(0, |n| n.depth));
        let dof = node.map_or(6, |n| n.structural_dof);
        let relation = match node.and_then(|n| n.parent.zip(n.parent_mate)) {
            Some((p, m)) => format!(
                "parent={} via={}",
                inst_names.get(&p).copied().unwrap_or("?"),
                mate_names.get(&m).copied().unwrap_or("?")
            ),
            None if inst.grounded => "grounded".to_owned(),
            None => "free".to_owned(),
        };
        let hidden = if inst.visible { "" } else { " hidden" };
        println!(
            "    {indent}{} {} ({comp}; {relation}; {dof} DOF{hidden})",
            inst.id, inst.name
        );
    }
    println!("  mates ({})", assembly.mates.len());
    for mate in &assembly.mates {
        let a = inst_names.get(&mate.first.instance).copied().unwrap_or("?");
        let b = inst_names
            .get(&mate.second.instance)
            .copied()
            .unwrap_or("?");
        let mut extras = Vec::new();
        if mate.offset_mm != 0.0 {
            extras.push(format!("offset={} mm", mate.offset_mm));
        }
        if mate.slide_x_mm != 0.0 || mate.slide_y_mm != 0.0 {
            extras.push(format!(
                "slide=({}, {}) mm",
                mate.slide_x_mm, mate.slide_y_mm
            ));
        }
        if mate.angle_rad != 0.0 {
            extras.push(format!(
                "angle={} deg",
                ferritecad_types::display_degrees(mate.angle_rad)
            ));
        }
        if mate.flipped {
            extras.push("flipped".to_owned());
        }
        if let Some(lim) = mate.linear_limits {
            extras.push(format!("linear=[{}..{}] mm", lim.min, lim.max));
        }
        if let Some(lim) = mate.angular_limits {
            extras.push(format!(
                "angular=[{}..{}] deg",
                ferritecad_types::display_degrees(lim.min),
                ferritecad_types::display_degrees(lim.max)
            ));
        }
        let suffix = if extras.is_empty() {
            String::new()
        } else {
            format!(" ({})", extras.join(", "))
        };
        println!(
            "    {} {} [{}] {a}:{} – {b}:{}{suffix}",
            mate.id,
            mate.name,
            mate.kind.label(),
            mate.first.anchor.kind_name(),
            mate.second.anchor.kind_name(),
        );
    }
}

pub fn graph_text(document: &Document) -> Result<()> {
    let objects = document.objects()?;
    let names = name_index(&objects);
    let deps = document.dependencies()?;
    let order = document.evaluation_order()?;

    // Group rows already read. Push order is the `needs` order, so two roles
    // of one pair stay two lines and nothing is sorted again here.
    let mut needs_by_dependent: HashMap<_, Vec<&Dependency>> = HashMap::new();
    for dep in &deps {
        needs_by_dependent
            .entry(dep.dependent)
            .or_default()
            .push(dep);
    }

    for id in order {
        println!("{} {}", id, label(&names, id));
        if let Some(needs) = needs_by_dependent.get(&id) {
            for dep in needs {
                println!(
                    "    needs {} {} [{}]",
                    dep.dependency,
                    label(&names, dep.dependency),
                    dep.role.as_str()
                );
            }
        }
    }
    Ok(())
}

pub fn graph_dot(document: &Document) -> Result<()> {
    let objects = document.objects()?;
    let names = name_index(&objects);

    println!("digraph features {{");
    println!("  rankdir=LR;");
    println!("  node [shape=box, fontname=\"sans-serif\"];");

    for object in &objects {
        println!(
            "  \"{}\" [label=\"{}\\n{}\"];",
            object.id,
            escape(object.name.as_deref().unwrap_or("-")),
            escape(object.payload.type_name())
        );
    }

    // Edges point from dependency to dependent, so the drawing reads in the
    // direction the model is evaluated.
    for dep in document.dependencies()? {
        println!(
            "  \"{}\" -> \"{}\" [label=\"{}\"];",
            dep.dependency,
            dep.dependent,
            escape(dep.role.as_str())
        );
    }

    println!("}}");
    let _ = names;
    Ok(())
}

pub fn validation(path: &Path, report: &ValidationReport) {
    for diagnostic in &report.diagnostics {
        let location = diagnostic
            .object
            .map(|id| format!(" [{id}]"))
            .unwrap_or_default();
        println!(
            "{}: {}{}: {}",
            diagnostic.severity.as_str(),
            diagnostic.code,
            location,
            diagnostic.message
        );
    }

    let errors = report.errors().count();
    let warnings = report.warnings().count();

    if report.is_ok() {
        println!(
            "{} is valid ({} warning{})",
            path.display(),
            warnings,
            if warnings == 1 { "" } else { "s" }
        );
    } else {
        println!(
            "{} has {} error{} and {} warning{}",
            path.display(),
            errors,
            if errors == 1 { "" } else { "s" },
            warnings,
            if warnings == 1 { "" } else { "s" }
        );
    }
}

pub(super) fn pattern_measure(
    p: &ferritecad_document::Pattern,
    meta: &ferritecad_document::DocumentMeta,
) -> Option<(&'static str, f64, &'static str)> {
    use ferritecad_document::PatternTransform as T;
    let (label, value, unit) = match &p.transform {
        T::Linear { spacing_mm, .. } => ("spacing", spacing_mm, meta.display_length_unit),
        T::Circular { angle, .. } => ("angle", angle, meta.display_angle_unit),
        T::AlongCurve(c) => ("spacing", c.spacing_mm.as_ref()?, meta.display_length_unit),
        T::Mirror { .. } => return None,
    };
    Some((
        label,
        crate::json::display_value(value.value(), unit),
        unit.symbol(),
    ))
}

pub(super) fn pattern_detail(
    p: &ferritecad_document::Pattern,
    meta: &ferritecad_document::DocumentMeta,
) -> String {
    if let ferritecad_document::PatternTransform::AlongCurve(c) = &p.transform
        && c.count.is_none()
    {
        return "spacing to end".to_owned();
    }
    let mut words = format!("{} instances", p.count());
    if let Some((label, value, unit)) = pattern_measure(p, meta) {
        words.push_str(&format!(", {label} {value} {unit}"));
    }
    if let Some(rows) = p.rows() {
        let unit = meta.display_length_unit;
        words.push_str(&format!(
            ", {} rows at {} {}",
            rows.count.value(),
            crate::json::display_value(rows.spacing_mm.value(), unit),
            unit.symbol()
        ));
    }
    words
}

fn describe(
    payload: &ObjectPayload,
    meta: &ferritecad_document::DocumentMeta,
    objects: &[ObjectRecord],
) -> Option<String> {
    let unit = meta.display_length_unit;
    Some(match payload {
        ObjectPayload::Parameter(p) => format!(
            "{} = {} ({}, {})",
            p.name,
            p.expression.source,
            p.expression.value(),
            p.dimension
        ),
        ObjectPayload::Sketch(s) => format!("on plane {}, {} curves", s.plane, s.curves.len()),
        ObjectPayload::Extrude(e) => format!(
            "profile {}, {}, {}{}",
            e.profile,
            e.end_condition,
            match e.operation {
                ferritecad_document::SolidOperation::NewBody => "NewBody",
                ferritecad_document::SolidOperation::Add => "Add",
                ferritecad_document::SolidOperation::Cut => "Cut",
                ferritecad_document::SolidOperation::Intersect => "Intersect",
                _ => "unsupported operation",
            },
            if e.reversed { ", reversed" } else { "" }
        ),
        ObjectPayload::Revolve(r) => format!(
            "profile {}, {}, {:?}",
            r.profile,
            match &r.extent {
                extent if extent.is_full_turn() => "full turn".to_owned(),
                ferritecad_document::RevolveExtent::Partial { angle }
                | ferritecad_document::RevolveExtent::ByAngle { angle } =>
                    format!("{}°", ferritecad_types::display_degrees(angle.value())),
                other => format!("{other:?}"),
            },
            r.operation
        ),
        ObjectPayload::Combine(c) => combine_detail(c),
        ObjectPayload::Pipe(p) => pipe_detail(p),
        ObjectPayload::Sweep(s) => sweep_detail(s),
        ObjectPayload::Helix(h) => helix_detail(h, meta),
        ObjectPayload::Loft(loft) => loft_detail(loft),
        ObjectPayload::Hook(h) => hook_detail(h, objects),
        ObjectPayload::Catch(c) => format!("matching hook {}", c.hook),
        ObjectPayload::Grid(g) => grid_detail(g),
        ObjectPayload::Fingers(h) => fingers_detail(h),
        ObjectPayload::Sockets(c) => format!("matching fingers {}", c.fingers),
        ObjectPayload::Lip(l) => lip_detail(l, meta),
        ObjectPayload::Groove(g) => format!("matching lip {}", g.lip),
        ObjectPayload::Thread(t) => t.spec.to_string(),
        ObjectPayload::DeleteFaces(d) => face_count(d.faces.len()),
        ObjectPayload::MoveFaces(d) => motion_detail(d, meta),
        ObjectPayload::Draft(d) => draft_detail(d, meta),
        ObjectPayload::Rib(h) => rib_detail(h, meta),
        ObjectPayload::Boss(h) => boss_detail(h, meta),
        ObjectPayload::Hole(h) => hole_detail(h, objects, meta),
        ObjectPayload::Pattern(p) => {
            use ferritecad_document::PatternTransform as T;
            let kind = match p.transform {
                T::Linear { .. } => "linear",
                T::Circular { .. } => "circular",
                T::AlongCurve(_) => "along curve",
                T::Mirror { .. } => "mirror",
            };
            format!(
                "{kind}, {}, previous {}",
                pattern_detail(p, meta),
                p.previous
            )
        }
        ObjectPayload::Shell(shell) => {
            let openings = shell
                .faces
                .iter()
                .map(|reference| {
                    format!(
                        "{}: producer={} face={} selection={}",
                        reference.id,
                        reference.meaning.producer,
                        reference.meaning.digest,
                        match reference.meaning.selection {
                            ferritecad_document::Selection::One => "one",
                            ferritecad_document::Selection::AllDescendants => "all_descendants",
                        },
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "previous {}, {} wall thickness {} {}, opening faces [{}]",
                shell.previous,
                shell.direction.as_str(),
                crate::json::display_value(shell.thickness_mm.value(), unit),
                unit.symbol(),
                openings
            )
        }
        ObjectPayload::StepBody(s) => {
            format!("STEP import {}, occurrence {}", s.import, s.occurrence)
        }
        ObjectPayload::SplitBody(s) => crate::json::split_label(s.side).into(),
        ObjectPayload::MoveBody(m) => format!("move result of {}", m.previous),
        ObjectPayload::CopyBody(c) => format!("copy of {}", c.source.id()),
        ObjectPayload::KeepSolids(keep) => {
            format!("keep {}, previous {}", keep.selection, keep.previous)
        }
        ObjectPayload::Body(b) => {
            let mut detail = match (b.tip_feature, b.rollback) {
                (Some(tip), Some(marker)) => format!("tip feature {tip}, rollback {marker}"),
                (Some(tip), None) => format!("tip feature {tip}"),
                (None, _) => "empty".to_owned(),
            };
            if let Some(material) = &b.material {
                detail.push_str(", ");
                detail.push_str(&material.description(unit));
            }
            detail
        }
        ObjectPayload::ImportedStep(i) => format!(
            "scene: {} definitions, {} placements, {} byte(s) of source ({}), read by {}{}",
            i.scene.definition_count(),
            i.scene.instance_count(),
            i.source_byte_len,
            i.source_name.as_deref().unwrap_or("origin not recorded"),
            i.imported_by,
            // Counted, not repeated: `inspect` describes a document's shape,
            // and what a reading reported belongs with that reading.
            match i.diagnostics_at_import.len() {
                0 => String::new(),
                one => format!(", which reported {one} thing(s) at the time"),
            }
        ),
        _ => return None,
    })
}

fn name_index(objects: &[ObjectRecord]) -> BTreeMap<ObjectId, String> {
    objects
        .iter()
        .map(|o| {
            (
                o.id,
                o.name
                    .clone()
                    .unwrap_or_else(|| o.payload.type_name().to_owned()),
            )
        })
        .collect()
}

fn label(names: &BTreeMap<ObjectId, String>, id: ObjectId) -> &str {
    names.get(&id).map(String::as_str).unwrap_or("?")
}

fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

pub(super) fn hole_count(objects: &[ObjectRecord], sketch: ObjectId) -> usize {
    match objects.iter().find(|o| o.id == sketch).map(|o| &o.payload) {
        Some(ObjectPayload::Sketch(s)) => s.hole_points().count(),
        _ => 0,
    }
}

fn sweep_operation(operation: ferritecad_document::SolidOperation) -> &'static str {
    use ferritecad_document::SolidOperation as Op;
    match operation {
        Op::NewBody => "NewBody",
        Op::Add => "Add",
        Op::Cut => "Cut",
        Op::Intersect => "Intersect",
        _ => "unsupported operation",
    }
}

pub(super) fn combine_detail(c: &ferritecad_document::Combine) -> String {
    format!(
        "{} with {} ({})",
        sweep_operation(c.operation),
        c.tools
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", "),
        if c.keep_tools {
            "keep tools"
        } else {
            "consume tools"
        }
    )
}
pub(super) fn pipe_detail(p: &ferritecad_document::Pipe) -> String {
    use ferritecad_document::{PipeSection, SpacePath};
    let section = match &p.section {
        PipeSection::Round {
            diameter,
            thickness,
        } => format!(
            "diameter {} mm, wall {} mm",
            diameter.value(),
            thickness.value()
        ),
        PipeSection::Sketch { profile } => format!("Sweep profile {profile}"),
    };
    let path = match &p.path {
        SpacePath::Points { points, closed, .. } => format!(
            "{} points{}",
            points.len(),
            if *closed { ", closed" } else { "" }
        ),
        SpacePath::Edges { .. } => "tangent chain".into(),
    };
    format!("{section}, {path}")
}

pub(super) fn sweep_detail(s: &ferritecad_document::Sweep) -> String {
    format!(
        "{} on profile {} along path {} ({})",
        sweep_operation(s.operation),
        s.profile,
        s.path,
        if s.reversed { "reversed" } else { "forward" }
    )
}

pub(super) fn helix_detail(
    h: &ferritecad_document::Helix,
    meta: &ferritecad_document::DocumentMeta,
) -> String {
    let unit = meta.display_length_unit;
    let hand = if h.left_handed {
        "left-handed"
    } else {
        "right-handed"
    };
    let travel = if h.reversed { "against" } else { "along" };
    let pitch = crate::json::display_value(h.pitch.value(), unit);
    let turns = h.turns.value();
    let suffix = if turns == 1.0 { "" } else { "s" };
    format!(
        "{} on profile {}, {turns} turn{suffix}, pitch {pitch} {}, {hand}, {travel} {}",
        sweep_operation(h.operation),
        h.profile,
        unit.symbol(),
        h.axis
    )
}

pub(super) fn loft_detail(loft: &ferritecad_document::Loft) -> String {
    let operation = sweep_operation(loft.operation);
    let profiles = loft
        .profiles
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let mode = if loft.ruled { "ruled" } else { "smooth" };
    let previous = loft
        .previous
        .map(|id| format!(", previous {id}"))
        .unwrap_or_default();
    format!("{mode}, {operation}, profiles {profiles}{previous}")
}

pub(super) fn face_count(count: usize) -> String {
    let suffix = if count == 1 { "" } else { "s" };
    format!("{count} face reference{suffix}")
}

pub(super) fn motion_detail(
    m: &ferritecad_document::MoveFaces,
    meta: &ferritecad_document::DocumentMeta,
) -> String {
    let unit = meta.display_length_unit;
    format!(
        "{}, offset {} {} ({})",
        face_count(m.faces.len()),
        crate::json::display_value(m.distance_mm.value(), unit),
        unit.symbol(),
        m.distance_mm.source
    )
}

pub(super) fn draft_detail(
    d: &ferritecad_document::Draft,
    meta: &ferritecad_document::DocumentMeta,
) -> String {
    let unit = meta.display_angle_unit;
    let n = d.faces.len();
    let suffix = if n == 1 { "" } else { "s" };
    let direction = if d.reversed { "against" } else { "along" };
    format!(
        "{n} face reference{suffix}, neutral plane {}, {} {} ({}), {direction} normal",
        d.plane,
        crate::json::display_value(d.angle.value(), unit),
        unit.symbol(),
        d.angle.source
    )
}

pub(super) fn hole_detail(
    h: &ferritecad_document::Hole,
    objects: &[ObjectRecord],
    meta: &ferritecad_document::DocumentMeta,
) -> String {
    use ferritecad_document::{Expression, HoleExtent, HoleHead, HoleTip};
    let length = meta.display_length_unit;
    let measure = |e: &Expression, u: ferritecad_types::Unit| {
        format!(
            "{} {} ({})",
            crate::json::display_value(e.value(), u),
            u.symbol(),
            e.source
        )
    };
    let count = hole_count(objects, h.sketch);
    let extent = match &h.extent {
        HoleExtent::ThroughAll => "through all".to_owned(),
        HoleExtent::Blind { depth, tip } => {
            let end = match tip {
                HoleTip::Flat => "flat".to_owned(),
                HoleTip::Drill { angle } => {
                    format!("drill {}", measure(angle, meta.display_angle_unit))
                }
            };
            format!("blind {}, {end}", measure(depth, length))
        }
    };
    let head = match &h.head {
        HoleHead::Simple => "simple".to_owned(),
        HoleHead::Counterbore { diameter, depth } => format!(
            "counterbore {} deep {}",
            measure(diameter, length),
            measure(depth, length)
        ),
        HoleHead::Countersink { diameter, angle } => format!(
            "countersink {} at {}",
            measure(diameter, length),
            measure(angle, meta.display_angle_unit)
        ),
    };
    format!(
        "{}{count} hole{}, diameter {}, {extent}, {head}, sketch {}{}",
        h.screw.map(|s| format!("{s}, ")).unwrap_or_default(),
        if count == 1 { "" } else { "s" },
        measure(&h.diameter, length),
        h.sketch,
        if h.reversed { ", reversed" } else { "" }
    )
}

pub(super) fn rib_detail(
    h: &ferritecad_document::Rib,
    meta: &ferritecad_document::DocumentMeta,
) -> String {
    let units = ferritecad_document::SketchUnits::from(meta);
    format!(
        "sketch {}, thickness {}, {:?}, draft {}",
        h.sketch,
        units.length(h.thickness.value()),
        h.side,
        units.angle(h.draft.value())
    )
}

pub(super) fn lip_detail(
    l: &ferritecad_document::Lip,
    meta: &ferritecad_document::DocumentMeta,
) -> String {
    let units = ferritecad_document::SketchUnits::from(meta);
    let [h, w, gap, draft, radius] = l.dimensions.values();
    format!(
        "height {}, thickness {}, clearance {}, draft {}, top radius {}",
        units.length(h),
        units.length(w),
        units.length(gap),
        units.angle(draft),
        units.length(radius)
    )
}

pub(super) fn boss_detail(
    h: &ferritecad_document::Boss,
    meta: &ferritecad_document::DocumentMeta,
) -> String {
    let units = ferritecad_document::SketchUnits::from(meta);
    let extent = match &h.extent {
        ferritecad_document::BossExtent::Height { height } => {
            format!("height {}", units.length(height.value()))
        }
        ferritecad_document::BossExtent::UpToFace { result, .. } => {
            format!("up to face on {result}")
        }
    };
    format!(
        "sketch {}, outside {}, bore {}, {extent}, draft {}, root radius {}",
        h.sketch,
        units.length(h.diameter.value()),
        units.length(h.bore.value()),
        units.angle(h.draft.value()),
        units.length(h.fillet.value())
    )
}

pub(super) fn hook_detail(h: &ferritecad_document::Hook, objects: &[ObjectRecord]) -> String {
    format!(
        "{:?}, count {}, length {} mm, clearance {} mm – {}",
        h.style,
        h.dimensions.count.value(),
        h.dimensions.length.value(),
        h.dimensions.clearance.value(),
        h.dimensions.strain_note(h.material(objects))
    )
}

pub(super) fn grid_detail(g: &ferritecad_document::Grid) -> String {
    let [size, wall, margin, depth] = g.dimensions.values();
    let extent = if g.through {
        "through".into()
    } else {
        format!("{depth} mm deep")
    };
    format!(
        "{:?}, {size} mm opening, {wall} mm wall, {margin} mm margin, {extent}",
        g.cell
    )
}

pub(super) fn fingers_detail(h: &ferritecad_document::Fingers) -> String {
    let [n, w, c, r] = h.dimensions.values();
    format!("count {n}, width {w} mm, clearance {c} mm, cutter radius {r} mm")
}
