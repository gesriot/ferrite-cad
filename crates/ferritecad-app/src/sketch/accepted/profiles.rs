// SPDX-License-Identifier: MIT
//! Project accepted curves once per camera. Strokes win over interiors.
//! The even-odd rule leaves holes empty and includes islands again.
use super::Accepted;
use crate::sketch_mode::{curve_distance, projected, screen};
use egui::{Color32, Painter, Pos2, Stroke, vec2};
use ferritecad_document::{Point2, SketchGeometry, TextSpan};
use ferritecad_types::{ObjectId, StableEntityId};
use ferritecad_viewport::Camera;

type Point = [f64; 2];

#[derive(Debug)]
pub(super) struct Profiles {
    camera: Camera,
    drawings: Vec<Drawing>,
}

#[derive(Debug)]
struct Drawing {
    id: ObjectId,
    strokes: Vec<(StableEntityId, Vec<Point>)>,
    loops: Vec<Vec<usize>>,
}

// Group only closed boundaries. The region witness is an existing curve of
// the innermost enclosing outer boundary, as required by Profile::select.
impl Drawing {
    fn region(&self, [x, y]: Point) -> Option<StableEntityId> {
        let mut inside = false;
        let mut best = f64::INFINITY;
        let mut witness = None;
        for boundary in &self.loops {
            let mut enclosed = false;
            let mut nearest = f64::INFINITY;
            for &i in boundary {
                for pair in self.strokes[i].1.windows(2) {
                    let [[a, b], [c, d]] = [pair[0], pair[1]];
                    if (b > y) != (d > y) {
                        let cross = (c - a) * (y - b) / (d - b) + a;
                        if cross > x {
                            enclosed = !enclosed;
                            nearest = nearest.min(cross);
                        }
                    }
                }
            }
            if enclosed {
                inside = !inside;
                if nearest < best {
                    best = nearest;
                    witness = Some(self.strokes[boundary[0]].0);
                }
            }
        }
        witness.filter(|_| inside)
    }
}

fn boundaries(
    ends: std::collections::BTreeMap<[i64; 2], Vec<usize>>,
    count: usize,
) -> Vec<Vec<usize>> {
    let mut links = vec![Vec::new(); count];
    for pair in ends.values() {
        if let [a, b] = pair.as_slice() {
            links[*a].push(*b);
            links[*b].push(*a);
        }
    }
    let mut seen = vec![false; count];
    let mut closed = Vec::new();
    for seed in 0..count {
        if seen[seed] || links[seed].len() != 2 {
            continue;
        }
        let mut boundary = Vec::new();
        let mut stack = vec![seed];
        while let Some(i) = stack.pop() {
            if !seen[i] {
                seen[i] = true;
                stack.extend(&links[i]);
                boundary.push(i);
            }
        }
        if boundary.iter().all(|&i| links[i].len() == 2) {
            closed.push(boundary);
        }
    }
    closed
}

pub(super) type Outlines =
    std::collections::BTreeMap<(ObjectId, StableEntityId), Vec<(StableEntityId, Vec<Point2>)>>;

fn sample([a, b, c, d]: TextSpan) -> Vec<Point2> {
    if a == b && c == d {
        return vec![a, d];
    }
    (0..=12)
        .map(|i| {
            let t = f64::from(i) / 12.;
            let u = 1. - t;
            let cubic = |a, b, c, d| u * u * u * a + 3. * u * t * (u * b + t * c) + t * t * t * d;
            Point2 {
                x: cubic(a.x, b.x, c.x, d.x),
                y: cubic(a.y, b.y, c.y, d.y),
            }
        })
        .collect()
}

impl Accepted {
    // Winding and intersection splitting depend only on the accepted sketch.
    // Orbiting and zooming need only project its existing region witnesses.
    fn outlines(&self) -> &Outlines {
        self.outlines.get_or_init(|| {
            let mut out = Outlines::new();
            for drawing in &self.presentations {
                for curve in drawing.curves() {
                    if let SketchGeometry::Text { at, text } = curve.geometry() {
                        let lines = text
                            .boundaries(curve.id(), *at)
                            .unwrap_or_default()
                            .into_iter()
                            .map(|(id, span)| (id, sample(span)))
                            .collect();
                        out.insert((drawing.sketch(), curve.id()), lines);
                    }
                }
            }
            out
        })
    }

    fn projected(&self, camera: &Camera) -> std::cell::Ref<'_, Profiles> {
        if self
            .projected
            .borrow()
            .as_ref()
            .is_none_or(|p| p.camera != *camera)
        {
            let drawings = self
                .presentations
                .iter()
                .filter(|drawing| !self.hidden_profiles.contains(&drawing.sketch()))
                .map(|drawing| {
                    let plane = drawing.plane();
                    let mut ends = std::collections::BTreeMap::<_, Vec<usize>>::new();
                    let strokes: Vec<_> = drawing
                        .curves()
                        .iter()
                        .flat_map(|c| {
                            if let Some(lines) = self.outlines().get(&(drawing.sketch(), c.id())) {
                                return lines
                                    .iter()
                                    .map(|(id, line)| {
                                        let points = line
                                            .iter()
                                            .filter_map(|&p| screen(camera, plane, p))
                                            .collect();
                                        (*id, points, c.is_construction())
                                    })
                                    .collect::<Vec<_>>();
                            }
                            let points = if let Some(spline) = c.spline() {
                                spline
                                    .polyline()
                                    .into_iter()
                                    .filter_map(|p| screen(camera, plane, p))
                                    .collect()
                            } else {
                                projected(camera, plane, c.geometry())
                            };
                            vec![(c.id(), points, c.is_construction())]
                        })
                        .enumerate()
                        .map(|(i, (id, points, construction))| {
                            if !construction && points.len() >= 2 {
                                for p in [points[0], points[points.len() - 1]] {
                                    let key = p.map(|a| (a * 1000.).round() as i64);
                                    ends.entry(key).or_default().push(i);
                                }
                            }
                            (id, points)
                        })
                        .collect();
                    Drawing {
                        id: drawing.sketch(),
                        loops: boundaries(ends, strokes.len()),
                        strokes,
                    }
                })
                .collect();
            *self.projected.borrow_mut() = Some(Profiles {
                camera: *camera,
                drawings,
            });
        }
        std::cell::Ref::map(self.projected.borrow(), |p| p.as_ref().expect("projected"))
    }

    pub(crate) fn pick(
        &self,
        camera: &Camera,
        at: Point,
        scale: f32,
    ) -> Option<(ObjectId, Option<StableEntityId>)> {
        let profiles = self.projected(camera);
        let mut line = None;
        let mut distance = f64::from(scale) * 5.;
        for drawing in &profiles.drawings {
            for (_, points) in &drawing.strokes {
                let d = curve_distance(points, at);
                if d <= distance {
                    distance = d;
                    line = Some((drawing.id, None));
                }
            }
        }
        line.or_else(|| {
            profiles
                .drawings
                .iter()
                .rev()
                .find_map(|d| d.region(at).map(|id| (d.id, Some(id))))
        })
    }

    pub(crate) fn highlight(
        &self,
        camera: &Camera,
        painter: &Painter,
        origin: Pos2,
        scale: f32,
        hot: Option<(ObjectId, Option<StableEntityId>)>,
    ) {
        for drawing in &self.projected(camera).drawings {
            let selected = hot.filter(|(id, _)| *id == drawing.id);
            let boundary = selected.and_then(|(_, witness)| witness).and_then(|id| {
                drawing
                    .loops
                    .iter()
                    .find(|indices| drawing.strokes[indices[0]].0 == id)
            });
            let window = |[x, y]: Point| origin + vec2(x as f32, y as f32) / scale;
            for (i, (_, points)) in drawing.strokes.iter().enumerate() {
                let stroke =
                    if selected.is_some() && boundary.is_none_or(|indices| indices.contains(&i)) {
                        Stroke::new(3., Color32::from_rgb(255, 187, 65))
                    } else {
                        Stroke::new(1.6, Color32::from_rgb(81, 194, 248))
                    };
                if let [point] = points.as_slice() {
                    painter.circle_filled(window(*point), 3., stroke.color);
                } else if points.len() > 1 {
                    painter.add(egui::Shape::line(
                        points.iter().copied().map(window).collect(),
                        stroke,
                    ));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::curve_fixtures::{Drawing as Fixture, curve, line, point};
    use crate::sessions::tests::tabs::Drawn;
    use crate::sketch_mode::tests::window::open;
    use ferritecad_document::SketchGeometry;

    #[test]
    fn lettering_pick_selects_one_glyph_and_leaves_the_counter_empty() {
        use ferritecad_document::{Expression, FontData, Sketch, SketchText};
        let text = SketchText::new(
            "OO",
            &FontData::ubuntu(),
            Expression::constant(10.).expect("height"),
            Expression::constant(0.).expect("angle"),
        )
        .expect("two letters");
        let letter = curve(SketchGeometry::Text {
            at: Point2::ORIGIN,
            text: Box::new(text),
        });
        let fixture = Fixture::new(vec![letter.clone()], false);
        let profile = ferritecad_eval::profile_from_sketch(
            &Sketch {
                plane: ObjectId::new(),
                curves: vec![letter],
                constraints: vec![],
            },
            fixture.sketch,
            ferritecad_kernel::SketchPlane::world_xy(),
        )
        .expect("profile validation")
        .profile
        .expect("closed letters");
        let w = open(&fixture.path, Drawn::Mock);
        let mut camera = Camera::new();
        camera.resize(1600, 900);
        camera
            .frame(([-1., -1., -1.], [22., 11., 1.]))
            .expect("bounds");
        assert!(camera.look_along([0., 0., 1.], [0., 1., 0.]));
        let drawings = &w.scene.sketches;
        let mut hits = vec![];
        for x in 0..220 {
            let at = camera
                .project_point([f64::from(x) / 10., 5., 0.])
                .expect("in front");
            if let Some((_, Some(id))) = drawings.pick(&camera, at, 1.) {
                hits.push(id);
            }
        }
        hits.dedup();
        assert_eq!(hits.len(), 2);
        for id in hits {
            let chosen = profile.select(&[id]).expect("outer witness");
            assert_eq!(chosen.regions().len(), 1);
            assert_eq!(chosen.inner().len(), 1);
        }
        assert_eq!(
            drawings.pick(
                &camera,
                camera.project_point([5., 5., 0.]).expect("inside first O"),
                1.
            ),
            None
        );
    }

    #[test]
    fn lines_regions_holes_and_islands_use_the_oblique_camera_at_both_scales() {
        let mut curves: Vec<_> = [(0., 10.), (0., 6.), (0., 2.), (16., 3.)]
            .into_iter()
            .map(|(x, radius)| {
                curve(SketchGeometry::Circle {
                    center: point(x, 0.),
                    radius,
                })
            })
            .collect();
        let mut guide = line([-15., -4.], [25., -4.]);
        guide.construction = true;
        curves.push(guide);
        let fixture = Fixture::new(curves, false);
        let w = open(&fixture.path, Drawn::Mock);
        let drawings = &w.scene.sketches;
        let mut camera = Camera::new();
        for scale in [1, 2] {
            camera.resize(1200 * scale, 900 * scale);
            camera
                .frame(([-12., -12., -1.], [20., 12., 1.]))
                .expect("bounds");
            assert!(camera.look_along([0.3, 0.5, 1.], [0., 1., 0.]));
            let hit = |x| {
                drawings.pick(
                    &camera,
                    camera.project_point([x, 0., 0.]).expect("in front"),
                    scale as f32,
                )
            };
            for (x, i) in [(0., 2), (8., 0), (16., 3)] {
                let expected = drawings.presentations[0].curves()[i].id();
                assert_eq!(hit(x), Some((fixture.sketch, Some(expected))));
            }
            assert_eq!(hit(4.), None);
            assert_eq!(hit(12.), None);
            assert_eq!(hit(10.), Some((fixture.sketch, None)));
        }
    }
}
