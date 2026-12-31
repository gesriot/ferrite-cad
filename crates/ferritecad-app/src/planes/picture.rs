// SPDX-License-Identifier: MIT
//! Overlay coordinates are local to the same viewport as the identity readback.
//! Fill is paint only. Only the rim and caption are targets, behind all model hits.
use super::*;
use crate::sketch_mode::{curve_distance, handles, projected, screen};
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};
use ferritecad_document::SketchCurve;
use ferritecad_viewport::{Camera, PixelRect};

type Bounds = ([f32; 3], [f32; 3]);
const INK: Color32 = Color32::from_rgb(28, 32, 39);
const ACTIVE: Color32 = Color32::from_rgb(255, 187, 65);
const BLUE: Color32 = Color32::from_rgb(81, 194, 248);

#[derive(Default, Debug)]
pub(super) struct Overlay {
    rims: Vec<(ObjectId, Vec<[f64; 2]>, Rect)>,
    strokes: Vec<(Ref, Vec<[f64; 2]>)>,
    scale: f32,
}

impl Overlay {
    #[cfg(test)]
    pub(super) fn corner(&self) -> Pos2 {
        let [x, y] = self.rims[0].1[0];
        pos2(x as f32, y as f32)
    }

    pub(super) fn plane_at(&self, at: Pos2, nav: &ModelNavigation) -> Option<ObjectId> {
        self.rims
            .iter()
            .rev()
            .find(|(id, line, label)| {
                nav.shown_planes.contains(id)
                    && (label.contains(at) || distance(line, at) <= 5. * self.scale)
            })
            .map(|r| r.0)
    }

    pub(super) fn sketch_at(&self, at: Pos2, kind: Kind) -> Option<Ref> {
        self.strokes
            .iter()
            .filter(|(r, _)| {
                matches!(
                    (kind, r),
                    (Kind::Vertex, Ref::Point { .. }) | (Kind::Edge, Ref::Curve { .. })
                )
            })
            .map(|(r, line)| (*r, distance(line, at)))
            .filter(|(_, d)| *d <= 7. * self.scale)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|p| p.0)
    }
}

fn distance(line: &[[f64; 2]], at: Pos2) -> f32 {
    curve_distance(line, [at.x.into(), at.y.into()]) as f32
}

struct Canvas<'a> {
    camera: &'a Camera,
    painter: Painter,
    origin: Pos2,
    scale: f32,
    bounds: Option<Bounds>,
}

impl Canvas<'_> {
    fn window(&self, [x, y]: [f64; 2]) -> Pos2 {
        self.origin + vec2(x as f32, y as f32) / self.scale
    }
    fn plane(
        &self,
        frame: SketchPlane,
        label: &str,
        active: bool,
    ) -> Option<(Vec<[f64; 2]>, Rect)> {
        let p = frame.origin();
        let x = frame.x_axis();
        let y = frame.y_axis();
        let n = frame.normal();
        let (center, half_x, half_y) = if let Some((lo, hi)) = self.bounds {
            let center: [f64; 3] =
                std::array::from_fn(|i| (f64::from(lo[i]) + f64::from(hi[i])) * 0.5);
            let extent = |axis: ferritecad_types::Vec3| {
                [axis.x, axis.y, axis.z]
                    .into_iter()
                    .enumerate()
                    .map(|(i, a)| a.abs() * (f64::from(hi[i]) - f64::from(lo[i])) * 0.5)
                    .sum::<f64>()
            };
            let (u, v) = (extent(x), extent(y));
            let margin = u.max(v) * 0.09;
            (center, u + margin, v + margin)
        } else {
            let radius =
                f64::from(self.camera.world_per_pixel() * self.camera.width() as f32) * 0.3;
            ([p.x, p.y, p.z], radius, radius)
        };
        // Project the part centre onto the infinite plane. Its stored origin
        // may be far outside the view, particularly for supports on faces.
        let d = (p.x - center[0]) * n.x + (p.y - center[1]) * n.y + (p.z - center[2]) * n.z;
        let point = |u: f64, v: f64, w: f64| {
            self.camera.project_point([
                center[0] + n.x * d + (x.x * u + y.x * v + n.x * w),
                center[1] + n.y * d + (x.y * u + y.y * v + n.y * w),
                center[2] + n.z * d + (x.z * u + y.z * v + n.z * w),
            ])
        };
        let a = point(-half_x, -half_y, 0.)?;
        let line = vec![
            a,
            point(half_x, -half_y, 0.)?,
            point(half_x, half_y, 0.)?,
            point(-half_x, half_y, 0.)?,
            a,
        ];
        let color = if active { ACTIVE } else { BLUE };
        let painter = &self.painter;
        let corners: Vec<_> = line[..4].iter().map(|&p| self.window(p)).collect();
        // Keep winding clockwise even when looking at the back.
        let mut polygon = corners.clone();
        if (polygon[1] - polygon[0])
            .rot90()
            .dot(polygon[2] - polygon[1])
            > 0.
        {
            polygon.reverse()
        }
        painter.add(Shape::convex_polygon(
            polygon,
            color.gamma_multiply(if active { 0.17 } else { 0.09 }),
            Stroke::new(if active { 2. } else { 1.3 }, color),
        ));
        let anchor = corners
            .iter()
            .copied()
            .filter(|p| painter.clip_rect().contains(*p))
            .min_by(|a, b| a.y.total_cmp(&b.y))
            .unwrap_or(corners[0]);
        let caption = painter.layout_no_wrap(label.into(), egui::FontId::proportional(13.), color);
        let clip = painter.clip_rect().shrink(4.);
        let at = anchor - vec2(caption.size().x * 0.5, caption.size().y + 6.);
        let label = Rect::from_min_size(
            at.min(clip.max - caption.size()).max(clip.min),
            caption.size(),
        );
        painter.rect_filled(label.expand(3.), 3., INK);
        painter.galley(label.min, caption, color);
        let local = |p: Pos2| ((p - self.origin) * self.scale).to_pos2();
        let rect = Rect::from_min_max(local(label.min), local(label.max));
        if let Some(mid) = point(0., 0., 0.) {
            let mid = self.window(mid);
            painter.circle_filled(mid, 3., color);
            for (tip, text, tint) in [
                (point(half_x * 0.55, 0., 0.), "X", color),
                (
                    point(0., 0., half_x.max(half_y) * 0.58),
                    "N",
                    Color32::WHITE,
                ),
            ] {
                if let Some(tip) = tip {
                    let dir = self.window(tip) - mid;
                    if dir.length() > 6. {
                        painter.arrow(mid, dir, Stroke::new(4., INK));
                        painter.circle_filled(mid + dir + dir.normalized() * 11., 8., INK);
                        painter.arrow(mid, dir, Stroke::new(2., tint));
                        painter.text(
                            mid + dir + dir.normalized() * 11.,
                            egui::Align2::CENTER_CENTER,
                            text,
                            egui::FontId::proportional(13.),
                            tint,
                        );
                    }
                }
            }
        }
        Some((line, rect))
    }
}

impl crate::sketch::Editor {
    pub(crate) fn paint_planes(
        &mut self,
        ctx: &egui::Context,
        camera: &Camera,
        region: PixelRect,
        bounds: Option<Bounds>,
        view: &crate::workspace::Scene<'_>,
        nav: &ModelNavigation,
    ) {
        self.planes.overlay.rims.clear();
        self.planes.overlay.strokes.clear();
        let Some(source) = view.edit_source else {
            return;
        };
        if region.is_empty()
            || (nav.shown_planes.is_empty()
                && !self.planes.active()
                && self.pipe.sketch_input().is_none()
                && self.placement.sketch_input().is_none())
        {
            return;
        }
        let scale = ctx.pixels_per_point();
        self.planes.overlay.scale = scale;
        let origin = pos2(region.x() as f32, region.y() as f32) / scale;
        let clip = Rect::from_min_size(
            origin,
            vec2(region.width() as f32, region.height() as f32) / scale,
        );
        let painter = ctx
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(clip);
        let canvas = Canvas {
            camera,
            origin,
            scale,
            painter,
            bounds,
        };
        let form = self.planes.form.as_deref();
        for &(id, frame) in &source.datum_planes {
            if !nav.shown_planes.contains(&id) || form.is_some_and(|f| f.object == id) {
                continue;
            }
            let active = !nav.picture
                && nav.selected.is_some_and(|r| r.0 == id)
                && !form.is_some_and(|f| f.history.blocked(id))
                && !self.placement.blocked_plane(id)
                && !self.split.blocked_plane(id);
            if let Some((line, label)) = canvas.plane(frame, source.object_name(id), active) {
                self.planes.overlay.rims.push((id, line, label));
            }
        }
        if let Some(f) = form
            && !self.preview.off
            && let Ok(plane) = f.definition()
            && let Some(Ok(frame)) = f.frame(&plane)
        {
            canvas.plane(*frame, &f.name, true);
        }
        let Some(drawings) = view.sketches else {
            return;
        };
        let (kind, history, selected) = if let Some(f) = form {
            (f.kind(), &f.history, f.inputs)
        } else if let Some(history) = self.pipe.sketch_input() {
            (Kind::Vertex, history, [None; 3])
        } else if let Some((history, axis)) = self.placement.sketch_input() {
            (Kind::Edge, history, [axis, None, None])
        } else {
            return;
        };
        if kind == Kind::Face {
            return;
        }
        for &sketch in &source.built_sketches {
            let Some(drawing) = drawings.presentation(source, sketch) else {
                continue;
            };
            let plane = drawing.plane();
            for c in drawing.curves() {
                if kind == Kind::Vertex {
                    let curve = SketchCurve {
                        id: c.id(),
                        geometry: c.geometry().clone(),
                        construction: c.is_construction(),
                        projection: None,
                    };
                    for (point, p) in handles(&curve) {
                        if let Some(at) = screen(camera, plane, p) {
                            self.planes
                                .overlay
                                .strokes
                                .push((Ref::Point { sketch, point }, vec![at]));
                        }
                    }
                } else if !matches!(
                    c.geometry(),
                    ferritecad_document::SketchGeometry::Point { .. }
                ) {
                    let line = if let Some(spline) = c.spline() {
                        spline
                            .polyline()
                            .into_iter()
                            .filter_map(|p| screen(camera, plane, p))
                            .collect()
                    } else {
                        projected(camera, plane, c.geometry())
                    };
                    self.planes.overlay.strokes.push((
                        Ref::Curve {
                            sketch,
                            curve: c.id(),
                        },
                        line,
                    ));
                }
            }
        }
        let hot = ctx
            .pointer_hover_pos()
            .filter(|p| clip.contains(*p))
            .and_then(|p| {
                self.planes
                    .overlay
                    .sketch_at(((p - origin) * scale).to_pos2(), kind)
            });
        for (r, line) in &self.planes.overlay.strokes {
            let (Ref::Curve { sketch, .. } | Ref::Point { sketch, .. }) = r else {
                continue;
            };
            if history.blocked(*sketch) {
                continue;
            }
            let selected = selected.contains(&Some(*r));
            let highlighted = hot == Some(*r);
            let color = if highlighted { ACTIVE } else { BLUE };
            if let [at] = line.as_slice() {
                canvas.painter.circle_filled(
                    canvas.window(*at),
                    if highlighted || selected { 5. } else { 2.5 },
                    color,
                );
            } else if highlighted || selected {
                canvas.painter.add(Shape::line(
                    line.iter().map(|&p| canvas.window(p)).collect(),
                    Stroke::new(2.5, color),
                ));
            }
        }
    }
}

/// Form rows can also point at a hidden datum or at just one sketch handle.
/// Use the accepted presentation, including the solved spline when present.
pub(crate) fn focus(
    ctx: &egui::Context,
    view: &crate::workspace::Scene<'_>,
    input: &mut crate::ViewportInput,
    region: PixelRect,
    snapshot: &ferritecad_viewport::RenderSnapshot,
    r: Ref,
    click: bool,
) -> Result<()> {
    let Some(source) = view.edit_source else {
        return Ok(());
    };
    let scale = ctx.pixels_per_point();
    let origin = pos2(region.x() as f32, region.y() as f32) / scale;
    let clip = Rect::from_min_size(
        origin,
        vec2(region.width() as f32, region.height() as f32) / scale,
    );
    let painter = ctx
        .layer_painter(egui::LayerId::background())
        .with_clip_rect(clip);
    let sketch = match r {
        Ref::Plane { object } => {
            if let Some((_, frame)) = source.datum_planes.iter().find(|(id, _)| *id == object) {
                let bounds = snapshot.bounds();
                if click {
                    let p = frame.origin();
                    let n = frame.normal();
                    let mut center = [p.x, p.y, p.z];
                    let mut radius = 5.;
                    if let Some((lo, hi)) = bounds {
                        let mid: [f64; 3] = std::array::from_fn(|i| f64::from(lo[i] + hi[i]) * 0.5);
                        let d = (p.x - mid[0]) * n.x + (p.y - mid[1]) * n.y + (p.z - mid[2]) * n.z;
                        center = [mid[0] + n.x * d, mid[1] + n.y * d, mid[2] + n.z * d];
                        radius = (0..3).map(|i| hi[i] - lo[i]).fold(0., f32::max) * 0.3;
                    }
                    input.frame((
                        center.map(|v| v as f32 - radius),
                        center.map(|v| v as f32 + radius),
                    ))?;
                }
                Canvas {
                    camera: input.camera(),
                    origin,
                    scale,
                    painter,
                    bounds,
                }
                .plane(*frame, source.object_name(object), true);
            }
            return Ok(());
        }
        Ref::Curve { sketch, .. } | Ref::Point { sketch, .. } => sketch,
        Ref::DatumPoint { .. } | Ref::Axis { .. } | Ref::Model { .. } => return Ok(()),
    };
    let Some(drawing) = view.sketches.and_then(|s| s.presentation(source, sketch)) else {
        return Ok(());
    };
    let plane = drawing.plane();
    for c in drawing.curves() {
        let points = match r {
            Ref::Point { point, .. } if point.curve == c.id() => handles(&SketchCurve {
                id: c.id(),
                geometry: c.geometry().clone(),
                construction: c.is_construction(),
                projection: None,
            })
            .into_iter()
            .filter_map(|(id, p)| (point == id).then_some(p))
            .collect(),
            Ref::Curve { curve, .. } if curve == c.id() => c
                .spline()
                .map_or_else(|| crate::sketch_mode::trace(c.geometry()), |s| s.polyline()),
            _ => continue,
        };
        if click && !points.is_empty() {
            let (o, x, y) = (plane.origin(), plane.x_axis(), plane.y_axis());
            let mut lo = [f32::INFINITY; 3];
            let mut hi = [f32::NEG_INFINITY; 3];
            for p in &points {
                let xyz = [
                    o.x + x.x * p.x + y.x * p.y,
                    o.y + x.y * p.x + y.y * p.y,
                    o.z + x.z * p.x + y.z * p.y,
                ];
                for i in 0..3 {
                    lo[i] = lo[i].min(xyz[i] as f32);
                    hi[i] = hi[i].max(xyz[i] as f32);
                }
            }
            input.frame((lo, hi))?;
        }
        let line: Vec<_> = points
            .into_iter()
            .filter_map(|p| screen(input.camera(), plane, p))
            .map(|[x, y]| origin + vec2(x as f32, y as f32) / scale)
            .collect();
        if let [point] = line.as_slice() {
            painter.circle_filled(*point, 5., ACTIVE);
        } else {
            painter.add(Shape::line(line, Stroke::new(3., ACTIVE)));
        }
        break;
    }
    Ok(())
}
