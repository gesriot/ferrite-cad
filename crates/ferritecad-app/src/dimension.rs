// SPDX-License-Identifier: MIT
//! Window-only picks and annotations. Document geometry stays on its owner.
use crate::select_other::Sample;
use egui::{Color32, Rect, Stroke, pos2, vec2};
use ferritecad_kernel::SubShapeKind as Kind;
use ferritecad_scene::{
    CatalogueEntry, EdgeNames, ElementRef, FaceNames, SceneItem, Selection, VertexNames,
};
use ferritecad_ui::Dimension;
use ferritecad_viewport::{Camera, PixelRect, RenderSnapshot};

pub(super) fn target(
    hit: impl Into<Sample>,
    draw: Option<usize>,
    snapshot: &RenderSnapshot,
    catalogue: &[CatalogueEntry],
    faces: &FaceNames,
    edges: &EdgeNames,
    vertices: &VertexNames,
) -> Option<ElementRef> {
    let hit = hit.into();
    let index = snapshot.definition(hit.definition())?;
    match catalogue.get(index)?.item {
        SceneItem::Body(body) => {
            let selection = crate::selection_at(hit, snapshot, faces, edges, vertices);
            let name = match &selection {
                Selection::Face(f) => f.meanings().first(),
                Selection::Edge(e) => e.meanings().first(),
                Selection::Vertex(v) => v.meanings().first(),
                Selection::Definition(_) => None,
                Selection::Nothing => return None,
            };
            Some(ElementRef::Native(ferritecad_eval::MeasureTarget {
                body,
                entity: name.map(|n| (n.feature, n.kind, n.digest)),
            }))
        }
        SceneItem::Imported(_) => {
            let occurrence = faces.occurrence(draw?, snapshot)?;
            let bases = snapshot.meshes()[index].pick_bases();
            let part = [
                (Kind::Vertex, hit.vertex().to_raw(), bases[2]),
                (Kind::Edge, hit.edge().to_raw(), bases[1]),
                (Kind::Face, hit.face().to_raw(), bases[0]),
            ]
            .into_iter()
            .find_map(|(kind, raw, base)| Some((kind, raw.checked_sub(base + 1)? as usize)));
            Some(ElementRef::Step { occurrence, part })
        }
    }
}

pub(super) fn details(ui: &mut egui::Ui, nav: &mut ferritecad_ui::ModelNavigation) {
    let lang = ferritecad_ui::Language::from_ui(ui);
    if let Some(status) = &nav.measurement_status {
        ui.label(status.as_ref());
    }
    let Some(m) = &nav.dimension else { return };
    let mut clear = false;
    ui.horizontal(|ui| {
        ui.strong(crate::language::tr!(lang, "Measure between"));
        clear = ui
            .small_button(crate::language::tr!(lang, "Clear"))
            .clicked();
    });
    let mut row = |label: &str, text: &str| {
        ui.horizontal_wrapped(|ui| {
            ui.label(label);
            if ui
                .button(text)
                .on_hover_text(crate::language::tr!(lang, "Copy value"))
                .clicked()
            {
                ui.ctx().copy_text(
                    text.split_whitespace()
                        .next()
                        .unwrap_or(text)
                        .trim_end_matches('°')
                        .to_owned(),
                );
            }
        });
    };
    if let Some((label, ref value)) = m.primary {
        row(label, value);
    }
    row(crate::language::tr!(lang, "Minimum"), &m.minimum);
    ui.label(&m.delta);
    ui.separator();
    if clear {
        nav.clear_measurement = true;
        nav.dimension = None;
        ui.ctx().request_repaint();
    }
}

pub(super) fn paint(ctx: &egui::Context, camera: &Camera, region: PixelRect, m: &Dimension) {
    let scale = ctx.pixels_per_point();
    let origin = pos2(region.x() as f32, region.y() as f32) / scale;
    let clip = Rect::from_min_size(
        origin,
        vec2(region.width() as f32, region.height() as f32) / scale,
    );
    if clip.width() < 20. || clip.height() < 20. {
        return;
    }
    let project = |p| {
        let [x, y] = camera.project_point(p)?;
        let point = origin + vec2(x as f32, y as f32) / scale;
        point.is_finite().then_some(point)
    };
    let [Some(a), Some(b)] = m.points.map(project) else {
        return;
    };
    let painter = ctx
        .layer_painter(egui::LayerId::background())
        .with_clip_rect(clip);
    let ink = Color32::from_rgb(17, 42, 63);
    let accent = Color32::from_rgb(255, 222, 97);
    let line = |a, b| {
        painter.line_segment([a, b], Stroke::new(4., ink));
        painter.line_segment([a, b], Stroke::new(2., accent));
    };
    line(a, b);
    for endpoint in [a, b] {
        painter.circle(endpoint, 4., accent, Stroke::new(1.5, ink));
    }
    let middle = a.lerp(b, 0.5);
    // Keep the leader outside the segment, including both end markers.
    let mut label = if (a.y - b.y).abs() <= (a.x - b.x).abs() {
        let top = a.y.min(b.y);
        let y = if top > clip.top() + 45. {
            top - 28.
        } else {
            a.y.max(b.y) + 28.
        };
        pos2(middle.x, y)
    } else {
        let x = if middle.x < clip.center().x {
            a.x.max(b.x) + 60.
        } else {
            a.x.min(b.x) - 60.
        };
        pos2(x, middle.y)
    };
    if let Some((rays, angle)) = m.angle {
        // Draw a true-angle glyph in the screen plane. Projecting the arc
        // itself would collapse it when viewed edge on.
        let apex = std::array::from_fn::<_, 3, _>(|i| (m.points[0][i] + m.points[1][i]) / 2.);
        let [u, v] = rays.map(|ray| {
            project(std::array::from_fn(|i| apex[i] + ray[i]))
                .map(|p| p - middle)
                .unwrap_or_default()
        });
        let start = if u.length_sq() > 1e-6 {
            u.angle()
        } else {
            -std::f32::consts::FRAC_PI_2
        };
        let sweep = if u.x * v.y < u.y * v.x {
            -(angle as f32)
        } else {
            angle as f32
        };
        let ray = |t: f32| egui::Vec2::angled(start + t * sweep);
        for t in [0., 1.] {
            line(middle, middle + ray(t) * 39.);
        }
        let arc = (0..=32)
            .map(|i| middle + ray(i as f32 / 32.) * 29.)
            .collect::<Vec<_>>();
        painter.add(egui::Shape::line(arc.clone(), Stroke::new(4., ink)));
        painter.add(egui::Shape::line(arc, Stroke::new(2., accent)));
        label = middle + ray(0.5) * 64.;
    }
    let lang = ferritecad_ui::Language::of(ctx);
    let min_word = match lang {
        ferritecad_ui::Language::English => "min",
        ferritecad_ui::Language::Russian => "мин.",
    };
    let text = match &m.primary {
        Some((_, value)) if m.angle.is_some() => value.clone(),
        Some((name, value)) if value != &m.minimum => {
            format!("{name} {value} · {min_word} {}", m.minimum)
        }
        _ => m.minimum.clone(),
    };
    let galley = painter.layout_no_wrap(text, egui::FontId::proportional(14.), Color32::WHITE);
    let size = galley.size() + vec2(14., 8.);
    let bounds = clip.shrink2(size * 0.5 + vec2(2., 2.));
    if !bounds.is_positive() {
        return;
    }
    let rect = Rect::from_center_size(label.clamp(bounds.min, bounds.max), size);
    if m.angle.is_none() {
        line(middle, rect.center());
    }
    painter.rect_filled(rect, 4., ink);
    painter.galley(rect.min + vec2(7., 4.), galley, Color32::WHITE);
}
