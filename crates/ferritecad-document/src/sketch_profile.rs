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
