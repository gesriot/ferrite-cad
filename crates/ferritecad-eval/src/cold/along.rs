// SPDX-License-Identifier: MIT
//! Locate stations by physical length. The preview and accepted operation
//! share this calculation, including the transport along spatial bends.
use super::*;
use ferritecad_document::{CurvePattern, DatumReference, Point2, SketchGeometry as G};
use ferritecad_kernel::{Ellipse, PathRun, PlanarPoint as P, SketchPlane};
use ferritecad_types::{Point3, Transform, Vec3};
use std::f64::consts::FRAC_PI_2;

#[derive(Clone, Debug)]
pub struct CurveStation {
    pub index: u16,
    pub distance: f64,
    pub point: Point3,
    pub tangent: Vec3,
    pub placement: Transform,
    pub skipped: bool,
}

#[derive(Clone, Copy)]
enum Span {
    Line(P, P),
    Conic(Ellipse),
    Cubic([Point2; 4]),
}

impl Span {
    fn sample(self, t: f64) -> (P, P) {
        match self {
            Self::Line(a, b) => {
                let d = P {
                    x: b.x - a.x,
                    y: b.y - a.y,
                };
                (
                    P {
                        x: a.x + t * d.x,
                        y: a.y + t * d.y,
                    },
                    d,
                )
            }
            Self::Conic(e) => {
                let [a, b] = e.span();
                let angle = a + (b - a) * t;
                let d = e.vector(angle + FRAC_PI_2);
                (
                    e.point(angle),
                    P {
                        x: (b - a) * d.x,
                        y: (b - a) * d.y,
                    },
                )
            }
            Self::Cubic([a, b, c, d]) => {
                let u = 1. - t;
                let coordinate = |a, b, c, d| {
                    (
                        u * u * u * a + 3. * t * u * u * b + 3. * u * t * t * c + t * t * t * d,
                        3. * (u * u * (b - a) + 2. * u * t * (c - b) + t * t * (d - c)),
                    )
                };
                let (x, dx) = coordinate(a.x, b.x, c.x, d.x);
                let (y, dy) = coordinate(a.y, b.y, c.y, d.y);
                (P { x, y }, P { x: dx, y: dy })
            }
        }
    }

    // Eight-point Gauss quadrature with interval bisection for eccentric
    // ellipses and cubics with locally very small speed.
    fn integral(self, lo: f64, hi: f64) -> f64 {
        let mid = lo.midpoint(hi);
        let r = (hi - lo) * 0.5;
        let speed = |t| {
            let (_, v) = self.sample(t);
            v.x.hypot(v.y)
        };
        r * [
            (0.1834346424956498, 0.362683783378362),
            (0.525532409916329, 0.3137066458778873),
            (0.7966664774136267, 0.2223810344533745),
            (0.9602898564975363, 0.1012285362903763),
        ]
        .into_iter()
        .map(|(x, w)| w * (speed(mid - r * x) + speed(mid + r * x)))
        .sum::<f64>()
    }
    fn refine(self, lo: f64, hi: f64, whole: f64, depth: u8) -> f64 {
        let mid = lo.midpoint(hi);
        let a = self.integral(lo, mid);
        let b = self.integral(mid, hi);
        if depth == 0 || !whole.is_finite() || (whole - a - b).abs() < 1e-11 + 1e-14 * whole {
            a + b
        } else {
            self.refine(lo, mid, a, depth - 1) + self.refine(mid, hi, b, depth - 1)
        }
    }
    fn length(self, t: f64) -> f64 {
        match self {
            Self::Line(a, b) => (b.x - a.x).hypot(b.y - a.y) * t,
            Self::Conic(e) if e.a == e.b => {
                let [a, b] = e.span();
                (b - a).abs() * e.a * t
            }
            _ => self.refine(0., t, self.integral(0., t), 22),
        }
    }
    fn at(self, s: f64, length: f64) -> (P, P) {
        let (mut lo, mut hi) = (0., 1.);
        let mut t = (s / length).clamp(0., 1.);
        for _ in 0..54 {
            let err = self.length(t) - s;
            if err.abs() < 1e-10 {
                break;
            }
            if err < 0. {
                lo = t;
            } else {
                hi = t;
            }
            let (_, v) = self.sample(t);
            let step = t - err / v.x.hypot(v.y);
            t = if step > lo && step < hi {
                step
            } else {
                lo.midpoint(hi)
            };
        }
        self.sample(t)
    }
}

fn spans(c: &crate::PresentedCurve) -> Result<(Vec<Span>, bool)> {
    let p = |p: Point2| P { x: p.x, y: p.y };
    let circle = |center, radius, trim| {
        Span::Conic(Ellipse {
            center: p(center),
            a: radius,
            b: radius,
            angle: 0.,
            trim,
        })
    };
    Ok(match *c.geometry() {
        G::Line { start, end } => (vec![Span::Line(p(start), p(end))], false),
        G::Circle { center, radius } => (vec![circle(center, radius, None)], true),
        G::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => (
            vec![circle(center, radius, Some([start_angle, end_angle]))],
            false,
        ),
        G::Ellipse { trim, .. } => (
            vec![Span::Conic(c.geometry().ellipse().expect("ellipse"))],
            trim.is_none(),
        ),
        G::Bezier { poles } => (vec![Span::Cubic(poles)], false),
        G::Spline { closed, .. } => {
            let spline = c
                .spline()
                .ok_or_else(|| CadError::input("The spline has no solved spans."))?;
            (
                spline.spans.iter().copied().map(Span::Cubic).collect(),
                closed,
            )
        }
        _ => {
            return Err(CadError::input(
                "Choose a line, arc, circle, ellipse or spline.",
            ));
        }
    })
}

fn planar(
    plane: SketchPlane,
    spans: &[(Span, f64)],
    mut s: f64,
    sign: f64,
) -> Result<(Point3, Vec3)> {
    for &(span, len) in spans {
        if s <= len + 1e-9 {
            let (point, d) = span.at(s, len);
            let (x, y) = (plane.x_axis(), plane.y_axis());
            let component = |u, v| sign * (u * d.x + v * d.y);
            let tangent = Vec3::new(
                component(x.x, y.x),
                component(x.y, y.y),
                component(x.z, y.z),
            )?
            .normalized()?;
            return Ok((plane.to_model(point)?, tangent));
        }
        s -= len;
    }
    Err(CadError::input(
        "The station is past the end of the sketch curve.",
    ))
}

fn spatial(runs: &[PathRun], mut s: f64) -> Result<(Point3, Vec3, Transform)> {
    let mut rotation = Transform::IDENTITY;
    for r in runs {
        let len = r.length();
        let t = (s / len).clamp(0., 1.);
        if let Some(b) = r.bend {
            rotation = rotation.then(&Transform::from_rotation(b.axis, b.angle * t)?)?;
        }
        if s <= len + 1e-9 {
            let direction = rotation.apply_to_vector(super::pipe::tangent(&runs[0], false)?)?;
            return Ok((r.at(t)?, direction, rotation));
        }
        s -= len;
    }
    Err(CadError::input(
        "The station is past the end of the edge chain.",
    ))
}

fn distances(c: &CurvePattern, total: f64, closed: bool, tol: f64) -> Result<Vec<f64>> {
    let offset = c.offset_mm.value();
    let remaining = total - offset;
    if !total.is_finite() || remaining <= tol || offset < 0. {
        return Err(CadError::input(
            "Start offset must be smaller than the path length.",
        ));
    }
    let count = c.count.as_ref().map(|n| n.value());
    let pitch = match (&c.spacing_mm, count) {
        (Some(s), _) => s.value(),
        (None, Some(n)) => remaining / if closed { n } else { n - 1. },
        _ => return Err(CadError::input("Supply a count or spacing.")),
    };
    if pitch <= tol || !pitch.is_finite() {
        return Err(CadError::input("Increase the curve spacing."));
    }
    let n = count
        .unwrap_or_else(|| 1. + ((remaining + if closed { -tol } else { tol }) / pitch).floor());
    if !(2.0..=1000.).contains(&n) || n.fract() != 0. {
        return Err(CadError::input("Choose spacing for 2 to 1000 instances."));
    }
    let mut out = vec![0.];
    for index in 1..n as u16 {
        let s = offset + f64::from(index) * pitch;
        if closed && (s - total).abs() <= tol {
            break;
        }
        if s > total + tol {
            return Err(CadError::input("Reduce count or spacing to fit the curve."));
        }
        out.push(s.min(total));
    }
    if (1..out.len()).all(|k| c.skipped.contains(&(k as u16))) {
        return Err(CadError::input(
            "Keep at least one copy away from the original.",
        ));
    }
    Ok(out)
}

impl RebuildResult {
    pub fn curve_stations(&self, id: ObjectId) -> Option<&[CurveStation]> {
        self.stations.get(&id).map(Vec::as_slice)
    }

    pub fn preview_curve(
        &self,
        id: ObjectId,
        c: &CurvePattern,
        kernel: &mut (impl GeometryKernel + ?Sized),
        context: &OperationContext,
    ) -> Result<Vec<CurveStation>> {
        let tol = context.tolerance().linear();
        let mut result = Vec::new();
        let mut push = |s, point: Point3, tangent, rotation: Transform| -> Result<()> {
            context.check_cancelled()?;
            let index = result.len() as u16;
            let rotation = if c.tangent {
                rotation
            } else {
                Transform::IDENTITY
            };
            let origin = result
                .first()
                .map_or(point, |seed: &CurveStation| seed.point);
            let p = rotation.apply_to_point(origin)?;
            let shift = Transform::from_translation(Vec3::new(
                point.x - p.x,
                point.y - p.y,
                point.z - p.z,
            )?)?;
            result.push(CurveStation {
                index,
                distance: s,
                point,
                tangent,
                placement: rotation.then(&shift)?,
                skipped: c.skipped.contains(&index),
            });
            Ok(())
        };
        if let DatumReference::Curve { sketch, curve } = c.path {
            let drawing = self
                .sketch_presentation(sketch)
                .ok_or_else(|| CadError::input("The path sketch is missing."))?;
            let selected = drawing
                .curves()
                .iter()
                .find(|v| v.id() == curve)
                .ok_or_else(|| CadError::input("The selected curve is missing."))?;
            let (segments, closed) = spans(selected)?;
            let spans = segments
                .into_iter()
                .map(|span| (span, span.length(1.)))
                .collect::<Vec<_>>();
            let total = spans.iter().map(|(_, len)| len).sum();
            let sign = if c.reversed { -1. } else { 1. };
            let plane = drawing.plane();
            let mut initial = None;
            for s in distances(c, total, closed, tol)? {
                let (p, v) = planar(plane, &spans, if c.reversed { total - s } else { s }, sign)?;
                let u = *initial.get_or_insert(v);
                let n = plane.normal();
                let angle = n.dot(u.cross(v)?).atan2(u.dot(v));
                push(s, p, v, Transform::from_rotation(n, angle)?)?;
            }
        } else {
            let (runs, closed) = super::pipe::chain(id, c.path, c.reversed, self, kernel, context)?;
            let total = runs.iter().map(PathRun::length).sum();
            for s in distances(c, total, closed, tol)? {
                let (point, tangent, rotation) = spatial(&runs, s)?;
                push(s, point, tangent, rotation)?;
            }
        }
        Ok(result)
    }
}
