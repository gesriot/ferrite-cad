// SPDX-License-Identifier: MIT
//! Perpendicular dimension geometry in the solved sketch plane.
use super::rules::{Selection, position};
use ferritecad_document::{
    Expression, LineSide, Point2, SketchConstraintRule as Rule, SketchCurve, SketchGeometry,
    SketchPointRef, SketchPointSelector,
};
use ferritecad_types::{StableEntityId, Tolerance};

pub(super) const ZERO: &str =
    "Distance must be positive. For zero use Point on curve or Collinear.";
const PICK: &str = "Select a point and a separate line or two parallel lines.";

struct Line {
    start: Point2,
    end: Point2,
    unit: [f64; 2],
    length: f64,
}

impl Line {
    fn get(curves: &[SketchCurve], id: StableEntityId) -> Result<Self, &'static str> {
        let SketchGeometry::Line { start, end } =
            curves.iter().find(|c| c.id == id).ok_or(PICK)?.geometry
        else {
            return Err(PICK);
        };
        let (x, y) = (end.x - start.x, end.y - start.y);
        let length = x.hypot(y);
        if length == 0. {
            return Err("Select a line of nonzero length.");
        }
        Ok(Self {
            start,
            end,
            unit: [x / length, y / length],
            length,
        })
    }

    fn distance(&self, p: Point2) -> f64 {
        self.unit[0] * (p.y - self.start.y) - self.unit[1] * (p.x - self.start.x)
    }
}

pub(super) fn measure(curves: &[SketchCurve], selection: &[Selection]) -> Result<Rule, String> {
    use Selection::{Curve, Point};
    let (point, line) = match *selection {
        [Point(p), Curve(id)] | [Curve(id), Point(p)] if p.curve != id => (p, id),
        [Curve(a), Curve(b)] if a != b => {
            let [x, y] = Line::get(curves, a)?.unit;
            let [u, v] = Line::get(curves, b)?.unit;
            if (x * v - y * u).abs() > Tolerance::default().angular() {
                return Err(PICK.into());
            }
            (SketchPointRef::new(b, SketchPointSelector::Start), a)
        }
        _ => return Err(PICK.into()),
    };
    let d = Line::get(curves, line)?.distance(position(curves, point).ok_or(PICK)?);
    if d.abs() <= Tolerance::default().linear() {
        return Err(ZERO.into());
    }
    Ok(Rule::PointLineDistance {
        point,
        line,
        side: if d > 0. {
            LineSide::Left
        } else {
            LineSide::Right
        },
        distance: Expression::constant(d.abs()).map_err(|e| e.to_string())?,
    })
}

pub(super) struct Span {
    pub point: Point2,
    pub foot: Point2,
    pub extension: Option<Point2>,
}

pub(super) fn span(curves: &[SketchCurve], rule: &Rule) -> Option<Span> {
    let ferritecad_document::ReferenceDimension::PointLineDistance { point, line } =
        rule.measurement()?
    else {
        return None;
    };
    let p = position(curves, point)?;
    let line = Line::get(curves, line).ok()?;
    let [x, y] = line.unit;
    let t = (p.x - line.start.x) * x + (p.y - line.start.y) * y;
    let foot = Point2 {
        x: line.start.x + t * x,
        y: line.start.y + t * y,
    };
    let extension = if t < 0. {
        Some(line.start)
    } else if t > line.length {
        Some(line.end)
    } else {
        None
    };
    Some(Span {
        point: p,
        foot,
        extension,
    })
}
