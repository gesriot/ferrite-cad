// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::{ProjectionAngle, SectionView};

fn frame(cut: SectionView, model: &Model, scale: f64) -> Bounds {
    let b = layout::bounds(model);
    let half = sub(b.1, b.0).map(|d| d * scale / 2.);
    Bounds(sub(cut.center, half), step(cut.center, half, 1.))
}

// Clip parallel strokes to each body's material. Count only the lower
// endpoint at a vertex so a tangent contributes an even pair of hits.
fn hatch(edges: &[[P; 2]], spacing: f64) -> Vec<Ink> {
    let mut result = vec![];
    let level = |p: P| p[0] + p[1];
    let range = Bounds::of(edges.iter().flatten().copied());
    let mut k = level(range.0) + spacing * 0.5;
    while k < level(range.1) {
        let mut hits = vec![];
        for &[a, b] in edges {
            let (l, r) = (level(a), level(b));
            if (l <= k) != (r <= k) {
                hits.push(step(a, sub(b, a), (k - l) / (r - l)));
            }
        }
        hits.sort_by(|a, b| a[0].total_cmp(&b[0]));
        for pair in hits.as_chunks::<2>().0 {
            if norm(sub(pair[1], pair[0])) > 1e-7 {
                result.push(Ink::line(pair[0], pair[1]));
            }
        }
        k += spacing;
    }
    result
}

impl Sheet {
    pub fn section_area(&self) -> f64 {
        self.model.profiles.iter().map(|p| p.area).sum()
    }
    pub fn cut_at(&self, source: View, vertical: bool, at: P) -> Option<SectionView> {
        let location = self.plan.views.iter().find(|p| p.view == source)?;
        let projection = self.drawing.views.iter().find(|v| v.view == source)?;
        let i = usize::from(!vertical);
        let offset =
            projection.midpoint[i] + (at[i] - location.center[i]) * [1., -1.][i] / location.scale;
        let cut = SectionView {
            source,
            vertical,
            offset,
            center: location.center,
        };
        cut.axis()?;
        Some(cut)
    }

    pub(super) fn section_bounds(&self) -> Option<Bounds> {
        Some(frame(
            self.plan.section?,
            &self.model,
            self.plan.views[0].scale,
        ))
    }
    pub(super) fn section_marks(&self, lines: &mut Vec<Ink>, labels: &mut Vec<Label>) {
        let Some(cut) = self.plan.section else { return };
        let scale = self.plan.views[0].scale;
        let mid = layout::bounds(&self.model).mid();
        let place = |[x, y]: P| step(cut.center, [x - mid[0], mid[1] - y], scale);
        for profile in &self.model.profiles {
            let edges: Vec<_> = profile
                .segments
                .iter()
                .map(|edge| edge.map(place))
                .collect();
            lines.extend(hatch(&edges, 3. * 2_f64.sqrt()));
            lines.extend(edges.into_iter().map(|[a, b]| Ink {
                width: 0.35,
                ..Ink::line(a, b)
            }));
        }
        let b = frame(cut, &self.model, scale);
        labels.push(Label::new([cut.center[0], b.1[1] + 6.], "A–A", 3.5));
        let v = self
            .drawing
            .views
            .iter()
            .find(|v| v.view == cut.source)
            .expect("cut view");
        let s = self
            .plan
            .views
            .iter()
            .find(|v| v.view == cut.source)
            .expect("source");
        let i = usize::from(!cut.vertical);
        let k = s.center[i] + (cut.offset - v.midpoint[i]) * s.scale * [1., -1.][i];
        let b = self.bounds[&cut.source];
        let mut a = b.0;
        let mut z = b.1;
        a[i] = k;
        z[i] = k;
        a[1 - i] -= 4.;
        z[1 - i] += 4.;
        lines.push(Ink {
            dash: &[8., 1., 1., 1.],
            width: 0.35,
            ..Ink::line(a, z)
        });
        let mut u = [0.; 2];
        // Look along -X, +Y or -Z, matching the section coordinates.
        u[i] = match (cut.source, cut.vertical) {
            (View::Right, true) | (View::Right | View::Front, false) => -1.,
            _ => 1.,
        };
        for tip in [a, z] {
            lines.push(Ink::line(tip, step(tip, u, 6.)));
            lines.push(Ink::arrow(tip, u));
            labels.push(Label::new(step(tip, u, 9.), "A", 3.));
        }
    }
}

/// The signs of ISO 5456-2, figures 4 and 7. The narrow end always points left.
/// The first angle puts the circles right of the cone, the third angle left.
pub(super) fn symbol(
    lines: &mut Vec<Ink>,
    labels: &mut Vec<Label>,
    [x, y]: P,
    angle: ProjectionAngle,
) {
    let first = angle == ProjectionAngle::First;
    let (cx, fx) = if first {
        (x + 17., x + 1.)
    } else {
        (x + 5., x + 11.)
    };
    for r in [2., 4.] {
        let point = |i: f64| {
            let t = i * std::f64::consts::TAU / 64.;
            [cx + r * t.cos(), y + r * t.sin()]
        };
        lines.push(Ink {
            points: (0..=64).map(|i| point(f64::from(i))).collect(),
            ..Ink::line([cx, y], [cx, y])
        });
    }
    lines.push(Ink {
        points: vec![
            [fx, y - 2.],
            [fx + 9., y - 4.],
            [fx + 9., y + 4.],
            [fx, y + 2.],
            [fx, y - 2.],
        ],
        ..Ink::line([fx, y], [fx, y])
    });
    for (a, b) in [([x, y], [x + 22., y]), ([cx, y - 4.8], [cx, y + 4.8])] {
        lines.push(Ink {
            dash: &[3., 0.6, 0.5, 0.6],
            ..Ink::line(a, b)
        });
    }
    labels.push(Label::new([x + 25., y], if first { "E" } else { "A" }, 3.));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_projection_sign_matches_the_standard() {
        for (angle, letter, circles_right) in [
            (ProjectionAngle::First, "E", true),
            (ProjectionAngle::Third, "A", false),
        ] {
            let (mut lines, mut labels) = (vec![], vec![]);
            symbol(&mut lines, &mut labels, [0., 0.], angle);
            assert_eq!(labels[0].text, letter);
            let cone = lines.iter().find(|l| l.points.len() == 5).expect("cone");
            let circle = lines.iter().find(|l| l.points.len() > 5).expect("circle");
            let half = |right: bool| {
                let xs = cone.points.iter().map(|p| p[0]);
                let end = xs.fold(None, |m: Option<f64>, x| {
                    Some(m.map_or(x, |m| if right { m.max(x) } else { m.min(x) }))
                });
                cone.points
                    .iter()
                    .filter(|p| Some(p[0]) == end)
                    .fold(0., |m: f64, p| m.max(p[1]))
            };
            assert!(half(false) < half(true), "the narrow end points left");
            assert_eq!(circle.points[0][0] > cone.points[1][0], circles_right);
        }
    }
    #[test]
    fn hatch_area_excludes_the_inner_loop() {
        let mut edges = vec![];
        for (lo, hi) in [(0., 20.), (5., 15.)] {
            let p = [[lo, lo], [hi, lo], [hi, hi], [lo, hi]];
            for i in 0..4 {
                edges.push([p[i], p[(i + 1) % 4]]);
            }
        }
        let strokes = hatch(&edges, 0.125);
        let area: f64 = strokes
            .iter()
            .map(|l| (l.points[1][0] - l.points[0][0]) * 0.125)
            .sum();
        assert!((area - 300.).abs() < 1e-7, "{area}");
    }
}
