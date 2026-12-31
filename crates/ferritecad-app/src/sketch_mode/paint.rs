// SPDX-License-Identifier: MIT
mod icons;
mod layout;
use super::{Editor, Pending, Selection, Tool, geometry, rules};
use ferritecad_document::SketchGeometry;
use ferritecad_viewport::{Camera, PixelRect};
use ferritecad_viewport_gpu::{
    SKETCH_COLOUR, SKETCH_CONSTRUCTION_COLOUR, SKETCH_CONSTRUCTION_STROKE_PIXELS,
    SKETCH_HOVER_COLOUR, SKETCH_POINT_PIXELS, SKETCH_SELECTED_COLOUR, SKETCH_STROKE_PIXELS,
};

fn colour(rgb: [f32; 3]) -> egui::Color32 {
    egui::Color32::from_rgb(
        (rgb[0] * 255.) as u8,
        (rgb[1] * 255.) as u8,
        (rgb[2] * 255.) as u8,
    )
}

impl Editor {
    pub(crate) fn paint(&mut self, ctx: &egui::Context, camera: &Camera, region: PixelRect) {
        self.labels.clear();
        let Some(draft) = &self.draft else {
            return;
        };
        // Keep transient solver output outside the draft and its history.
        let displayed;
        let draft = if let Some(shown) = self
            .gesture
            .as_ref()
            .and_then(super::drag::Gesture::preview)
        {
            displayed = {
                let mut copy = draft.snapshot(ferritecad_kernel::CancelToken::new());
                copy.state.curves = shown.to_vec();
                copy
            };
            &displayed
        } else {
            draft
        };
        let Some(plane) = draft.frame() else {
            return;
        };
        let scale = ctx.pixels_per_point();
        let light = ctx.theme() == egui::Theme::Light;
        let colour = |rgb| {
            if !light {
                return colour(rgb);
            }
            if rgb == SKETCH_COLOUR {
                egui::Color32::from_rgb(135, 62, 0)
            } else if rgb == SKETCH_CONSTRUCTION_COLOUR {
                egui::Color32::from_rgb(45, 70, 125)
            } else if rgb == SKETCH_SELECTED_COLOUR {
                egui::Color32::from_rgb(0, 65, 182)
            } else if rgb == SKETCH_HOVER_COLOUR {
                egui::Color32::from_rgb(0, 122, 161)
            } else {
                egui::Color32::from_rgb(111, 44, 153)
            }
        };
        self.snapping.pixels_per_point = Some(scale);
        let step = self.snapping.step(camera);
        if self.snapping.automatic != Some(step) {
            self.snapping.automatic = Some(step);
            ctx.request_repaint();
        }
        let at = |p: [f64; 2]| {
            let (x, y) = region.window((p[0] as f32, p[1] as f32));
            egui::pos2(x, y) / scale
        };
        let clip = egui::Rect::from_min_max(
            at([0., 0.]),
            at([f64::from(camera.width()), f64::from(camera.height())]),
        );
        let painter = ctx
            .layer_painter(egui::LayerId::new(
                egui::Order::Background,
                egui::Id::new("sketch drawing overlay"),
            ))
            .with_clip_rect(clip);
        let paint = |pixels: Vec<[f64; 2]>, colour, width| {
            let points: Vec<_> = pixels.into_iter().map(at).collect();
            if let [point] = points.as_slice() {
                painter.circle_filled(*point, SKETCH_POINT_PIXELS / scale / 2., colour);
            } else {
                painter.add(egui::Shape::line(
                    points,
                    egui::Stroke::new(width / scale, colour),
                ));
            }
        };
        let draw = |geometry: &SketchGeometry, colour, width| {
            paint(geometry::projected(camera, plane, geometry), colour, width)
        };
        super::framing::axes(&painter, |p| geometry::screen(camera, plane, p).map(at));
        self.outline.paint(&painter, camera, plane, at);
        let marks = draft.marks();
        let mut layout = layout::Layout::new(clip);
        let mut neighbours = std::collections::BTreeSet::new();
        let mut active = std::collections::BTreeSet::new();
        let mut names = Vec::new();
        let lang = ferritecad_ui::Language::of(ctx);
        if draft.tool != super::Tool::Select
            && !self.inference.disabled
            && let Some(anchor) = self
                .cursor
                .and_then(|p| geometry::screen(camera, plane, p).map(at))
        {
            let words = self.inference.label(draft.units, lang);
            if !words.is_empty() {
                let label = painter.layout_no_wrap(
                    words,
                    egui::FontId::proportional(13.),
                    egui::Color32::LIGHT_GREEN,
                );
                let top = (anchor - egui::vec2(-14., label.size().y + 16.))
                    .min(clip.max - label.size() - egui::vec2(4., 4.))
                    .max(clip.min + egui::vec2(4., 4.));
                painter.rect_filled(
                    egui::Rect::from_min_size(top, label.size()).expand(4.),
                    3.,
                    egui::Color32::from_black_alpha(230),
                );
                painter.galley(top, label, egui::Color32::LIGHT_GREEN);
            }
        }
        let constraints = || draft.state.constraints.iter().chain(&draft.proposals);
        if let Some(hover) = self.hovered
            && draft.tool == super::Tool::Select
        {
            for c in constraints() {
                let owners = || owners(&c.rule);
                let matches = match hover {
                    Selection::Constraint(id) => id == c.id,
                    Selection::Curve(id) => owners().any(|k| k == id),
                    Selection::Point(p) => owners().any(|k| k == p.curve),
                };
                if matches {
                    neighbours.extend(owners());
                    active.insert(c.id);
                    if let Some((_, name, true)) =
                        caption(c, &draft.state.curves, false, draft.units, lang)
                        && !names.contains(&name)
                    {
                        names.push(name);
                    }
                }
            }
        }
        let mut visible = std::collections::BTreeSet::new();
        for curve in &draft.state.curves {
            if let SketchGeometry::Text { at: anchor, text } = &curve.geometry {
                if self
                    .lettering
                    .as_ref()
                    .is_some_and(|form| form.id == curve.id)
                {
                    continue;
                }
                let rgb = if draft
                    .state
                    .selected
                    .iter()
                    .any(|s| s.whole() == Some(curve.id))
                {
                    SKETCH_SELECTED_COLOUR
                } else if self.hovered.and_then(Selection::whole) == Some(curve.id) {
                    SKETCH_HOVER_COLOUR
                } else if curve.construction {
                    SKETCH_CONSTRUCTION_COLOUR
                } else {
                    SKETCH_COLOUR
                };
                for stroke in text.strokes(curve.id, *anchor).unwrap_or_default() {
                    let points = stroke
                        .into_iter()
                        .filter_map(|p| geometry::screen(camera, plane, p))
                        .collect::<Vec<_>>();
                    for pair in points.windows(2) {
                        if layout.stroke(at(pair[0]), at(pair[1])) {
                            visible.insert(curve.id);
                        }
                    }
                    paint(points, colour(rgb), SKETCH_STROKE_PIXELS);
                }
                if let Some(pos) = geometry::screen(camera, plane, *anchor) {
                    layout.handle(at(pos));
                    painter.circle_filled(at(pos), 3., colour(rgb));
                }
                continue;
            }
            let points = geometry::projected_curve(camera, plane, &draft.state, curve);
            for pair in points.windows(2) {
                if layout.stroke(at(pair[0]), at(pair[1])) {
                    visible.insert(curve.id);
                }
            }
            for (_, p) in rules::handles(curve) {
                if let Some(pos) = geometry::screen(camera, plane, p) {
                    layout.handle(at(pos));
                    if clip.contains(at(pos)) {
                        visible.insert(curve.id);
                    }
                }
            }
            if let Some(ink) = marks.curve(curve.id) {
                if let [point] = points.as_slice() {
                    painter.circle_stroke(
                        at(*point),
                        SKETCH_POINT_PIXELS / scale / 2. + 2.,
                        egui::Stroke::new(2., ink),
                    );
                } else {
                    painter.add(egui::Shape::line(
                        points.iter().copied().map(at).collect(),
                        egui::Stroke::new(6., ink),
                    ));
                }
            }
            let rgb = if self.offset_tool.selected.contains(&curve.id)
                || self.mirror.selected.contains(&curve.id)
                || self.corners.first == Some(curve.id)
                || draft
                    .state
                    .selected
                    .iter()
                    .any(|s| s.whole() == Some(curve.id))
            {
                SKETCH_SELECTED_COLOUR
            } else if self.hovered == Some(Selection::Curve(curve.id))
                || neighbours.contains(&curve.id)
            {
                SKETCH_HOVER_COLOUR
            } else if curve.projection.is_some() {
                [0.73, 0.42, 1.0]
            } else if curve.construction {
                SKETCH_CONSTRUCTION_COLOUR
            } else {
                SKETCH_COLOUR
            };
            let width = if curve.projection.is_some() {
                if curve.construction {
                    1.5 * scale
                } else {
                    3. * scale
                }
            } else if curve.construction {
                SKETCH_CONSTRUCTION_STROKE_PIXELS
            } else {
                SKETCH_STROKE_PIXELS
            };
            if let SketchGeometry::Spline { points, .. } = &curve.geometry {
                for p in points {
                    if let Some(pos) = geometry::screen(camera, plane, p.at) {
                        painter.circle_filled(at(pos), 3.0, colour(rgb));
                    }
                }
            }
            paint(points, colour(rgb), width);
        }
        if self.mirror.axis
            && let Some(Selection::Curve(axis)) = self.hovered
            && !self.mirror.selected.contains(&axis)
            && let Some(line) = draft.state.curves.iter().find(|c| c.id == axis)
            && let Some(reflect) = line
                .geometry
                .reflection(ferritecad_types::Tolerance::DEFAULT_LINEAR)
        {
            for c in draft
                .state
                .curves
                .iter()
                .filter(|c| self.mirror.selected.contains(&c.id))
            {
                let points = geometry::samples(&draft.state, c)
                    .into_iter()
                    .filter_map(|p| geometry::screen(camera, plane, reflect(p)))
                    .collect();
                paint(points, egui::Color32::from_rgb(48, 215, 139), 3. * scale);
            }
        }
        if let Ok(copies) = ferritecad_document::Sketch::pattern_geometry(
            &draft.state.curves,
            &draft.state.constraints,
        ) {
            for c in &copies.curves {
                let rgb = if c.construction {
                    SKETCH_CONSTRUCTION_COLOUR
                } else {
                    SKETCH_COLOUR
                };
                if let SketchGeometry::Text { at: anchor, text } = &c.geometry {
                    for stroke in text.strokes(c.id, *anchor).unwrap_or_default() {
                        paint(
                            stroke
                                .into_iter()
                                .filter_map(|p| geometry::screen(camera, plane, p))
                                .collect(),
                            colour(rgb),
                            SKETCH_STROKE_PIXELS,
                        );
                    }
                    continue;
                }
                paint(
                    if let Some(fit) = copies.splines.get(&c.id) {
                        fit.polyline()
                            .into_iter()
                            .filter_map(|p| geometry::screen(camera, plane, p))
                            .collect()
                    } else {
                        geometry::projected_curve(camera, plane, &draft.state, c)
                    },
                    colour(rgb),
                    if c.construction {
                        SKETCH_CONSTRUCTION_STROKE_PIXELS
                    } else {
                        SKETCH_STROKE_PIXELS
                    },
                );
            }
        }
        for curve in self.offset_tool.preview() {
            draw(curve, egui::Color32::from_rgb(48, 215, 139), 3. * scale);
        }
        if let Some(span) = &self.highlight {
            let colour = if draft.tool == super::Tool::Trim {
                egui::Color32::from_rgb(255, 105, 76)
            } else {
                egui::Color32::from_rgb(48, 215, 139)
            };
            draw(span, colour, 4. * scale);
        }
        for handle in draft.state.selected.iter().copied().chain(self.hovered) {
            if let Selection::Point(p) = handle
                && let Some(pos) = rules::position(&draft.state.curves, p)
                && let Some(screen) = geometry::screen(camera, plane, pos)
            {
                let rgb = if draft.state.selected.contains(&handle) {
                    SKETCH_SELECTED_COLOUR
                } else {
                    SKETCH_HOVER_COLOUR
                };
                painter.circle_filled(at(screen), 4., colour(rgb));
            }
        }
        let project = |p| geometry::screen(camera, plane, p).map(at);
        if draft.tool == super::Tool::Select
            && self.gesture.is_none()
            && let Some(mark) = self.repair.locate(&draft.state.curves)
        {
            super::repairs::paint(&painter, mark, draft.units, project);
        }
        if let Some((anchor, heading)) = self.snapping.held {
            let [x, y] = crate::sketch::guide::unit(heading);
            let next = ferritecad_document::Point2 {
                x: anchor.x + x,
                y: anchor.y + y,
            };
            if let (Some(a), Some(b)) = (project(anchor), project(next)) {
                let span = (b - a).normalized() * clip.size().length();
                painter.line_segment([a - span, a + span], (1.0, colour(SKETCH_HOVER_COLOUR)));
            }
        }
        let mut ordered: Vec<_> = constraints().collect();
        ordered.sort_by_key(|c| (c.rule.measurement().is_none(), marks.rule(c.id).is_none()));
        // Preserve the usual click target until the icons alone would
        // occupy more than a quarter of the viewport.
        let markers = ordered
            .iter()
            .filter(|c| c.rule.measurement().is_none())
            .count();
        let compact = markers as f32 * 16. * 16. > clip.area() / 4.;
        let mut dimensions = Vec::new();
        for c in ordered {
            use crate::sketch::{dimension, ink};
            let Some((pos, words, marker)) = caption(
                c,
                &draft.state.curves,
                draft.state.diameters.contains(&c.id),
                draft.units,
                lang,
            ) else {
                continue;
            };
            let Some(mut pos) = project(pos) else {
                continue;
            };
            let selected = draft.state.selected.contains(&Selection::Constraint(c.id))
                || draft.preview_selected == Some(c.id);
            // Close up, the sizes of curves out of view would cover the drawing.
            // A visible side keeps its size even if the middle is outside.
            let hidden = if marker {
                self.hide_icons || !clip.contains(pos)
            } else {
                !clip.contains(pos) && !owners(&c.rule).any(|id| visible.contains(&id))
            };
            if hidden && marks.rule(c.id).is_none() {
                continue;
            }
            let hot = active.contains(&c.id);
            let mut style = ink::label_style(selected, hot, marker);
            if let Some(tint) = marks.rule(c.id) {
                style = (egui::Stroke::new(2., tint), tint);
            }
            if selected {
                style.0.color = colour(SKETCH_SELECTED_COLOUR);
            }
            let rect = if marker {
                let anchor = joint_center(&c.rule, &draft.state.curves)
                    .and_then(project)
                    .map_or(pos, |center| pos + (pos - center).normalized() * 14.);
                let Some(rect) = layout.icon(anchor, compact) else {
                    continue;
                };
                if !hot && !selected && marks.rule(c.id).is_none() {
                    style.0 = egui::Stroke::NONE;
                }
                icons::paint(&painter, rect, &c.rule, style);
                rect
            } else {
                let size = painter
                    .layout_no_wrap(
                        words.clone(),
                        egui::FontId::proportional(ink::LABEL_FONT),
                        style.1,
                    )
                    .size()
                    + dimension::PAD * 2.;
                let mut preferred = egui::vec2(8., 4.) + size * 0.5;
                if let Some(span) = super::point_line::span(&draft.state.curves, &c.rule)
                    && let (Some(p), Some(q)) = (project(span.point), project(span.foot))
                {
                    if let Some(end) = span.extension.and_then(project) {
                        painter.line_segment([end, q], (1., style.1.gamma_multiply(0.65)));
                    }
                    paint_normal(&painter, p, q, style.1);
                    pos = p.lerp(q, 0.5);
                    let normal = (p - q).normalized();
                    let tangent = egui::vec2(normal.y, -normal.x);
                    preferred = tangent * (7. + 0.5 * tangent.abs().dot(size));
                }
                let Some(rect) = layout.place(pos, size, preferred) else {
                    continue;
                };
                let end = rect.clamp(pos);
                if (pos - end).length() > 10. {
                    painter.line_segment(
                        [pos, end],
                        (
                            1.,
                            style
                                .1
                                .gamma_multiply(if hot || selected { 0.95 } else { 0.45 }),
                        ),
                    );
                }
                dimensions.push((rect, words, style));
                rect
            };
            let pixel = |pos: egui::Pos2| {
                let delta = (pos - at([0., 0.])) * scale;
                [f64::from(delta.x), f64::from(delta.y)]
            };
            let visible = rect.intersect(clip);
            if visible.is_positive() {
                self.labels
                    .push((c.id, [pixel(visible.min), pixel(visible.max)]));
            }
        }
        // Keep extension lines and leaders behind all dimension text.
        for (rect, words, style) in dimensions {
            crate::sketch::ink::paint_label_box(&painter, rect, &words, style);
        }
        if !names.is_empty()
            && let Some(anchor) = self.cursor.and_then(project)
        {
            let text = painter.layout(
                names.join(" · "),
                egui::FontId::proportional(12.),
                egui::Color32::LIGHT_YELLOW,
                (clip.width() - 12.).clamp(1., 220.),
            );
            let size = text.size() + egui::vec2(10., 6.);
            if size.x <= clip.width() && size.y <= clip.height() {
                let offset = size * 0.5 + egui::vec2(14., 14.);
                let rect = layout.place(anchor, size, offset).unwrap_or_else(|| {
                    let center = clip.shrink2(size / 2.).clamp(anchor + offset);
                    egui::Rect::from_center_size(center, size)
                });
                painter.rect_filled(rect, 3., egui::Color32::from_black_alpha(235));
                painter.galley(
                    rect.min + egui::vec2(5., 3.),
                    text,
                    egui::Color32::LIGHT_YELLOW,
                );
            }
        }
        // The form may already fill the available height. Keep the cut report
        // over the drawing, clear of the pointer and independent of scrolling.
        if draft.tool.curve_tool() {
            let label = if draft.message.is_empty() {
                &self.status
            } else {
                &draft.message
            };
            if !label.is_empty() {
                let text = painter.layout(
                    label.clone(),
                    egui::FontId::proportional(13.),
                    egui::Color32::WHITE,
                    (clip.width() - 40.).max(1.),
                );
                let mut area = egui::Rect::from_min_size(
                    clip.min + egui::vec2(10., 10.),
                    text.size() + egui::vec2(16., 12.),
                );
                if let Some(cursor) = self.cursor.and_then(project)
                    && area.expand(12.).contains(cursor)
                {
                    area = area.translate(egui::vec2(0., clip.bottom() - area.bottom() - 10.));
                }
                painter.rect_filled(area, 4., egui::Color32::from_black_alpha(225));
                painter.galley(area.min + egui::vec2(8., 6.), text, egui::Color32::WHITE);
            }
        }
        if let Some(Pending::Spline(points)) = &draft.pending {
            let mut next = points.clone();
            let closed = points.len() >= 3 && self.cursor.as_ref() == points.first();
            if let Some(cursor) = self.cursor
                && !closed
                && Some(&cursor) != points.last()
            {
                next.push(cursor);
            }
            let rgb = colour(SKETCH_SELECTED_COLOUR);
            let line: Vec<_> = super::spline::stroke(&next, closed)
                .into_iter()
                .filter_map(project)
                .collect();
            if line.len() > 1 {
                painter.add(egui::Shape::line(line, egui::Stroke::new(1.5, rgb)));
            }
            for (i, pos) in points.iter().copied().enumerate() {
                if let Some(p) = project(pos) {
                    painter.circle_filled(p, 3., rgb);
                    if i == 0 && points.len() >= 3 {
                        painter.circle_stroke(p, 6., egui::Stroke::new(1., rgb));
                    }
                }
            }
        } else if let (Some(pending), Some(cursor)) = (draft.pending.clone(), self.cursor) {
            let preview = |g| {
                draw(
                    &g,
                    colour(SKETCH_SELECTED_COLOUR),
                    SKETCH_CONSTRUCTION_STROKE_PIXELS,
                )
            };
            match pending {
                Pending::Contacts(ref items) => {
                    for &(_, p) in items {
                        if let Some(at) = project(p) {
                            painter.circle_filled(at, 3., colour(SKETCH_SELECTED_COLOUR));
                        }
                    }
                }
                Pending::Picks(ref picks) => {
                    if let Ok(g) = draft.method_preview(picks, cursor) {
                        preview(g)
                    }
                }
                Pending::Line { .. } if draft.tool == Tool::TangentArc => {
                    if let Some(g) = draft.tangent_preview(cursor) {
                        preview(g)
                    }
                }
                Pending::Spline(_) => unreachable!("painted separately"),
                Pending::Line { last: start, .. }
                | Pending::Arc {
                    first: start,
                    second: None,
                } => preview(SketchGeometry::Line { start, end: cursor }),
                Pending::Circle(center) => preview(SketchGeometry::Circle {
                    center,
                    radius: (center.x - cursor.x).hypot(center.y - cursor.y),
                }),
                Pending::Profile(first) => {
                    if let Ok(profile) = self.profiles.profile(
                        draft.units.length_unit(),
                        draft.tool,
                        first,
                        cursor,
                        lang,
                    ) {
                        for curve in profile
                            .curves
                            .into_iter()
                            .filter(|curve| !curve.construction)
                        {
                            preview(curve.geometry);
                        }
                    }
                }
                Pending::Rectangle(first) if draft.tool == Tool::ThreePointRectangle => {
                    preview(SketchGeometry::Line {
                        start: first,
                        end: cursor,
                    });
                }
                Pending::RectangleEdge { first, end } => {
                    if let Ok(shape) =
                        ferritecad_document::SketchRectangle::three_points(first, end, cursor)
                    {
                        for side in shape.sides() {
                            preview(side);
                        }
                    }
                }
                Pending::Rectangle(first) => {
                    for side in super::shapes::rectangle(draft.tool, first, cursor).sides() {
                        preview(side);
                    }
                }
                Pending::Arc {
                    first,
                    second: Some(second),
                } => {
                    if let Ok((arc, _)) =
                        super::shapes::arc(draft.tool, first, second, cursor, lang)
                    {
                        preview(arc);
                    } else {
                        preview(SketchGeometry::Line {
                            start: first,
                            end: second,
                        });
                    }
                }
            }
        }
        if let Some(cursor) = self.cursor
            && let Some(pos) = project(cursor)
            && let Some(caption) = self.sizes.caption(draft, cursor, lang)
        {
            super::entry::hint(&painter, pos, caption);
        }
        if let Some(point) = self
            .snapped
            .and_then(|p| geometry::screen(camera, plane, p))
        {
            painter.circle_stroke(
                at(point),
                6. / scale,
                egui::Stroke::new(1.5 / scale, colour(SKETCH_HOVER_COLOUR)),
            );
        }
        if self.gesture.is_none()
            && let Some(draft) = self.draft.as_mut()
        {
            super::lettering::canvas(&mut self.lettering, ctx, draft, camera, region, clip);
            if self.lettering.is_none() {
                super::entry::inline(&mut self.inline, ctx, draft, &self.labels, at, clip);
            }
        }
    }
}

fn paint_normal(painter: &egui::Painter, p: egui::Pos2, q: egui::Pos2, color: egui::Color32) {
    let direction = (q - p).normalized();
    let wing = egui::vec2(direction.y, -direction.x) * 3.;
    let outside = p.distance(q) < 22.;
    let extra = direction * if outside { 12. } else { 0. };
    // Keep the dimension legible over both shaded faces and the dark grid.
    let outline = egui::Color32::from_rgb(20, 46, 56);
    painter.line_segment([p - extra, q + extra], (3., outline));
    painter.line_segment([p - extra, q + extra], (1.5, color));
    let back = direction * if outside { -7. } else { 7. };
    for (tip, base) in [(p, p + back), (q, q - back)] {
        painter.add(egui::Shape::convex_polygon(
            vec![tip, base + wing, base - wing],
            color,
            egui::Stroke::new(1., outline),
        ));
    }
}

fn joint_center(
    rule: &ferritecad_document::SketchConstraintRule,
    curves: &[ferritecad_document::SketchCurve],
) -> Option<ferritecad_document::Point2> {
    use ferritecad_document::{
        SketchConstraintRule as R, SketchPointSelector as S, SketchTangency,
    };
    match *rule {
        R::Coincident { a, b }
        | R::Tangent(
            SketchTangency::Ends { a, b }
            | SketchTangency::SplineEnd {
                spline: a,
                neighbour: b,
            },
        ) => [a, b]
            .into_iter()
            .filter(|p| matches!(p.at, S::Start | S::End))
            .find_map(
                |p| match curves.iter().find(|c| c.id == p.curve)?.geometry {
                    SketchGeometry::Arc { center, .. } => Some(center),
                    _ => None,
                },
            ),
        _ => None,
    }
}

fn owners(
    rule: &ferritecad_document::SketchConstraintRule,
) -> impl Iterator<Item = ferritecad_types::StableEntityId> {
    let points = rule.points().into_iter().map(|p| p.curve);
    rule.curves().into_iter().chain(points)
}

fn caption(
    c: &ferritecad_document::SketchConstraint,
    curves: &[ferritecad_document::SketchCurve],
    diameter: bool,
    units: ferritecad_document::SketchUnits,
    lang: ferritecad_ui::Language,
) -> Option<(ferritecad_document::Point2, String, bool)> {
    use crate::language::tr;
    use ferritecad_document::{Point2, SketchConstraintRule as R};
    let points = c.rule.points();
    if let R::Reference { measurement } = c.rule {
        let current = ferritecad_document::SketchConstraint {
            id: c.id,
            rule: measurement.measure(curves).ok()?,
        };
        let (anchor, text, _) = caption(&current, curves, diameter, units, lang)?;
        // Parentheses identify a measured readout. Use the same rounded
        // precision as a dimension, with the full reading in Details.
        return Some((anchor, format!("({})", text.replace('…', "")), false));
    }
    let mut locations = points
        .into_iter()
        .filter_map(|p| rules::position(curves, p))
        .peekable();
    let circular_anchor = |id| match curves.iter().find(|k| k.id == id)?.geometry {
        ref g @ SketchGeometry::Ellipse { .. } => {
            g.ellipse_point(ferritecad_document::SketchPointSelector::AxisA)
        }
        SketchGeometry::Circle { center, radius } => Some(geometry::polar(center, radius, 0.)),
        SketchGeometry::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => Some(geometry::polar(
            center,
            radius,
            (start_angle + end_angle) / 2.,
        )),
        _ => None,
    };
    let anchor = if let R::RadiusDifference { copy: curve, .. } | R::Radius { curve, .. } = c.rule {
        circular_anchor(curve)?
    } else if let R::Tangent(ferritecad_document::SketchTangency::Curves { curve_a, curve_b }) =
        c.rule
    {
        circular_anchor(curve_a).or_else(|| circular_anchor(curve_b))?
    } else {
        locations.peek()?;
        let (sum, n) = locations.fold(([0., 0.], 0.), |([x, y], n), p| {
            ([x + p.x, y + p.y], n + 1.)
        });
        Point2 {
            x: sum[0] / n,
            y: sum[1] / n,
        }
    };
    let mark = match &c.rule {
        R::Tangent(_) => tr!(lang, "Tangent"),
        R::Symmetric { .. } => tr!(lang, "Symmetric"),
        R::Midpoint { .. } => tr!(lang, "Midpoint"),
        R::PointOnCurve { .. } => tr!(lang, "Point on curve"),
        R::Fixed { .. } => tr!(lang, "Fix"),
        R::Horizontal { .. } => tr!(lang, "Horizontal"),
        R::Vertical { .. } => tr!(lang, "Vertical"),
        R::Parallel { .. } => tr!(lang, "Parallel"),
        R::Perpendicular { .. } => tr!(lang, "Perpendicular"),
        R::Collinear { .. } => tr!(lang, "Collinear"),
        R::EqualLength { .. } => tr!(lang, "Equal length"),
        R::Coincident { .. } => return Some((anchor, tr!(lang, "Coincident").into(), true)),
        R::RadiusDifference { distance, .. } => {
            return Some((
                anchor,
                format!("ΔR {}", units.length(distance.value())),
                false,
            ));
        }
        R::Distance { distance, .. } | R::PointLineDistance { distance, .. } => {
            return Some((anchor, units.length(distance.value()), false));
        }
        R::Radius { radius, .. } => {
            let (prefix, value) = if diameter {
                ("Ø", radius.value() * 2.)
            } else {
                ("R", radius.value())
            };
            return Some((anchor, format!("{prefix} {}", units.length(value)), false));
        }
        R::DirectedAngle { angle, .. } => {
            return Some((anchor, format!("A>B {}", units.angle(angle.value())), false));
        }
        _ => return None,
    };
    Some((anchor, mark.into(), true))
}

#[test]
fn reference_caption_measures_the_latest_positions() {
    use ferritecad_document::{
        ReferenceDimension, SketchConstraint, SketchConstraintRule, SketchPointRef,
        SketchPointSelector::*,
    };
    let mut edge = crate::curve_fixtures::line([0., 0.], [3., 4.]);
    let c = SketchConstraint {
        id: ferritecad_types::StableEntityId::new(),
        rule: SketchConstraintRule::Reference {
            measurement: ReferenceDimension::Distance {
                a: SketchPointRef::new(edge.id, Start),
                b: SketchPointRef::new(edge.id, End),
            },
        },
    };
    let text = |edge| {
        caption(
            &c,
            &[edge],
            false,
            Default::default(),
            ferritecad_ui::Language::English,
        )
        .expect("caption")
        .1
    };
    assert_eq!(text(edge.clone()), "(5 mm)");
    edge.geometry = crate::curve_fixtures::line([0., 0.], [0., 9.000000000000005]).geometry;
    assert_eq!(text(edge), "(9 mm)");
}
