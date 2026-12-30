// SPDX-License-Identifier: MIT
//! Locate a repair in solved sketch coordinates, independently of traversal order.
use crate::convert::{JOIN_TOLERANCE, segment_geometry};
use ferritecad_document::{Point2, SketchCurve, SketchGeometry, SketchUnits};
use ferritecad_kernel::{PlanarPoint, SegmentGeometry};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ProfileMark {
    Gap(Point2, Point2),
    Branch(Point2),
    Intersection(Point2),
}

fn point(p: PlanarPoint) -> Point2 {
    Point2 { x: p.x, y: p.y }
}

impl ProfileMark {
    pub fn label(self, units: SketchUnits) -> String {
        match self {
            Self::Gap(a, b) => {
                format!("Open ends · {}", units.length((a.x - b.x).hypot(a.y - b.y)))
            }
            Self::Branch(_) => "Extra branch · trim the tail".into(),
            Self::Intersection(_) => "Intersection · trim or separate the lines".into(),
        }
    }

    pub fn points(self) -> (Point2, Point2) {
        match self {
            Self::Gap(a, b) => (a, b),
            Self::Branch(p) | Self::Intersection(p) => (p, p),
        }
    }

    /// Keep a pair on the same connected chain even when a neighbouring
    /// contour has a closer end. Ignore construction guides and drill points.
    pub fn locate(curves: &[SketchCurve]) -> Option<Self> {
        let mut ends = Vec::new();
        let mut lines = Vec::new();
        for curve in curves.iter().filter(|c| c.bounds_profile()) {
            match &curve.geometry {
                SketchGeometry::Spline {
                    points,
                    closed: false,
                } => {
                    ends.extend([points.first()?.at, points.last()?.at]);
                }
                SketchGeometry::Bezier { .. }
                | SketchGeometry::Line { .. }
                | SketchGeometry::Arc { .. } => {
                    let g = segment_geometry(curve).ok()?;
                    let (a, b) = (g.start().ok()?, g.end().ok()?);
                    ends.extend([point(a), point(b)]);
                    if matches!(g, SegmentGeometry::Line { .. }) {
                        lines.push((a.x.min(b.x), a.x.max(b.x), g));
                    }
                }
                _ => {}
            }
        }
        let close = |a: Point2, b: Point2| {
            (a.x - b.x).abs() <= JOIN_TOLERANCE && (a.y - b.y).abs() <= JOIN_TOLERANCE
        };
        let mut indices: Vec<_> = (0..ends.len()).collect();
        indices.sort_by(|&i, &j| ends[i].x.total_cmp(&ends[j].x));
        let mut joint = vec![None; ends.len()];
        for (pos, &i) in indices.iter().enumerate() {
            for &j in &indices[pos + 1..] {
                if ends[j].x - ends[i].x > JOIN_TOLERANCE {
                    break;
                }
                if close(ends[i], ends[j]) {
                    if joint[i].is_some() || joint[j].is_some() {
                        return Some(Self::Branch(ends[i]));
                    }
                    joint[i] = Some(j);
                    joint[j] = Some(i);
                }
            }
        }

        // A T junction can land in the middle of an edge. In that case
        // there are no three coincident endpoints to reveal the tail.
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (pos, (_, right, a)) in lines.iter().enumerate() {
            for (left, _, b) in &lines[pos + 1..] {
                if left - right > JOIN_TOLERANCE {
                    break;
                }
                let (hits, overlap) = crate::regions::intersections(a, b);
                for hit in hits {
                    let p = point(hit);
                    let endpoint = |g: &SegmentGeometry| {
                        [g.start(), g.end()]
                            .into_iter()
                            .flatten()
                            .any(|e| close(point(e), p))
                    };
                    match (endpoint(a), endpoint(b)) {
                        (true, true) if !overlap => {}
                        (false, false) => return Some(Self::Intersection(p)),
                        _ => return Some(Self::Branch(p)),
                    }
                }
            }
        }

        // Neighbours 2k and 2k+1 are the two ends of the same curve.
        let first = joint.iter().position(Option::is_none)?;
        let mut last = first ^ 1;
        while let Some(next) = joint[last] {
            last = next ^ 1;
        }
        Some(Self::Gap(ends[first], ends[last]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferritecad_types::StableEntityId;
    fn line(a: Point2, b: Point2) -> SketchCurve {
        SketchCurve {
            id: StableEntityId::new(),
            construction: false,
            projection: None,
            geometry: SketchGeometry::Line { start: a, end: b },
        }
    }
    fn p(x: f64, y: f64) -> Point2 {
        Point2 { x, y }
    }
    fn square(x: f64, gap: f64) -> Vec<SketchCurve> {
        let (a, b, c, d) = (p(x, 0.), p(x + 5., 0.), p(x + 5., 5.), p(x, 5.));
        vec![line(c, b), line(a, b), line(c, d), line(p(x, gap), d)]
    }
    #[test]
    fn both_free_ends_belong_to_the_broken_contour_even_with_reversed_lines() {
        for gap in [0.001, 1.] {
            let mut curves = square(0., 0.);
            assert_eq!(ProfileMark::locate(&curves), None);
            curves.extend(square(20., gap));
            let mark = ProfileMark::locate(&curves).expect("gap");
            assert_eq!(mark, ProfileMark::Gap(p(20., 0.), p(20., gap)));
            assert_eq!(
                mark.label(Default::default()),
                format!("Open ends · {gap} mm")
            );
        }
    }
    #[test]
    fn mark_tail_at_joint_or_edge_and_crossing_at_the_intersection() {
        for y in [0., 2.] {
            let mut curves = square(0., 0.);
            curves.push(line(p(0., y), p(-1., y)));
            assert_eq!(
                ProfileMark::locate(&curves),
                Some(ProfileMark::Branch(p(0., y)))
            );
            curves.last_mut().expect("tail").construction = true;
            assert_eq!(ProfileMark::locate(&curves), None);
        }
        assert_eq!(
            ProfileMark::locate(&[line(p(0., 0.), p(6., 3.)), line(p(2., 3.), p(2., 0.))]),
            Some(ProfileMark::Intersection(p(2., 1.)))
        );
    }
}
