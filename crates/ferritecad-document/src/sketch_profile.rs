// SPDX-License-Identifier: MIT
//! A profile expands to ordinary sketch entities. No new stored shape.
use crate::{
    Expression, LineSide, Point2, SketchConstraint, SketchConstraintRule as Rule, SketchCurve,
    SketchGeometry as G, SketchPointRef as P,
    SketchPointSelector::{Center, End, Start},
    SketchSegmentRef, SketchTangency,
};
use ferritecad_types::{CadError, Result, StableEntityId as Id};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// Geometry and editable rules to insert together as one sketch step.
#[derive(Debug, Default)]
pub struct SketchProfile {
    pub curves: Vec<SketchCurve>,
    pub constraints: Vec<SketchConstraint>,
}

fn polar(center: Point2, radius: f64, angle: f64) -> Result<Point2> {
    Point2::new(
        center.x + radius * angle.cos(),
        center.y + radius * angle.sin(),
    )
}

fn segment(id: Id) -> SketchSegmentRef {
    SketchSegmentRef::new(P::new(id, Start), P::new(id, End))
}

fn direction(from: Point2, to: Point2) -> Result<(f64, f64)> {
    let dx = to.x - from.x;
    let dy = to.y - from.y;
    let distance = dx.hypot(dy);
    if !distance.is_finite() || distance <= 0. {
        return Err(CadError::input("Choose two distinct points."));
    }
    Ok((distance, dy.atan2(dx)))
}

impl SketchProfile {
    fn add(&mut self, geometry: G, construction: bool) -> Id {
        let id = Id::new();
        self.curves.push(SketchCurve {
            id,
            geometry,
            construction,
            projection: None,
        });
        id
    }

    fn constrain(&mut self, rule: Rule) {
        self.constraints.push(SketchConstraint {
            id: Id::new(),
            rule,
        });
    }

    /// Straight slot between end centres. Width is the full distance between sides.
    pub fn slot(first: Point2, second: Point2, width: f64) -> Result<Self> {
        let (length, angle) = direction(first, second)?;
        let radius = width / 2.;
        if !radius.is_finite() || radius <= 0. {
            return Err(CadError::input("Enter a positive slot width."));
        }
        let mut profile = Self::default();
        let mut sides = Vec::new();
        let mut caps = Vec::new();
        for (a, b, start_angle) in [
            (first, second, angle - FRAC_PI_2),
            (second, first, angle + FRAC_PI_2),
        ] {
            sides.push(profile.add(
                G::Line {
                    start: polar(a, radius, start_angle)?,
                    end: polar(b, radius, start_angle)?,
                },
                false,
            ));
            caps.push(profile.add(
                G::Arc {
                    center: b,
                    radius,
                    start_angle,
                    end_angle: start_angle + PI,
                },
                false,
            ));
        }
        for i in 0..2 {
            for (a, b) in [(sides[i], caps[i]), (caps[i], sides[1 - i])] {
                profile.constrain(Rule::Tangent(SketchTangency::Ends {
                    a: P::new(a, End),
                    b: P::new(b, Start),
                }));
            }
        }
        // The common tangents are parallel, hence both caps have equal radii.
        profile.constrain(Rule::Parallel {
            a: segment(sides[0]),
            b: segment(sides[1]),
        });
        profile.constrain(Rule::Distance {
            a: P::new(caps[1], Center),
            b: P::new(caps[0], Center),
            distance: Expression::constant(length)?,
        });
        profile.constrain(Rule::PointLineDistance {
            point: P::new(sides[1], Start),
            line: sides[0],
            side: LineSide::Left,
            distance: Expression::constant(width)?,
        });
        Ok(profile)
    }

    /// An inscribed polygon starts at the picked vertex. For a circumscribed
    /// polygon the picked point is the midpoint of the first side.
    pub fn polygon(center: Point2, point: Point2, sides: u8, circumscribed: bool) -> Result<Self> {
        if sides < 3 {
            return Err(CadError::input("A polygon needs at least three sides."));
        }
        let (size, direction) = direction(center, point)?;
        let step = TAU / f64::from(sides);
        let (radius, angle) = if circumscribed {
            (size / (step / 2.).cos(), direction - step / 2.)
        } else {
            (size, direction)
        };
        let vertices = (0..sides)
            .map(|i| polar(center, radius, angle + step * f64::from(i)))
            .collect::<Result<Vec<_>>>()?;
        let mut profile = Self::default();
        let edges = vertices
            .iter()
            .enumerate()
            .map(|(i, &start)| {
                profile.add(
                    G::Line {
                        start,
                        end: vertices[(i + 1) % vertices.len()],
                    },
                    false,
                )
            })
            .collect::<Vec<_>>();
        // Equal chords of one construction circle keep the polygon regular.
        let circle = profile.add(G::Circle { center, radius }, true);
        for (i, &edge) in edges.iter().enumerate() {
            let vertex = P::new(edge, Start);
            profile.constrain(Rule::Coincident {
                a: P::new(edge, End),
                b: P::new(edges[(i + 1) % edges.len()], Start),
            });
            profile.constrain(Rule::PointOnCurve {
                point: vertex,
                curve: circle,
            });
            if i > 0 {
                profile.constrain(Rule::EqualLength {
                    a: segment(edges[0]),
                    b: segment(edge),
                });
            }
        }
        profile.constrain(if circumscribed {
            Rule::PointLineDistance {
                point: P::new(circle, Center),
                line: edges[0],
                side: LineSide::Left,
                distance: Expression::constant(size)?,
            }
        } else {
            Rule::Radius {
                curve: circle,
                radius: Expression::constant(size)?,
            }
        });
        Ok(profile)
    }
}

/// Placement geometry shared by preview and insertion. Only the resulting
/// ordinary lines, construction point and constraints go into a sketch.
#[derive(Debug, Clone, Copy)]
pub struct SketchRectangle {
    corners: [Point2; 4],
    center: Option<Point2>,
    rotated: bool,
}

impl SketchRectangle {
    pub fn corners(first: Point2, opposite: Point2) -> Self {
        Self {
            corners: [
                first,
                Point2 {
                    x: opposite.x,
                    y: first.y,
                },
                opposite,
                Point2 {
                    x: first.x,
                    y: opposite.y,
                },
            ],
            center: None,
            rotated: false,
        }
    }

    pub fn centered(center: Point2, corner: Point2) -> Self {
        let first = Point2 {
            x: center.x - (corner.x - center.x),
            y: center.y - (corner.y - center.y),
        };
        Self {
            center: Some(center),
            ..Self::corners(first, corner)
        }
    }

    /// The perpendicular projection of the third point determines the
    /// signed height. The second point remains an exact corner.
    pub fn three_points(first: Point2, end: Point2, third: Point2) -> Result<Self> {
        let height = Self::height(first, end, third)?;
        Self::from_side(first, end, height)
    }

    pub fn height(first: Point2, end: Point2, third: Point2) -> Result<f64> {
        let (width, _) = direction(first, end)?;
        Ok((third.y - first.y) * ((end.x - first.x) / width)
            - (third.x - first.x) * ((end.y - first.y) / width))
    }

    pub fn from_side(first: Point2, end: Point2, height: f64) -> Result<Self> {
        let (width, _) = direction(first, end)?;
        let x = -(end.y - first.y) / width * height;
        let y = (end.x - first.x) / width * height;
        let shift = |p: Point2| Point2::new(p.x + x, p.y + y);
        Ok(Self {
            corners: [first, end, shift(end)?, shift(first)?],
            center: None,
            rotated: true,
        })
    }

    pub fn sides(&self) -> [G; 4] {
        std::array::from_fn(|i| G::Line {
            start: self.corners[i],
            end: self.corners[(i + 1) % 4],
        })
    }

    pub fn profile(&self, sizes: Option<[Expression; 2]>) -> Result<SketchProfile> {
        for (i, p) in self.corners.iter().enumerate() {
            let q = self.corners[(i + 1) % 4];
            let length = (p.x - q.x).hypot(p.y - q.y);
            if !length.is_finite() || length <= 1e-9 {
                return Err(CadError::input(
                    "Choose a rectangle with nonzero width and height.",
                ));
            }
        }
        let mut profile = SketchProfile::default();
        let ids = self.sides().map(|side| profile.add(side, false));
        if let Some(at) = self.center {
            let id = profile.add(G::Point { at }, true);
            profile.constrain(Rule::Midpoint {
                point: P::new(id, crate::SketchPointSelector::At),
                segment: SketchSegmentRef::new(P::new(ids[0], Start), P::new(ids[2], Start)),
            });
        }
        for (i, id) in ids.into_iter().enumerate() {
            let (a, b) = (P::new(id, Start), P::new(id, End));
            let next = ids[(i + 1) % 4];
            profile.constrain(Rule::Coincident {
                a: b,
                b: P::new(next, Start),
            });
            if self.rotated {
                // Three right angles and closure imply the fourth.
                if i < 3 {
                    profile.constrain(Rule::Perpendicular {
                        a: segment(id),
                        b: segment(next),
                    });
                }
            } else if i % 2 == 0 {
                profile.constrain(Rule::Horizontal { a, b });
            } else {
                profile.constrain(Rule::Vertical { a, b });
            }
        }
        if let Some(sizes) = sizes {
            for (id, distance) in ids.into_iter().zip(sizes) {
                profile.constrain(Rule::Distance {
                    a: P::new(id, Start),
                    b: P::new(id, End),
                    distance,
                });
            }
        }
        Ok(profile)
    }
}

#[cfg(test)]
mod rectangle_tests {
    use super::*;
    #[test]
    fn center_reflects_the_opposite_corner_and_keeps_a_construction_point() -> Result<()> {
        let center = Point2::new(4., -5.)?;
        let r = SketchRectangle::centered(center, Point2::new(14., -12.)?);
        assert_eq!(r.corners[0], Point2::new(-6., 2.)?);
        let profile = r.profile(None)?;
        assert_eq!(profile.curves.len(), 5);
        assert!(profile.curves[4].construction);
        assert_eq!(profile.curves[4].geometry, G::Point { at: center });
        assert!(matches!(profile.constraints[0].rule, Rule::Midpoint { .. }));
        Ok(())
    }

    #[test]
    fn three_points_use_the_normal_component_and_three_independent_right_angles() -> Result<()> {
        let a = Point2::new(0., 0.)?;
        let b = Point2::new(3., 4.)?;
        let p = Point2::new(14., 2.)?;
        let r = SketchRectangle::three_points(a, b, p)?;
        assert!((r.corners[3].x - 8.).abs() < 1e-12 && (r.corners[3].y + 6.).abs() < 1e-12);
        let profile = r.profile(None)?;
        assert_eq!(
            profile
                .constraints
                .iter()
                .filter(|c| matches!(c.rule, Rule::Perpendicular { .. }))
                .count(),
            3
        );
        assert!(SketchRectangle::three_points(a, a, p).is_err());
        assert!(
            SketchRectangle::three_points(a, b, b)?
                .profile(None)
                .is_err()
        );
        Ok(())
    }
}
