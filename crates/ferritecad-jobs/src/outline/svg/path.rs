// SPDX-License-Identifier: MIT
use super::*;
use std::f64::consts::TAU;

pub(super) struct Input<'a>(pub &'a str);
impl Input<'_> {
    pub fn skip(&mut self) -> bool {
        self.0 = self
            .0
            .trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
        !self.0.is_empty()
    }
    pub fn number(&mut self) -> Result<f64> {
        self.skip();
        let b = self.0.as_bytes();
        let mut i = usize::from(matches!(b.first(), Some(b'+' | b'-')));
        while b.get(i).is_some_and(u8::is_ascii_digit) {
            i += 1
        }
        if b.get(i) == Some(&b'.') {
            i += 1;
            while b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1
            }
        }
        if matches!(b.get(i), Some(b'e' | b'E')) {
            i += 1;
            if matches!(b.get(i), Some(b'+' | b'-')) {
                i += 1
            }
            while b.get(i).is_some_and(u8::is_ascii_digit) {
                i += 1
            }
        }
        let v = self.0[..i].parse::<f64>().map_err(|_| invalid())?;
        if !v.is_finite() || v.abs() > 1e12 {
            return Err(invalid());
        }
        self.0 = &self.0[i..];
        Ok(v)
    }
    fn flag(&mut self) -> Result<bool> {
        self.skip();
        let v = match self.0.as_bytes().first() {
            Some(b'1') => true,
            Some(b'0') => false,
            _ => return Err(invalid()),
        };
        self.0 = &self.0[1..];
        Ok(v)
    }
    pub fn point(&mut self, base: P) -> Result<P> {
        Ok(add(base, p(self.number()?, self.number()?)))
    }
}

// Endpoint form to centre form in a rotated unit-circle frame. The two
// flags choose the normal to the chord and the direction independently.
fn arc(from: P, to: P, rx: f64, ry: f64, angle: f64, large: bool, sweep: bool) -> G {
    if rx == 0. || ry == 0. {
        return line(from, to);
    }
    let half = Map::rotate(-angle).point(mul(sub(from, to), 0.5));
    let mut q = p(half.x / rx, half.y / ry);
    let scale = len(q).max(1.);
    q = mul(q, 1. / scale);
    let (a, b) = (rx * scale, ry * scale);
    let n = len(q);
    let k = if scale > 1. {
        0.
    } else {
        (1. - n * n).max(0.).sqrt() / n
    };
    let o = mul(p(q.y, -q.x), if large == sweep { -k } else { k });
    let center = add(
        mul(add(from, to), 0.5),
        Map::rotate(angle).point(p(a * o.x, b * o.y)),
    );
    let (u, v) = (sub(q, o), sub(mul(q, -1.), o));
    let start = u.y.atan2(u.x);
    let mut turn = (v.y.atan2(v.x) - start).rem_euclid(TAU);
    if !sweep {
        turn -= TAU;
    }
    G::Ellipse {
        center,
        semi_a: a,
        semi_b: b,
        angle,
        trim: Some([start, start + turn]),
    }
}

pub(super) fn path(data: &str, cancel: &CancelToken) -> Result<Vec<G>> {
    let mut input = Input(data);
    let mut edges = Vec::new();
    let mut previous = None;
    let (mut at, mut first) = (P::ORIGIN, P::ORIGIN);
    let mut command = b' ';
    let mut started = false;
    while input.skip() {
        cancel.check()?;
        if edges.len() >= MAX_CURVES {
            return Err(CadError::input("SVG path exceeds 50000 edges"));
        }
        if input.0.as_bytes()[0].is_ascii_alphabetic() {
            command = input.0.as_bytes()[0];
            input.0 = &input.0[1..];
        }
        let base = if command.is_ascii_lowercase() {
            at
        } else {
            P::ORIGIN
        };
        let cmd = command.to_ascii_uppercase();
        if !started && cmd != b'M' {
            return Err(invalid());
        }
        let reflected = |kind| match previous {
            Some((k, q)) if k == kind => sub(mul(at, 2.), q),
            _ => at,
        };
        let mut next = None;
        match cmd {
            b'M' => {
                at = input.point(base)?;
                first = at;
                started = true;
                command = if command == b'm' { b'l' } else { b'L' };
            }
            b'Z' => {
                if first != at {
                    edges.push(line(at, first));
                }
                at = first;
                command = b' ';
            }
            b'L' | b'H' | b'V' => {
                let end = match cmd {
                    b'H' => p(base.x + input.number()?, at.y),
                    b'V' => p(at.x, base.y + input.number()?),
                    _ => input.point(base)?,
                };
                edges.push(line(at, end));
                at = end;
            }
            b'C' | b'S' => {
                let a = if cmd == b'C' {
                    input.point(base)?
                } else {
                    reflected(b'C')
                };
                let b = input.point(base)?;
                let end = input.point(base)?;
                edges.push(G::Bezier {
                    poles: [at, a, b, end],
                });
                next = Some((b'C', b));
                at = end;
            }
            b'Q' | b'T' => {
                let a = if cmd == b'Q' {
                    input.point(base)?
                } else {
                    reflected(b'Q')
                };
                let end = input.point(base)?;
                edges.push(quadratic(at, a, end));
                next = Some((b'Q', a));
                at = end;
            }
            b'A' => {
                let (rx, ry) = (input.number()?.abs(), input.number()?.abs());
                let angle = input.number()?.to_radians();
                let (large, sweep) = (input.flag()?, input.flag()?);
                let end = input.point(base)?;
                if at != end {
                    edges.push(arc(at, end, rx, ry, angle, large, sweep));
                }
                at = end;
            }
            _ => return Err(invalid()),
        }
        previous = next;
    }
    Ok(edges)
}
