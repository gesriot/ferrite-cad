// SPDX-License-Identifier: MIT
//! Document-defined cubic interpolation, independent of a modelling kernel.
mod tangent;
use crate::Point2 as P;
use ferritecad_types::{CadError, Result};

#[derive(Clone, Debug, PartialEq)]
pub struct CubicSpline {
    pub knots: Vec<f64>,
    pub poles: Vec<P>,
    /// The same curve in Bernstein form for subdivision and picking.
    pub spans: Vec<[P; 4]>,
}

fn add(a: P, t: f64, b: P) -> P {
    P {
        x: a.x + t * b.x,
        y: a.y + t * b.y,
    }
}
fn scale(t: f64, p: P) -> P {
    P {
        x: t * p.x,
        y: t * p.y,
    }
}

// Eliminate points 1..n-1 with the first second derivative
// unknown held aside. The extra column gives its coefficient in each
// solution. One final equation closes the cyclic system in linear time.
fn second(h: &[f64], slopes: &[P], closed: bool, [left, right]: [Option<P>; 2]) -> Vec<P> {
    let n = h.len();
    let mut m = vec![P::ORIGIN; n + 1];
    let mut z = vec![0.; n + 1];
    let mut upper = vec![0.; n + 1];
    z[0] = 1.;
    z[n] = 1.;
    // A clamped row reads 2h M0 + h M1 = 6 (slope - derivative).
    // A free end keeps its zero row solution. Only a cyclic fit uses z.
    if let Some(t) = left {
        m[0] = scale(3. / h[0], add(slopes[0], -1., t));
        upper[0] = 0.5;
    }
    for i in 1..n {
        let a = h[i - 1];
        let b = h[i];
        let pivot = 2. * (a + b) - a * upper[i - 1];
        upper[i] = b / pivot;
        let rhs = scale(6., add(slopes[i], -1., slopes[i - 1]));
        m[i] = scale(1. / pivot, add(rhs, -a, m[i - 1]));
        z[i] = -a * z[i - 1] / pivot;
    }
    if let Some(t) = right {
        let step = h[n - 1];
        let rhs = scale(6., add(t, -1., slopes[n - 1]));
        m[n] = scale(1. / (step * (2. - upper[n - 1])), add(rhs, -step, m[n - 1]));
    }
    for i in (usize::from(left.is_none())..n).rev() {
        m[i] = add(m[i], -upper[i], m[i + 1]);
        z[i] -= upper[i] * z[i + 1];
    }
    if closed {
        let a = h[n - 1];
        let b = h[0];
        let rhs = scale(6., add(slopes[0], -1., slopes[n - 1]));
        let first = scale(
            1. / (2. * (a + b) + a * z[n - 1] + b * z[1]),
            add(add(rhs, -a, m[n - 1]), -b, m[1]),
        );
        for (v, k) in m.iter_mut().zip(z) {
            *v = add(*v, k, first);
        }
    }
    m
}

pub(crate) fn bisect([a, b, c, d]: [P; 4]) -> [[P; 4]; 2] {
    let mid = |p, q| scale(0.5, add(p, 1., q));
    let (u, v, w) = (mid(a, b), mid(b, c), mid(c, d));
    let (l, r) = (mid(u, v), mid(v, w));
    let m = mid(l, r);
    [[a, u, l, m], [m, r, w, d]]
}

impl CubicSpline {
    /// Sample for drawing only. Every interpolation point is included
    /// exactly, including the repeated first point of a closed stroke.
    /// A small sketch fills the view like a large one, so the deviation
    /// stays within 1/10000 of the extent as well as within a micrometre.
    pub fn polyline(&self) -> Vec<P> {
        let extent = |axis: fn(&P) -> f64| {
            let (low, high) = self
                .poles
                .iter()
                .map(axis)
                .fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
            high - low
        };
        let tolerance = (extent(|p| p.x).hypot(extent(|p| p.y)) * 1e-4).clamp(1e-9, 1e-3);
        fn draw([a, b, c, d]: [P; 4], tol: f64, depth: u8, out: &mut Vec<P>) {
            // Compare with the straight chord in the same cubic basis.
            // The convex hull of the differences bounds the deviation.
            let near = |p: P, q: P| (p.x - q.x).hypot(p.y - q.y) <= tol;
            let chord = add(d, -1., a);
            if depth == 0 || (near(b, add(a, 1. / 3., chord)) && near(c, add(a, 2. / 3., chord))) {
                out.push(d);
                return;
            }
            let [left, right] = bisect([a, b, c, d]);
            draw(left, tol, depth - 1, out);
            draw(right, tol, depth - 1, out);
        }
        let mut out = Vec::new();
        if let Some(first) = self.spans.first() {
            out.push(first[0]);
        }
        for &span in &self.spans {
            draw(span, tolerance, 12, &mut out);
        }
        out
    }

    pub fn interpolate(points: &[P], closed: bool, eps: f64) -> Result<Self> {
        Self::fit(points, closed, eps, [None; 2])
    }

    fn fit(points: &[P], closed: bool, eps: f64, directions: [Option<P>; 2]) -> Result<Self> {
        if points.len() < 2 {
            return Err(CadError::input("a spline needs at least two points"));
        }
        if closed && points.len() < 3 {
            return Err(CadError::input(
                "a closed spline needs at least three points to avoid retracing itself",
            ));
        }
        let n = points.len() - usize::from(!closed);
        let mut knots = vec![0.];
        let mut h = Vec::with_capacity(n);
        let mut slopes = Vec::with_capacity(n);
        for i in 0..n {
            let d = add(points[(i + 1) % points.len()], -1., points[i]);
            let chord = (d.x * d.x + d.y * d.y).sqrt();
            if chord <= eps {
                return Err(CadError::input(
                    "neighbouring spline points must be distinct",
                ));
            }
            let next = knots[i] + chord.sqrt();
            if !next.is_finite() || next <= knots[i] {
                return Err(CadError::input("spline chord lengths are out of range"));
            }
            knots.push(next);
            let step = next - knots[i];
            h.push(step);
            slopes.push(scale(1. / step, d));
        }
        let ends = [0, 1].map(|end| {
            directions[end].map(|unit| {
                let v = slopes[end * (n - 1)];
                scale((v.x * v.x + v.y * v.y).sqrt(), unit)
            })
        });
        let m = second(&h, &slopes, closed, ends);
        let mut poles = vec![points[0]];
        let mut spans = Vec::with_capacity(n);
        for i in 0..n {
            let p = points[i];
            let q = points[(i + 1) % points.len()];
            let step = h[i];
            let start = add(slopes[i], -step / 6., add(m[i + 1], 2., m[i]));
            let end = add(slopes[i], step / 6., add(m[i], 2., m[i + 1]));
            let b = add(p, step / 3., start);
            let c = add(q, -step / 3., end);
            spans.push([p, b, c, q]);
            // The blossom at three successive knots, expanded about
            // the middle knot. The end knots have multiplicity four.
            poles.push(if i == 0 {
                b
            } else {
                add(
                    add(p, (step - h[i - 1]) / 3., start),
                    -step * h[i - 1] / 6.,
                    m[i],
                )
            });
            if i + 1 == n {
                poles.extend([c, q]);
            }
        }
        for p in poles.iter().chain(spans.iter().flatten()) {
            P::new(p.x, p.y)?;
        }
        Ok(Self {
            knots,
            poles,
            spans,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: P, b: P) {
        assert!((a.x - b.x).hypot(a.y - b.y) < 1e-9, "{a:?} vs {b:?}");
    }

    fn derivatives([a, b, c, d]: [P; 4], h: f64) -> [(P, P); 2] {
        let first = |u, v| scale(3. / h, add(v, -1., u));
        let second = |u, v, w| scale(6. / (h * h), add(add(u, -2., v), 1., w));
        [
            (first(a, b), second(a, b, c)),
            (first(c, d), second(b, c, d)),
        ]
    }

    #[test]
    fn every_point_is_interpolated_and_both_derivatives_join() -> Result<()> {
        let points = [
            P::ORIGIN,
            P { x: 2., y: 3. },
            P { x: 8., y: 1. },
            P { x: 4., y: -3. },
        ];
        for closed in [false, true] {
            let s = CubicSpline::interpolate(&points, closed, 1e-7)?;
            let derivative = |i: usize| derivatives(s.spans[i], s.knots[i + 1] - s.knots[i]);
            for (i, b) in s.spans.iter().enumerate() {
                assert_eq!(b[0], points[i]);
                assert_eq!(b[3], points[(i + 1) % points.len()]);
                let next = (i + 1) % s.spans.len();
                if next != 0 || closed {
                    near(derivative(i)[1].0, derivative(next)[0].0);
                    near(derivative(i)[1].1, derivative(next)[0].1);
                } else {
                    near(derivative(0)[0].1, P::ORIGIN);
                    near(derivative(i)[1].1, P::ORIGIN);
                }
            }
            let transform = |p: P| P {
                x: 12. + 0.6 * p.x - 0.8 * p.y,
                y: -9. + 0.8 * p.x + 0.6 * p.y,
            };
            let transformed = CubicSpline::interpolate(&points.map(transform), closed, 1e-7)?;
            for (&a, &b) in s.poles.iter().zip(&transformed.poles) {
                near(transform(a), b);
            }
        }
        Ok(())
    }

    #[test]
    fn increasing_circle_point_count_reduces_radial_error() -> Result<()> {
        let mut previous = 1.;
        for n in [4, 8, 16, 32, 64, 128] {
            let points: Vec<_> = (0..n)
                .map(|i| {
                    let (y, x) = (std::f64::consts::TAU * i as f64 / n as f64).sin_cos();
                    P {
                        x: 10. * x,
                        y: 10. * y,
                    }
                })
                .collect();
            let s = CubicSpline::interpolate(&points, true, 1e-7)?;
            let mut error = 0_f64;
            for &[a, b, c, d] in &s.spans {
                for j in 0..=1024 {
                    let t = j as f64 / 1024.;
                    let u = 1. - t;
                    let q = add(
                        add(
                            add(scale(u * u * u, a), 3. * u * u * t, b),
                            3. * u * t * t,
                            c,
                        ),
                        t * t * t,
                        d,
                    );
                    error = error.max((q.x.hypot(q.y) - 10.).abs());
                }
            }
            assert!(error < previous, "{n} points, {error} mm");
            previous = error;
        }
        assert!(previous < 2e-7);
        Ok(())
    }

    use crate::{
        EditChange, OffsetChain, Sketch, SketchConstraint, SketchConstraintRule as Rule,
        SketchCurve, SketchGeometry as G, SketchPointRef as Point, SketchPointSelector as At,
        SketchTangency, SplinePoint,
    };
    use ferritecad_types::{ObjectId, StableEntityId as Id};

    fn drawing() -> Sketch {
        let curve = |geometry| SketchCurve {
            projection: None,
            id: Id::new(),
            construction: false,
            geometry,
        };
        let line = |x| {
            curve(G::Line {
                start: P { x, y: -2. },
                end: P { x, y: 2. },
            })
        };
        let points = [(0., 0.), (2., 1.), (4., 0.)].map(|(x, y)| SplinePoint {
            id: Id::new(),
            at: P { x, y },
        });
        Sketch {
            plane: ObjectId::new(),
            constraints: vec![],
            curves: vec![
                curve(G::Spline {
                    points: points.to_vec(),
                    closed: false,
                }),
                curve(G::Line {
                    start: P { x: -1., y: 0.5 },
                    end: P { x: 15., y: 0.5 },
                }),
                line(6.),
                line(9.),
            ],
        }
    }

    #[test]
    fn a_small_spline_is_drawn_as_smoothly_as_a_large_one() -> Result<()> {
        for scale in [0.01, 0.1, 1., 100.] {
            let points = [(0., 0.), (5., 3.), (10., 0.)].map(|(x, y)| P {
                x: x * scale,
                y: y * scale,
            });
            let stroke = CubicSpline::interpolate(&points, false, 1e-7)?.polyline();
            let corner = stroke
                .windows(3)
                .map(|p| {
                    let (a, b) = (add(p[1], -1., p[0]), add(p[2], -1., p[1]));
                    (a.x * b.y - a.y * b.x).atan2(a.x * b.x + a.y * b.y).abs()
                })
                .fold(0., f64::max);
            assert!(corner < 0.05, "{corner} rad between strokes at {scale}");
        }
        Ok(())
    }

    #[test]
    fn spline_tangent_clamps_either_or_both_ends_and_commutes_with_rigid_motion() -> Result<()> {
        let points = [
            P::ORIGIN,
            P { x: 0.25, y: 0.3 },
            P { x: 6., y: 3. },
            P { x: 9., y: 2. },
        ];
        let rotate = |p: P| P {
            x: 0.6 * p.x - 0.8 * p.y,
            y: 0.8 * p.x + 0.6 * p.y,
        };
        let transform = |p| add(P { x: -17., y: 6. }, 1., rotate(p));
        let a = Some(P { x: 0.6, y: 0.8 });
        let b = Some(P { x: 0.8, y: -0.6 });
        for ends in [[a, None], [None, b], [a, b]] {
            let s = CubicSpline::fit(&points, false, 1e-7, ends)?;
            let t = CubicSpline::fit(
                &points.map(transform),
                false,
                1e-7,
                ends.map(|e| e.map(rotate)),
            )?;
            for (p, q) in s.poles.iter().zip(t.poles) {
                near(transform(*p), q);
            }
            let derivative = |i: usize| derivatives(s.spans[i], s.knots[i + 1] - s.knots[i]);
            for i in 0..2 {
                near(derivative(i)[1].0, derivative(i + 1)[0].0);
                near(derivative(i)[1].1, derivative(i + 1)[0].1);
            }
            for (i, end) in ends.into_iter().enumerate() {
                let (d, m) = derivative(i * 2)[i];
                if let Some(u) = end {
                    let angle = (u.x * d.y - u.y * d.x).atan2(u.x * d.x + u.y * d.y);
                    assert!(angle.abs() < 1e-9, "{angle}");
                    near(d, scale(s.knots[2 * i + 1] - s.knots[2 * i], u));
                } else {
                    near(m, P::ORIGIN);
                }
            }
        }
        Ok(())
    }

    #[test]
    fn spline_tangent_uses_signed_arc_travel_and_the_selected_end() -> Result<()> {
        use std::f64::consts::FRAC_PI_2;
        let mut s = drawing();
        let G::Spline { points, .. } = &s.curves[0].geometry else {
            unreachable!()
        };
        let ids = [points[0].id, points[2].id];
        for (end, id) in ids.into_iter().enumerate() {
            for selector in [At::Start, At::End] {
                for sweep in [1., -1.] {
                    let at_start = selector == At::Start;
                    let angle = FRAC_PI_2;
                    let (start_angle, end_angle) = if at_start {
                        (angle, angle + sweep)
                    } else {
                        (angle - sweep, angle)
                    };
                    s.curves[1].geometry = G::Arc {
                        center: P {
                            x: end as f64 * 4.,
                            y: -2.,
                        },
                        radius: 2.,
                        start_angle,
                        end_angle,
                    };
                    s.constraints = vec![SketchConstraint {
                        id: Id::new(),
                        rule: Rule::Tangent(SketchTangency::SplineEnd {
                            spline: Point::new(s.curves[0].id, At::SplinePoint(id)),
                            neighbour: Point::new(s.curves[1].id, selector),
                        }),
                    }];
                    s.validate()?;
                    let fit = s.curves[0].fit_spline(&s.curves, &s.constraints, 1e-7)?;
                    let d = derivatives(fit.spans[end], fit.knots[end + 1] - fit.knots[end])[end].0;
                    let expected = if (end == 0) == at_start {
                        sweep
                    } else {
                        -sweep
                    };
                    assert!(d.y.atan2(d.x * expected).abs() < 1e-9, "{d:?}");
                }
            }
        }
        Ok(())
    }

    #[test]
    fn spline_tangent_requires_one_named_end_and_a_live_neighbour() -> Result<()> {
        let mut s = drawing();
        let G::Spline { points, .. } = &s.curves[0].geometry else {
            unreachable!()
        };
        let (curve, line) = (s.curves[0].id, s.curves[1].id);
        let joint = |id| SketchConstraint {
            id: Id::new(),
            rule: Rule::Tangent(SketchTangency::SplineEnd {
                spline: Point::new(curve, At::SplinePoint(id)),
                neighbour: Point::new(line, At::Start),
            }),
        };
        let first = points[0].id;
        s.constraints = vec![joint(points[1].id)];
        assert!(s.validate().is_err());
        s.constraints = vec![joint(first), joint(first)];
        assert!(s.validate().is_err());
        s.constraints.pop();
        s.validate()?;
        #[derive(serde::Deserialize, serde::Serialize, Debug)]
        #[serde(untagged, deny_unknown_fields)]
        enum Legacy {
            Curves { curve_a: Id, curve_b: Id },
            Ends { a: Point, b: Point },
        }
        let Rule::Tangent(joint) = s.constraints[0].rule else {
            unreachable!()
        };
        let wire = ciborium::Value::serialized(&joint).expect("wire");
        assert!(wire.deserialized::<Legacy>().is_err());
        assert_eq!(wire.deserialized::<SketchTangency>().expect("joint"), joint);
        let p = Point::new(line, At::Start);
        let q = Point::new(s.curves[2].id, At::End);
        for (old, new) in [
            (
                Legacy::Ends { a: p, b: q },
                SketchTangency::Ends { a: p, b: q },
            ),
            (
                Legacy::Curves {
                    curve_a: p.curve,
                    curve_b: q.curve,
                },
                SketchTangency::Curves {
                    curve_a: p.curve,
                    curve_b: q.curve,
                },
            ),
        ] {
            let mut a = vec![];
            let mut b = vec![];
            ciborium::into_writer(&old, &mut a).expect("legacy");
            ciborium::into_writer(&new, &mut b).expect("current");
            assert_eq!(a, b);
        }
        s.curves.remove(1);
        assert!(s.validate().is_err());
        s.constraints.clear();
        s.validate()
    }

    #[test]
    fn spline_refuses_missing_and_duplicate_references_and_unsupported_rules() -> Result<()> {
        let mut s = drawing();
        let curve = s.curves[0].id;
        let line = s.curves[1].id;
        let G::Spline { points, .. } = &s.curves[0].geometry else {
            unreachable!()
        };
        let id = points[1].id;
        for &at in &[At::Start, At::End] {
            s.constraints = vec![SketchConstraint {
                id: Id::new(),
                rule: Rule::Horizontal {
                    a: Point::new(curve, at),
                    b: Point::new(line, At::Start),
                },
            }];
            assert!(
                s.validate()
                    .expect_err("requires a point ID")
                    .to_string()
                    .contains("spline_point")
            );
        }
        for p in [points[0], points[2]] {
            s.constraints = vec![SketchConstraint {
                id: Id::new(),
                rule: Rule::Horizontal {
                    a: Point::new(curve, At::SplinePoint(p.id)),
                    b: Point::new(line, At::Start),
                },
            }];
            s.validate()?;
        }
        let middle = Point::new(curve, At::SplinePoint(id));
        let start = Point::new(line, At::Start);
        for rule in [
            Rule::PointOnCurve {
                point: start,
                curve,
            },
            Rule::Tangent(SketchTangency::Curves {
                curve_a: curve,
                curve_b: line,
            }),
            Rule::Tangent(SketchTangency::Ends {
                a: middle,
                b: start,
            }),
            Rule::Coincident {
                a: Point::new(curve, At::Start),
                b: start,
            },
        ] {
            s.constraints = vec![SketchConstraint {
                id: Id::new(),
                rule,
            }];
            assert!(s.validate().is_err());
        }
        s.constraints = vec![SketchConstraint {
            id: Id::new(),
            rule: Rule::Coincident {
                a: middle,
                b: start,
            },
        }];
        s.validate()?;
        let G::Spline { points, .. } = &mut s.curves[0].geometry else {
            unreachable!()
        };
        points.remove(1);
        assert!(
            s.validate()
                .expect_err("missing point")
                .to_string()
                .contains("missing spline point")
        );
        s.constraints.clear();
        let G::Spline { points, .. } = &mut s.curves[0].geometry else {
            unreachable!()
        };
        points[0].id = points[1].id;
        assert!(
            s.validate()
                .expect_err("duplicate point")
                .to_string()
                .contains("own ID")
        );
        Ok(())
    }

    #[test]
    fn spline_cannot_be_changed_or_skipped_as_a_cutting_boundary() -> Result<()> {
        let s = drawing();
        let sketch = ObjectId::new();
        let curve = s.curves[0].id;
        let eps = 1e-7;
        let trim = |curve, x| EditChange::TrimCurve {
            sketch,
            curve,
            point: P { x, y: 0.5 },
        };
        for edit in [
            trim(curve, 0.),
            EditChange::ExtendCurve {
                sketch,
                curve,
                end: At::End,
            },
            trim(s.curves[1].id, 1.),
        ] {
            assert!(
                edit.curve_highlight(&s.curves, &s.constraints, eps)
                    .expect_err("spline boundary")
                    .to_string()
                    .contains("spline")
            );
        }
        assert!(
            OffsetChain::connected(&s.curves, curve, eps)
                .expect_err("offset")
                .to_string()
                .contains("spline")
        );
        // The two lines at x=6 and x=9 bound a separate cut.
        trim(s.curves[1].id, 7.).curve_highlight(&s.curves, &s.constraints, eps)?;
        Ok(())
    }

    #[test]
    fn spline_wire_format_is_strict_without_changing_old_geometry_readers() {
        use ciborium::Value;
        let s = drawing();
        for g in [&s.curves[0].geometry, &s.curves[1].geometry] {
            let mut data = Value::serialized(g).expect("geometry");
            let fields = data.as_map_mut().expect("map");
            if matches!(g, G::Spline { .. }) {
                assert!(
                    fields
                        .iter()
                        .any(|(k, v)| k.as_text() == Some("closed") && *v == Value::Bool(false))
                );
                assert_eq!(fields.len(), 3);
            }
            fields.push((
                Value::Text("interpolation".into()),
                Value::Text("other".into()),
            ));
            let read = data.deserialized::<G>();
            if matches!(g, G::Spline { .. }) {
                assert!(
                    read.expect_err("unknown option")
                        .to_string()
                        .contains("interpolation")
                );
            } else {
                assert_eq!(&read.expect("legacy reader"), g);
            }
        }
    }

    #[test]
    fn legacy_geometry_and_selectors_keep_their_cbor_bytes() {
        fn check<T: serde::Serialize + serde::de::DeserializeOwned>(data: &[u8]) {
            let read: T = ciborium::from_reader(data).expect("old record");
            let mut bytes = vec![];
            ciborium::into_writer(&read, &mut bytes).expect("write");
            assert_eq!(bytes, data);
        }
        for selector in [b"bat".as_slice(), b"estart", b"cend", b"fcenter"] {
            check::<At>(selector);
        }
        // Half-precision canonical CBOR numbers 0 and 1.
        for g in [
            b"\xa2dkindepointbat\xa2ax\xf9\x00\x00ay\xf9\x3c\x00".as_slice(),
            b"\xa3dkinddlineestart\xa2ax\xf9\x00\x00ay\xf9\x3c\x00cend\xa2ax\xf9\x3c\x00ay\xf9\x00\x00",
            b"\xa3dkindfcirclefcenter\xa2ax\xf9\x00\x00ay\xf9\x00\x00fradius\xf9\x3c\x00",
            b"\xa5dkindcarcfcenter\xa2ax\xf9\x00\x00ay\xf9\x00\x00fradius\xf9\x3c\x00kstart_angle\xf9\x00\x00iend_angle\xf9\x3c\x00",
        ]{check::<G>(g);}
    }

    #[test]
    fn spline_algorithm_bits() -> Result<()> {
        let points = [
            P::ORIGIN,
            P { x: 2., y: 3. },
            P { x: 8., y: 1. },
            P { x: 4., y: -3. },
        ];
        for closed in [false, true] {
            let s = CubicSpline::interpolate(&points, closed, 1e-7)?;
            let bits: Vec<_> = s
                .knots
                .into_iter()
                .chain(s.poles.into_iter().flat_map(|p| [p.x, p.y]))
                .map(f64::to_bits)
                .collect();
            // Distinct knot values followed by the x and y of every pole.
            let expected: &[u64] = if closed {
                &[
                    0x0,
                    0x3ffe619a6f92fd8c,
                    0x4011a79fddefd488,
                    0x401b2b1ee308b012,
                    0x40220e6d586a5533,
                    0x0,
                    0x0,
                    0xbfd1d44aa0e25d4f,
                    0x3ff511479b95bda7,
                    0x3ff687d321582387,
                    0x4010f9fce90590b6,
                    0x4025c3a6221f2578,
                    0x3ffcd4db89feb8fe,
                    0x400f08260217981e,
                    0xc013a860fa73b2ea,
                    0x3fd4feed365664f9,
                    0xbff8cf256c962745,
                    0x0,
                    0x0,
                ]
            } else {
                &[
                    0x0,
                    0x3ffe619a6f92fd8c,
                    0x4011a79fddefd488,
                    0x401b2b1ee308b012,
                    0x0,
                    0x0,
                    0x3fd44f9620ae4c8e,
                    0x3ff50c20c1164b99,
                    0x3ff0e16a771621c3,
                    0x40117e1d39df7dde,
                    0x4025ce7001aac53a,
                    0x3ff35ba578a811f1,
                    0x401908137bccffa4,
                    0xbff9f7f9ef145008,
                    0x4010000000000000,
                    0xc008000000000000,
                ]
            };
            assert_eq!(bits, expected);
        }
        Ok(())
    }
}
