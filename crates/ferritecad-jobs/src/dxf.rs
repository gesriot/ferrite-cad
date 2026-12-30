// SPDX-License-Identifier: MIT
//! Cutting paths from a cold sketch or a single named planar face.
mod paths;
use crate::publish::{Existing, check_export_paths, publish_bytes};
use ferritecad_document::{Document, Point2 as P, SketchGeometry as G};
use ferritecad_eval::{RebuildResult, rebuild_cold};
use ferritecad_kernel::{GeometryKernel, OperationContext, SubShapeKind};
use ferritecad_types::{CadError, ContentHash, ObjectId, Point3, Result, Unit, Vec3};
use paths::Paths;
use std::path::{Path, PathBuf};

pub const DXF_EXPORT_SOURCE_IS_DESTINATION: &str =
    "the native document cannot also be the DXF output";
// Reserve half the tolerance for joining the chords and their endpoints.
const DEFLECTION_MM: f64 = 0.005;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DxfSource {
    Sketch(ObjectId),
    Face {
        feature: ObjectId,
        digest: ContentHash,
    },
}

#[derive(Debug)]
pub struct DxfExport {
    pub destination: PathBuf,
    pub unit: Unit,
    pub bytes: usize,
    pub paths: usize,
}

pub fn export_document_as_dxf<K: GeometryKernel>(
    source: &Path,
    destination: &Path,
    existing: Existing<'_>,
    selection: DxfSource,
    open_kernel: impl FnOnce() -> Result<K>,
    context: &OperationContext,
) -> Result<DxfExport> {
    context.check_cancelled()?;
    check_export_paths(
        source,
        destination,
        existing,
        DXF_EXPORT_SOURCE_IS_DESTINATION,
    )?;
    let doc = Document::open_read_only(source)?;
    let unit = doc.meta().display_length_unit;
    let mut kernel = open_kernel()?;
    let built = rebuild_cold(&doc, &mut kernel, context)?;
    let encoded = contour(&built, selection, &mut kernel, context)
        .and_then(|paths| paths.encode(unit, matches!(selection, DxfSource::Face { .. })));
    built.release_all(&mut kernel);
    let (bytes, paths) = encoded?;
    doc.close()?;
    publish_bytes(
        source,
        destination,
        existing,
        DXF_EXPORT_SOURCE_IS_DESTINATION,
        &bytes,
        context,
    )?;
    Ok(DxfExport {
        destination: destination.to_owned(),
        unit,
        bytes: bytes.len(),
        paths,
    })
}

fn contour(
    built: &RebuildResult,
    selection: DxfSource,
    kernel: &mut impl GeometryKernel,
    context: &OperationContext,
) -> Result<Paths> {
    let tol = context.tolerance();
    let mut paths = Paths::new(tol.linear());
    match selection {
        DxfSource::Sketch(id) => {
            let sketch = built
                .sketch_presentation(id)
                .ok_or_else(|| CadError::input("select a solved sketch to export"))?;
            for c in sketch.curves().iter().filter(|c| !c.is_construction()) {
                context.check_cancelled()?;
                match *c.geometry() {
                    G::Point { .. } => {}
                    G::Text { at, ref text } => {
                        let point = |p: ferritecad_kernel::PlanarPoint| P { x: p.x, y: p.y };
                        for edge in ferritecad_eval::text_segments(c.id(), text, at)? {
                            match edge.geometry {
                                ferritecad_kernel::SegmentGeometry::Line { start, end } => {
                                    paths.segment(point(start), point(end), 0.)?
                                }
                                ferritecad_kernel::SegmentGeometry::Spline(s) => {
                                    flatten(&mut paths, s.spans[0].map(point), 0)?
                                }
                                _ => {
                                    return Err(CadError::unsupported("Unsupported text outline."));
                                }
                            }
                        }
                    }
                    G::Line { start, end } => paths.segment(start, end, 0.)?,
                    ref g @ G::Ellipse { .. } => paths.ellipse(g.ellipse().expect("ellipse"))?,
                    G::Circle { center, radius } => paths.circle(center, radius),
                    G::Arc {
                        center,
                        radius,
                        start_angle,
                        end_angle,
                    } => {
                        let at = |t: f64| P {
                            x: center.x + radius * t.cos(),
                            y: center.y + radius * t.sin(),
                        };
                        paths.segment(at(start_angle), at(end_angle), end_angle - start_angle)?;
                    }
                    G::Bezier { .. } | G::Spline { .. } => {
                        let spline = c
                            .spline()
                            .ok_or_else(|| CadError::input("missing solved spline"))?;
                        for span in &spline.spans {
                            flatten(&mut paths, *span, 0)?;
                        }
                    }
                    _ => return Err(CadError::unsupported("unrecognized sketch curve for DXF")),
                }
            }
        }
        DxfSource::Face { feature, digest } => {
            let names = built
                .topology()
                .feature(feature)
                .ok_or_else(|| CadError::input("select a built feature for the face"))?;
            let name = names
                .bindings
                .keys()
                .find(|n| n.kind == SubShapeKind::Face && n.digest == digest)
                .ok_or_else(|| CadError::input("the selected face is missing from this feature"))?;
            let face = names.resolve(*name)?;
            let plane = kernel.support_plane(&[face], context)?.sketch_plane(tol)?;
            let local = |p: Point3| -> Result<P> {
                let o = plane.origin();
                let d = Vec3::new(p.x - o.x, p.y - o.y, p.z - o.z)?;
                P::new(d.dot(plane.x_axis()), d.dot(plane.y_axis()))
            };
            for (&edge, faces) in &names.topology.adjacent_faces {
                if edge.kind() != SubShapeKind::Edge || !faces.contains(&face) {
                    continue;
                }
                context.check_cancelled()?;
                let Ok(span) = kernel.analytic_edge(edge) else {
                    let points = kernel.edge_polyline(edge, DEFLECTION_MM)?;
                    for pair in points.windows(2) {
                        paths.segment(local(pair[0])?, local(pair[1])?, 0.)?;
                    }
                    continue;
                };
                if let Some(ellipse) = span.ellipse {
                    let p = local(kernel.vertex_point(span.ends[0])?)?;
                    paths.ellipse(ellipse.project(
                        plane,
                        ferritecad_kernel::PlanarPoint::new(p.x, p.y)?,
                        span.ends[0] == span.ends[1],
                        false,
                    )?)?;
                    continue;
                }
                if let Some(circle) = span.circle
                    && span.ends[0] == span.ends[1]
                {
                    paths.circle(local(circle.center)?, circle.radius);
                    continue;
                }
                let sweep = span
                    .circle
                    .map_or(0., |c| c.sweep.copysign(c.normal.dot(plane.normal())));
                let a = local(kernel.vertex_point(span.ends[0])?)?;
                let b = local(kernel.vertex_point(span.ends[1])?)?;
                paths.segment(a, b, sweep)?;
            }
        }
    }
    Ok(paths)
}

// A cubic stays in its control hull. Bound distance to the finite chord
// (including backtracking past either end), then subdivide with de Casteljau.
fn flatten(paths: &mut Paths, [a, b, c, d]: [P; 4], depth: u8) -> Result<()> {
    let (x, y) = (d.x - a.x, d.y - a.y);
    let chord = x.hypot(y);
    let close = |p: P| {
        let t = (((p.x - a.x) * x + (p.y - a.y) * y) / (chord * chord)).clamp(0., 1.);
        (p.x - a.x - t * x).hypot(p.y - a.y - t * y) <= DEFLECTION_MM
    };
    if chord > 0. && close(b) && close(c) {
        return paths.segment(a, d, 0.);
    }
    if depth >= 32 {
        return Err(CadError::input("cannot meet the DXF spline tolerance"));
    }
    let mid = |p: P, q: P| P {
        x: (p.x + q.x) / 2.,
        y: (p.y + q.y) / 2.,
    };
    let (u, v, w) = (mid(a, b), mid(b, c), mid(c, d));
    let (s, t) = (mid(u, v), mid(v, w));
    let m = mid(s, t);
    flatten(paths, [a, u, s, m], depth + 1)?;
    flatten(paths, [m, t, w, d], depth + 1)
}
