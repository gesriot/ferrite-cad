// SPDX-License-Identifier: MIT
//! Deterministic 3MF Core. Positions and translations are already millimetres.

mod shell;
mod zip;

use crate::{ExportGeometry, ExportMesh, ExportNode, ExportScene, ExportSource};
use ferritecad_types::{CadError, Result};
use std::fmt::Write as _;

#[derive(Debug)]
pub struct ThreeMf {
    pub bytes: Vec<u8>,
    pub meshes: usize,
    pub instances: usize,
    pub triangles: usize,
}

fn attribute(text: &str) -> Result<String> {
    let mut escaped = String::new();
    for c in text.chars() {
        match c {
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '&' => escaped.push_str("&amp;"),
            '"' => escaped.push_str("&quot;"),
            '\t' | '\r' | '\n' => write!(escaped, "&#{};", c as u32).expect("string"),
            '\0'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => {
                return Err(CadError::input(format!("Invalid XML character in {text}.")));
            }
            _ => escaped.push(c),
        }
    }
    Ok(escaped)
}

fn colour(rgb: [f64; 3]) -> String {
    let [r, g, b] = rgb.map(|linear| {
        let c = if linear <= 0.0031308 {
            12.92 * linear
        } else {
            1.055 * linear.powf(1. / 2.4) - 0.055
        };
        (255. * c).round() as u8
    });
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn placement(node: &ExportNode, id: usize, element: &str) -> String {
    // 3MF multiplies row vectors. Transpose the affine 3x4 matrix.
    let m = node.local_transform.rows();
    let mut text = format!("<{element} objectid=\"{id}\" transform=\"");
    for col in 0..4 {
        if col > 0 {
            text.push(' ');
        }
        write!(text, "{} {} {}", m[0][col], m[1][col], m[2][col]).expect("string");
    }
    text.push_str("\"/>\n");
    text
}

/// Write selected mesh definitions and every placement of each, retaining
/// just the assembly branches that lead to those definitions.
pub fn three_mf(scene: &ExportScene, selected: &[ExportSource]) -> Result<ThreeMf> {
    let mut xml = String::from(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<model unit="millimeter" xml:lang="en-US" xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:fcad="urn:ferritecad:print">
<resources>
"#,
    );
    let mut ids = vec![None; scene.definitions().len()];
    let mut next = 1;
    // Core requires all base materials before the first object.
    let mut objects = Vec::new();
    for def in scene
        .definitions()
        .iter()
        .filter(|d| selected.contains(&d.source))
    {
        let fallback = match &def.source {
            ExportSource::Body { object } => object.to_string(),
            ExportSource::Imported { definition_key, .. } => definition_key.clone(),
        };
        let name = def
            .display_name
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(&fallback);
        let mesh = match &def.geometry {
            ExportGeometry::Mesh(mesh) => mesh,
            ExportGeometry::Omitted(reason) => {
                return Err(CadError::input(format!(
                    "Cannot print {name} ({fallback}). Missing mesh. {}",
                    reason.finding.message
                )));
            }
            ExportGeometry::Structural => {
                return Err(CadError::input(format!("Choose a solid inside {name}.")));
            }
        };
        let material = next;
        next += 1;
        writeln!(xml, "<basematerials id=\"{material}\">").expect("string");
        for slot in mesh.materials() {
            writeln!(
                xml,
                "<base name=\"{}\" displaycolor=\"{}\"/>",
                attribute(&slot.name)?,
                colour(slot.base_colour_linear)
            )
            .expect("string");
        }
        xml.push_str("</basematerials>\n");
        objects.push((def.id, name.to_owned(), material, mesh));
    }
    let meshes = objects.len();
    if meshes == 0 || meshes != selected.len() {
        return Err(CadError::input(
            "Choose at least one available solid and select each only once.",
        ));
    }
    for (definition, name, material, mesh) in objects {
        let surface = shell::Surface::checked(mesh, &name)?;
        let id = next;
        next += 1;
        ids[definition.index()] = Some(id);
        writeln!(
            xml,
            "<object id=\"{id}\" type=\"model\" name=\"{}\" pid=\"{material}\" pindex=\"0\"><mesh><vertices>",
            attribute(&name)?
        ).expect("string");
        for [x, y, z] in surface.vertices {
            writeln!(xml, "<vertex x=\"{x}\" y=\"{y}\" z=\"{z}\"/>").expect("string");
        }
        xml.push_str("</vertices><triangles>\n");
        for ([a, b, c], &slot) in surface.faces.into_iter().zip(mesh.triangle_materials()) {
            write!(xml, "<triangle v1=\"{a}\" v2=\"{b}\" v3=\"{c}\"").expect("string");
            if slot != 0 {
                write!(xml, " pid=\"{material}\" p1=\"{slot}\"").expect("string");
            }
            xml.push_str("/>\n");
        }
        xml.push_str("</triangles></mesh></object>\n");
    }
    // Parents precede children in ExportScene. Write in reverse so every
    // component refers backwards, keeping siblings in their original order.
    let mut children = vec![Vec::new(); scene.nodes().len()];
    let mut items = Vec::new();
    let mut triangles = 0;
    let mut instances = 0;
    for node in scene.nodes().iter().rev() {
        let def = &scene.definitions()[node.definition.index()];
        let parts: &mut Vec<String> = &mut children[node.id.index()];
        let name = node
            .display_name
            .as_ref()
            .or(def.display_name.as_ref())
            .map_or("Assembly", String::as_str);
        let mut placement_id = ids[node.definition.index()];
        if let Some(id) = placement_id {
            instances += 1;
            triangles += def.geometry.mesh().expect("selected mesh").triangle_count();
            // Core has no component material attribute. Preserve a local
            // colour override as metadata without copying the mesh.
            if node.colour_override.is_some()
                || (node.display_name.is_some() && node.display_name != def.display_name)
            {
                parts.push(format!("<component objectid=\"{id}\"/>\n"));
            }
        }
        if !parts.is_empty() {
            writeln!(xml, "<object id=\"{next}\" name=\"{}\">", attribute(name)?).expect("string");
            if let Some(rgb) = node.colour_override {
                writeln!(
                    xml,
                    "<metadatagroup><metadata name=\"fcad:displaycolor\">{}</metadata></metadatagroup>",
                    colour(rgb)
                ).expect("string");
            }
            xml.push_str("<components>\n");
            for part in parts.drain(..).rev() {
                xml.push_str(&part);
            }
            xml.push_str("</components></object>\n");
            placement_id = Some(next);
            next += 1;
        }
        if let Some(id) = placement_id {
            if let Some(parent) = node.parent {
                children[parent.index()].push(placement(node, id, "component"));
            } else {
                items.push(placement(node, id, "item"));
            }
        }
    }
    if items.is_empty() {
        return Err(CadError::input("No printable placements."));
    }
    xml.push_str("</resources><build>\n");
    for item in items.iter().rev() {
        xml.push_str(item);
    }
    xml.push_str("</build></model>\n");
    Ok(ThreeMf {
        bytes: zip::package(xml.as_bytes())?,
        meshes,
        instances,
        triangles,
    })
}
