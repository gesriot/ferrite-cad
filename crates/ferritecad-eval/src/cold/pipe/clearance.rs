// SPDX-License-Identifier: MIT
use super::*;

// The maximum turn between two stations includes the intervening bends.
// Below pi, project onto the tangent halfway through the accumulated turn.
// Each half advances by at least R sin(half turn), strictly more than the
// projection of its end disk. This also handles touching tangent bends.
#[derive(Clone, Copy)]
struct Span {
    run: Run,
    turn: f64,
}
impl Span {
    fn angle(self) -> f64 {
        self.run.bend.map_or(0., |b| b.angle)
    }
    fn sag(self) -> f64 {
        self.run.bend.map_or(0., |b| {
            self.run.length() / b.angle * 2. * (b.angle / 4.).sin().powi(2)
        })
    }
    fn split(self) -> Result<[Self; 2]> {
        let mut a = self;
        let middle = self.run.at(0.5)?;
        if let Some(b) = &mut a.run.bend {
            b.angle *= 0.5;
        }
        let mut b = a;
        a.run.end = middle;
        b.run.start = middle;
        b.turn += a.angle();
        Ok([a, b])
    }
}

fn point_segment(p: P, a: P, b: P) -> Result<f64> {
    let u = delta(a, b)?;
    let t = if u.length() > 0. {
        (delta(a, p)?.dot(u) / u.dot(u)).clamp(0., 1.)
    } else {
        0.
    };
    Ok(delta(p, offset(a, u, t)?)?.length())
}

fn chords(a: Run, b: Run) -> Result<f64> {
    let (p, q, r, s) = (a.start, a.end, b.start, b.end);
    let mut d = point_segment(p, r, s)?
        .min(point_segment(q, r, s)?)
        .min(point_segment(r, p, q)?)
        .min(point_segment(s, p, q)?);
    let u = delta(p, q)?;
    let v = delta(r, s)?;
    let n = u.cross(v)?;
    let w = delta(p, r)?;
    if n.length() > 0. {
        let x = w.cross(v)?.dot(n) / n.dot(n);
        let y = w.cross(u)?.dot(n) / n.dot(n);
        if (0.0..=1.).contains(&x) && (0.0..=1.).contains(&y) {
            d = d.min(w.dot(n).abs() / n.length());
        }
    }
    Ok(d)
}

fn clear(a: Span, b: Span, wrap: f64, diameter: f64, tol: f64) -> Result<bool> {
    if b.turn + b.angle() - a.turn < PI || wrap + a.turn + a.angle() - b.turn < PI {
        return Ok(true);
    }
    let sa = a.sag();
    let sb = b.sag();
    let d = chords(a.run, b.run)?;
    if d > diameter + sa + sb {
        return Ok(true);
    }
    if sa + sb < tol * 0.05 {
        return Ok(false);
    }
    // Split the larger error bound. A chordal overlap alone is not a collision.
    if sa >= sb {
        let [l, r] = a.split()?;
        Ok(clear(l, b, wrap, diameter, tol)? && clear(r, b, wrap, diameter, tol)?)
    } else {
        let [l, r] = b.split()?;
        Ok(clear(a, l, wrap, diameter, tol)? && clear(a, r, wrap, diameter, tol)?)
    }
}

pub(super) fn check(
    stations: &[usize],
    runs: &[Run],
    closed: bool,
    radius: f64,
    tol: f64,
    context: &OperationContext,
) -> Result<()> {
    let mut total = 0.;
    let mut pieces = Vec::new();
    for (&i, &run) in stations.iter().zip(runs) {
        let span = Span { run, turn: total };
        total += span.angle();
        if span.angle() > PI {
            for half in span.split()? {
                pieces.push((i, half));
            }
        } else {
            pieces.push((i, span));
        }
    }
    let wrap = if closed { total } else { f64::INFINITY };
    for (k, &(i, a)) in pieces.iter().enumerate() {
        context.check_cancelled()?;
        for &(j, b) in &pieces[k + 1..] {
            if !clear(a, b, wrap, 2. * radius + tol, tol)? {
                return Err(error(
                    j,
                    &format!("pipe touches itself near vertex {}", i + 1),
                ));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_bend_between_crossing_runs() -> Result<()> {
        // A major circular edge returns across its own incoming tangent.
        let a = P::new(5., 0., 0.)?;
        let b = P::new(0., -5., 0.)?;
        let line = |start, end| Run {
            start,
            end,
            label: Id::new(),
            bend: None,
        };
        let runs = [
            line(P::new(5., -20., 0.)?, a),
            Run {
                bend: Some(Bend {
                    center: P::ORIGIN,
                    axis: V::Z,
                    angle: 1.5 * PI,
                }),
                ..line(a, b)
            },
            line(b, P::new(20., -5., 0.)?),
        ];
        let err = check(
            &[0, 1, 2],
            &runs,
            false,
            1.,
            1e-7,
            &OperationContext::default(),
        )
        .expect_err("crossing");
        assert!(err.to_string().contains("Vertex 3"));
        Ok(())
    }
}
