// SPDX-License-Identifier: MIT
use super::*;
use crate::{
    Hovered, LiveScene,
    size_handles::{Anchor, Field},
};
use egui::{Color32, Pos2, Rect, Stroke, pos2, vec2};
use ferritecad_types::Vec3;
use ferritecad_viewport::{Camera, PixelRect, RenderSnapshot};

type Point = [f64; 3];
fn coords(p: P) -> Point {
    [p.x, p.y, p.z]
}
fn screen(camera: &Camera, p: P) -> Option<Pos2> {
    let [x, y] = camera.project_point(coords(p))?;
    Some(pos2(x as f32, y as f32))
}

impl Form {
    fn position(&self, i: usize) -> Option<P> {
        let row = self.rows.get(i)?;
        let base = if row.anchor.is_some() {
            *self.geometry()?.bases.get(i)?
        } else {
            P::ORIGIN
        };
        let [x, y, z] = row
            .xyz
            .each_ref()
            .map(|s| self.length(s, None).ok().map(|v| v.value()));
        P::new(base.x + x?, base.y + y?, base.z + z?).ok()
    }

    pub(super) fn insert(&mut self, i: usize) {
        let (Some(a), Some(b)) = (self.position(i), self.position((i + 1) % self.rows.len()))
        else {
            self.problem = Some(
                crate::language::tr!(
                    self.lang,
                    "Resolve the segment endpoints before inserting a point."
                )
                .into(),
            );
            return;
        };
        let mid = std::array::from_fn(|j| (coords(a)[j] + coords(b)[j]) * 0.5);
        self.push(mid, None);
        self.selected = i + 1;
        let row = self.rows.pop().expect("new point");
        self.rows.insert(self.selected, row);
    }

    pub(super) fn runs(&self) -> Option<Vec<PathRun>> {
        if self.edges {
            return Some(self.geometry()?.chain.clone());
        }
        Some(self.stations()?.into_iter().map(|(_, run)| run).collect())
    }

    fn stations(&self) -> Option<Vec<(usize, PathRun)>> {
        let radius = self.length(&self.radius, None).ok()?.value();
        let points = self
            .rows
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let r = if p.radius.trim().is_empty() {
                    radius
                } else {
                    self.length(&p.radius, None).ok()?.value()
                };
                Some((p.id, self.position(i)?, r))
            })
            .collect::<Option<Vec<_>>>()?;
        ferritecad_eval::round_path(
            &points,
            self.closed,
            ferritecad_types::Tolerance::DEFAULT_LINEAR,
        )
        .ok()
    }

    fn local_bend(&self) -> bool {
        self.rows
            .get(self.selected)
            .is_some_and(|p| !p.radius.trim().is_empty())
    }

    fn hits(&mut self, at: Pos2, camera: &Camera, scale: f32) -> bool {
        if self.edges {
            return false;
        }
        let points: Vec<_> = (0..self.rows.len())
            .map(|i| self.position(i).and_then(|p| screen(camera, p)))
            .collect();
        for (i, p) in points.iter().enumerate() {
            if p.is_some_and(|p| p.distance(at) < 10. * scale) {
                self.selected = i;
                return true;
            }
        }
        for i in 0..points.len() {
            let j = (i + 1) % points.len();
            if j == 0 && !self.closed {
                break;
            }
            if let (Some(a), Some(b)) = (points[i], points[j])
                && a.distance(b) > 34. * scale
                && a.lerp(b, 0.5).distance(at) < 8. * scale
            {
                self.insert(i);
                return true;
            }
        }
        false
    }

    fn pick<T>(
        &self,
        scene: &LiveScene<T>,
        snapshot: &RenderSnapshot,
        hit: Hovered,
        point: Option<Ref>,
        shift: bool,
    ) -> std::result::Result<Ref, String> {
        use crate::language::tr;
        if scene.edit_source.as_ref().map(|s| s.version) != Some(self.version) {
            return Err(tr!(self.lang, "Wait for the current model.").into());
        }
        if !self.edges
            && let Some(r @ Ref::DatumPoint { object }) = point
            && !self.history.blocked(object)
        {
            return Ok(r);
        }
        if !self.edges
            && (shift || !matches!(hit, Hovered::Edge(_) | Hovered::Vertex(_)))
            && let Some(Ref::Point { sketch, .. }) = point
            && !self.history.blocked(sketch)
        {
            return Ok(point.expect("sketch point"));
        }
        let (kind, names) = match hit {
            Hovered::Vertex(id) if !self.edges => (Kind::Vertex, scene.vertices.of(id, snapshot)),
            Hovered::Edge(id) => (Kind::Edge, scene.edges.of(id, snapshot)),
            _ => {
                return Err(if self.edges {
                    tr!(self.lang, "Pick an edge.")
                } else {
                    tr!(self.lang, "Pick a vertex, circular edge or sketch point.")
                }
                .into());
            }
        };
        let name = kind.unique(names, self.lang)?;
        let result = self
            .history
            .result(name)
            .ok_or_else(|| tr!(self.lang, "Choose geometry independent of this Pipe."))?;
        Ok(Ref::Model {
            result,
            entity: kind.reference(name).reference,
        })
    }
}

impl Editor {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn click<T>(
        &mut self,
        scene: &LiveScene<T>,
        snapshot: &RenderSnapshot,
        hit: Hovered,
        point: Option<Ref>,
        shift: bool,
        at: Pos2,
        camera: &Camera,
        scale: f32,
    ) {
        let Some(f) = &mut self.form else { return };
        if f.hits(at, camera, scale) {
            return;
        }
        match f.pick(scene, snapshot, hit, point, shift) {
            Ok(r) if f.edges => {
                f.seed = Some(r);
                f.problem = None;
            }
            Ok(r) => f.push([0.; 3], Some(r)),
            Err(reason) => f.problem = Some(reason),
        }
    }
    pub(crate) fn fit(&mut self, input: &mut ferritecad_ui::ViewportInput) -> Result<()> {
        let Some(f) = &mut self.form else {
            return Ok(());
        };
        if f.fit && !f.edges && f.rows.len() >= 2 {
            let points: Vec<_> = (0..f.rows.len())
                .filter_map(|i| f.position(i))
                .map(|p| coords(p).map(|x| x as f32))
                .collect();
            if let Some((lo, hi)) = crate::references::drawing_bounds(points.iter())
                && lo != hi
            {
                input.frame_extent(Some((lo, hi)))?;
                f.fit = false;
            }
        }
        Ok(())
    }
    pub(crate) fn paint(&self, ctx: &egui::Context, camera: &Camera, region: PixelRect) {
        let Some(f) = &self.form else { return };
        let scale = ctx.pixels_per_point();
        let origin = pos2(region.x() as f32, region.y() as f32) / scale;
        let clip = Rect::from_min_size(
            origin,
            vec2(region.width() as f32, region.height() as f32) / scale,
        );
        let painter = ctx
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(clip);
        let project = |p| screen(camera, p).map(|v| origin + v.to_vec2() / scale);
        let ink = Color32::from_rgb(24, 36, 51);
        let path = Color32::from_rgb(255, 188, 68);
        let guide = Color32::from_rgb(111, 196, 244);
        let positions = if f.edges {
            vec![]
        } else {
            (0..f.rows.len())
                .map(|i| f.position(i).and_then(project))
                .collect::<Vec<_>>()
        };
        let mut inserts = vec![];
        for (i, &a) in positions.iter().enumerate() {
            let j = (i + 1) % positions.len();
            if j == 0 && !f.closed {
                break;
            }
            if let (Some(a), Some(b)) = (a, positions[j]) {
                painter.line_segment([a, b], Stroke::new(1., guide));
                if a.distance(b) > 34. {
                    inserts.push(a.lerp(b, 0.5));
                }
            }
        }
        for r in f.runs().into_iter().flatten() {
            let n = r
                .bend
                .map_or(1, |b| (b.angle * 24.).ceil().max(2.) as usize);
            let line: Vec<_> = (0..=n)
                .filter_map(|i| r.at(i as f64 / n as f64).ok().and_then(project))
                .collect();
            if line.len() > 1 {
                painter.add(egui::Shape::line(line.clone(), Stroke::new(4., ink)));
                painter.add(egui::Shape::line(line, Stroke::new(2., path)));
            }
        }
        for p in inserts {
            painter.circle_filled(p, 7., ink);
            for d in [vec2(4., 0.), vec2(0., 4.)] {
                painter.line_segment([p - d, p + d], Stroke::new(1.5, guide));
            }
        }
        for (i, p) in positions.into_iter().enumerate() {
            if let Some(at) = p {
                painter.circle(
                    at,
                    if i < 9 { 9. } else { 12. },
                    if f.selected == i { path } else { guide },
                    Stroke::new(1.5, ink),
                );
                painter.text(
                    at,
                    egui::Align2::CENTER_CENTER,
                    (i + 1).to_string(),
                    egui::FontId::proportional(12.),
                    ink,
                );
            }
        }
    }

    pub(crate) fn size(&mut self, slot: usize) -> Option<Field<'_>> {
        let f = self.form.as_mut()?;
        let unit = f.inputs.length();
        let old = f.saved.as_ref();
        let (label, text, saved, anchor) = match slot {
            0..=2 if !f.edges => {
                let p = f.rows.get_mut(f.selected)?;
                let saved = match old.map(|s| &s.path) {
                    Some(SpacePath::Points { points, .. }) => points
                        .iter()
                        .find(|old| old.id == p.id)
                        .map(|o| &o.xyz[slot]),
                    _ => None,
                };
                (
                    [
                        ferritecad_ui::Text::new("X", "X"),
                        ferritecad_ui::Text::new("Y", "Y"),
                        ferritecad_ui::Text::new("Z", "Z"),
                    ][slot],
                    &mut p.xyz[slot],
                    saved,
                    Anchor::Station(p.id, slot),
                )
            }
            3 if f.profile.is_none() => {
                let saved = match old.map(|s| &s.section) {
                    Some(PipeSection::Round { diameter, .. }) => Some(diameter),
                    _ => None,
                };
                (
                    crate::language::text!("Diameter"),
                    &mut f.diameter,
                    saved,
                    Anchor::Pipe(slot),
                )
            }
            4 if !f.edges && f.local_bend() => {
                let p = &mut f.rows[f.selected];
                let saved = match old.map(|s| &s.path) {
                    Some(SpacePath::Points { points, .. }) => points
                        .iter()
                        .find(|old| old.id == p.id)
                        .and_then(|old| old.radius.as_ref()),
                    _ => None,
                };
                (
                    crate::language::text!("Bend"),
                    &mut p.radius,
                    saved,
                    Anchor::LocalBend(p.id),
                )
            }
            4 if !f.edges => {
                let saved = match old.map(|s| &s.path) {
                    Some(SpacePath::Points { radius, .. }) => Some(radius),
                    _ => None,
                };
                (
                    crate::language::text!("Bend"),
                    &mut f.radius,
                    saved,
                    Anchor::Pipe(slot),
                )
            }
            _ => return None,
        };
        Some(Field {
            label,
            text,
            saved,
            unit,
            anchor,
            refusal: Some(&mut f.problem),
        })
    }

    pub(crate) fn arrows(&self) -> [Option<(Point, Point)>; 5] {
        let mut arrows = [None; 5];
        let Some(f) = &self.form else { return arrows };
        if !f.edges
            && let Some(at) = f.position(f.selected)
        {
            for (i, a) in arrows.iter_mut().take(3).enumerate() {
                let mut v = [0.; 3];
                v[i] = 1.;
                *a = Some((coords(at), v));
            }
        }
        let Some(runs) = f.runs() else { return arrows };
        if let Some(first) = runs.first()
            && let Ok(other) = first.at(0.1)
        {
            let p = first.start;
            if let Ok(t) =
                Vec3::new(other.x - p.x, other.y - p.y, other.z - p.z).and_then(|t| t.normalized())
                && let Ok(v) = t
                    .cross(if t.z.abs() < 0.9 { Vec3::Z } else { Vec3::X })
                    .and_then(|v| v.normalized())
            {
                let rate = [v.x * 0.5, v.y * 0.5, v.z * 0.5];
                let d = f.length(&f.diameter, None).map_or(0., |e| e.value());
                arrows[3] = Some((std::array::from_fn(|i| coords(p)[i] + rate[i] * d), rate));
            }
        }
        if !f.edges
            && let Some(stations) = f.stations()
            && let Some((_, r)) = stations
                .iter()
                .filter(|(i, r)| {
                    r.bend.is_some()
                        && if f.local_bend() {
                            *i == f.selected
                        } else {
                            f.rows[*i].radius.trim().is_empty()
                        }
                })
                .min_by_key(|(i, _)| i.abs_diff(f.selected))
            && let Some(b) = r.bend
            && let Ok(p) = r.at(0.5)
        {
            let v = std::array::from_fn(|i| {
                (coords(b.center)[i] - coords(p)[i]) * b.angle / r.length()
            });
            arrows[4] = Some((coords(p), v));
        }
        arrows
    }
}
