// SPDX-License-Identifier: MIT
//! Text group codes. Blocks keep borrowed records and expand only at INSERT.
use super::*;
use std::f64::consts::TAU;

fn invalid() -> CadError {
    CadError::input("malformed DXF group or entity")
}
fn number(s: &str) -> Result<f64> {
    s.parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && n.abs() <= 1e12)
        .ok_or_else(invalid)
}
#[derive(Clone, Copy)]
struct Record<'a> {
    kind: &'a str,
    fields: &'a [(i32, &'a str)],
}
impl<'a> Record<'a> {
    fn get(self, key: i32) -> Option<&'a str> {
        self.fields.iter().find(|f| f.0 == key).map(|f| f.1)
    }
    fn n(self, key: i32) -> Result<f64> {
        number(self.get(key).ok_or_else(invalid)?)
    }
    fn opt(self, key: i32, default: f64) -> Result<f64> {
        self.get(key)
            .map(number)
            .transpose()
            .map(|n| n.unwrap_or(default))
    }
    fn xy(self, key: i32) -> Result<P> {
        Ok(p(self.n(key)?, self.n(key + 10)?))
    }
    fn values(self, key: i32) -> Result<Vec<f64>> {
        self.fields
            .iter()
            .filter(|f| f.0 == key)
            .map(|f| number(f.1))
            .collect()
    }
    fn vertices(self) -> Result<Vec<(P, f64)>> {
        let mut points = vec![];
        let mut start: Option<usize> = None;
        for i in 0..=self.fields.len() {
            if i == self.fields.len() || self.fields[i].0 == 10 {
                if let Some(j) = start {
                    let v = Self {
                        fields: &self.fields[j..i],
                        ..self
                    };
                    points.push((v.xy(10)?, v.opt(42, 0.)?));
                }
                start = Some(i);
            }
        }
        Ok(points)
    }

    fn curves(self, vertices: &[Self]) -> Result<Vec<G>> {
        let center = || self.xy(10);
        match self.kind {
            "LINE" => Ok(vec![line(center()?, self.xy(11)?)]),
            "CIRCLE" => Ok(vec![G::Circle {
                center: center()?,
                radius: self.n(40)?,
            }]),
            "ARC" => {
                let start_angle = self.n(50)?.to_radians();
                let sweep = (self.n(51)?.to_radians() - start_angle).rem_euclid(TAU);
                if sweep == 0. {
                    return Err(invalid());
                }
                Ok(vec![G::Arc {
                    center: center()?,
                    radius: self.n(40)?,
                    start_angle,
                    end_angle: start_angle + sweep,
                }])
            }
            "ELLIPSE" => {
                let axis = self.xy(11)?;
                let a = self.opt(41, 0.)?;
                let b = self.opt(42, TAU)?;
                let turn = (b - a).rem_euclid(TAU);
                let trim = if (b - a).abs() >= TAU - 1e-12 {
                    None
                } else {
                    Some([a, a + turn])
                };
                Ok(vec![G::Ellipse {
                    center: center()?,
                    semi_a: len(axis),
                    semi_b: len(axis) * self.n(40)?,
                    angle: axis.y.atan2(axis.x),
                    trim,
                }])
            }
            "POLYLINE" | "LWPOLYLINE" => {
                let flags = self.opt(70, 0.)? as i32;
                if flags & (8 | 16 | 64) != 0 {
                    return Err(invalid());
                }
                let mut pts = if self.kind == "POLYLINE" {
                    vertices
                        .iter()
                        .map(|r| Ok((r.xy(10)?, r.opt(42, 0.)?)))
                        .collect::<Result<Vec<_>>>()?
                } else {
                    self.vertices()?
                };
                if pts.len() < 2 || self.opt(90, pts.len() as f64)? != pts.len() as f64 {
                    return Err(invalid());
                }
                if flags & 1 != 0 {
                    pts.push(pts[0]);
                }
                Ok(pts
                    .windows(2)
                    .map(|pair| {
                        let ((a, k), (b, _)) = (pair[0], pair[1]);
                        if k == 0. || a == b {
                            return line(a, b);
                        }
                        let v = sub(b, a);
                        let center =
                            add(mul(add(a, b), 0.5), mul(p(-v.y, v.x), 0.25 * (1. / k - k)));
                        let r = sub(a, center);
                        let start_angle = r.y.atan2(r.x);
                        G::Arc {
                            center,
                            radius: len(r),
                            start_angle,
                            end_angle: start_angle + 4. * k.atan(),
                        }
                    })
                    .collect())
            }
            "SPLINE" => self.spline(),
            _ => Err(invalid()),
        }
    }

    // Every nonempty knot interval is a polynomial. Evaluate its blossom
    // with repeated left/right arguments to obtain the exact Bezier poles.
    fn spline(self) -> Result<Vec<G>> {
        let degree = self.n(71)?;
        if !matches!(degree, 1. | 2. | 3.) {
            return Err(invalid());
        }
        let d = degree as usize;
        let x = self.values(10)?;
        let y = self.values(20)?;
        let mut knots = self.values(40)?;
        let weights = self.values(41)?;
        if x.len() != y.len() || x.len() <= d || weights.windows(2).any(|w| w[0] != w[1]) {
            return Err(invalid());
        }
        if knots.is_empty() && x.len() == d + 1 {
            knots = vec![0.; d + 1];
            knots.resize(2 * d + 2, 1.);
        }
        if knots.len() != x.len() + d + 1 || !knots.is_sorted() {
            return Err(invalid());
        }
        let mut edges = Vec::new();
        for i in d..x.len() {
            let (left, right) = (knots[i], knots[i + 1]);
            if left == right {
                continue;
            }
            let pole = |k: usize| {
                let mut q = [P::ORIGIN; 4];
                for j in 0..=d {
                    q[j] = p(x[i - d + j], y[i - d + j]);
                }
                for r in 1..=d {
                    let t = if r <= k { right } else { left };
                    for j in (r..=d).rev() {
                        let lo = knots[i - d + j];
                        let hi = knots[i + 1 + j - r];
                        let a = (t - lo) / (hi - lo);
                        q[j] = add(mul(q[j - 1], 1. - a), mul(q[j], a));
                    }
                }
                q[d]
            };
            edges.push(match d {
                1 => line(pole(0), pole(1)),
                2 => quadratic(pole(0), pole(1), pole(2)),
                _ => G::Bezier {
                    poles: std::array::from_fn(pole),
                },
            });
        }
        if edges.is_empty() {
            return Err(invalid());
        }
        Ok(edges)
    }
}

struct Block<'a> {
    base: P,
    items: &'a [Record<'a>],
}
fn expand(
    records: &[Record<'_>],
    blocks: &BTreeMap<&str, Block<'_>>,
    map: Map,
    inherited: &str,
    depth: usize,
    out: &mut Reader<'_>,
) -> Result<()> {
    if depth > 32 {
        return Err(CadError::input("DXF block nesting exceeds 32 or is cyclic"));
    }
    let mut i = 0;
    while i < records.len() {
        let r = records[i];
        i += 1;
        out.spend(1 + r.fields.len())?;
        let layer = match r.get(8) {
            Some(s) if s != "0" => s,
            _ => inherited,
        };
        let start = i;
        if r.kind == "POLYLINE" {
            while i < records.len() && records[i].kind == "VERTEX" {
                out.spend(1 + records[i].fields.len())?;
                i += 1;
            }
        }
        let vertices = &records[start..i];
        if r.kind == "POLYLINE" && records.get(i).is_some_and(|r| r.kind == "SEQEND") {
            i += 1;
        }
        if r.opt(210, 0.)? != 0.
            || r.opt(220, 0.)? != 0.
            || r.fields
                .iter()
                .any(|&(code, s)| matches!(code, 30 | 31 | 38) && number(s).ok() != Some(0.))
        {
            out.report.note("non-planar entity skipped");
            continue;
        }
        let local = if r.opt(230, 1.)? < 0. {
            map.compose(Map::scale(-1., 1.))
        } else {
            map
        };
        if r.kind == "INSERT" {
            let Some(block) = r.get(2).and_then(|k| blocks.get(k)) else {
                out.report.note("missing block skipped");
                continue;
            };
            let t = local
                .compose(Map::offset(r.xy(10)?))
                .compose(Map::rotate(r.opt(50, 0.)?.to_radians()));
            let scales = Map::scale(r.opt(41, 1.)?, r.opt(42, 1.)?)
                .compose(Map::offset(mul(block.base, -1.)));
            let (cols, rows) = (r.opt(70, 1.)? as usize, r.opt(71, 1.)? as usize);
            if cols == 0 || rows == 0 || cols.saturating_mul(rows) > MAX_CURVES {
                return Err(invalid());
            }
            let (dx, dy) = (r.opt(44, 0.)?, r.opt(45, 0.)?);
            for row in 0..rows {
                for col in 0..cols {
                    out.spend(1)?;
                    let next = t
                        .compose(Map::offset(p(col as f64 * dx, row as f64 * dy)))
                        .compose(scales);
                    expand(block.items, blocks, next, layer, depth + 1, out)?;
                }
            }
        } else {
            match r.curves(vertices) {
                Ok(edges) => {
                    for g in edges {
                        out.emit(layer, local, g)?;
                    }
                }
                Err(_) => out.report.note(&format!(
                    "unsupported or malformed {} skipped",
                    r.kind.escape_default()
                )),
            }
        }
    }
    Ok(())
}

fn units(code: i32, report: &mut Report) -> f64 {
    match code {
        1 => 25.4,
        2 => 304.8,
        3 => 1_609_344.,
        4 => 1.,
        5 => 10.,
        6 => 1000.,
        7 => 1e6,
        8 => 0.0000254,
        9 => 0.0254,
        10 => 914.4,
        11 => 1e-7,
        12 => 1e-6,
        13 => 1e-3,
        14 => 100.,
        15 => 1e4,
        16 => 1e5,
        17 => 1e12,
        18 => 1.495978707e14,
        19 => 9.46073047258e18,
        20 => 3.08567758149e19,
        21 => 1_200_000. / 3937.,
        22 => 100_000. / 3937.,
        23 => 3_600_000. / 3937.,
        24 => 6_336_000_000. / 3937.,
        _ => {
            report.note("missing or unknown DXF units, assumed mm");
            1.
        }
    }
}
pub(super) fn parse(text: &str, out: &mut Reader<'_>) -> Result<()> {
    let mut lines = text.lines();
    let mut fields = Vec::new();
    while let Some(code) = lines.next() {
        if code.trim().is_empty() {
            continue;
        }
        out.spend(1)?;
        if fields.len() >= 500_000 {
            return Err(CadError::input("DXF exceeds 500000 groups"));
        }
        let value = lines.next().ok_or_else(invalid)?.trim();
        if let Ok(code) = code.trim().parse::<i32>() {
            fields.push((code, value));
        } else {
            out.report.note("bad group skipped");
        }
    }
    let code = fields
        .windows(2)
        .find(|w| w[0] == (9, "$INSUNITS") && w[1].0 == 70)
        .and_then(|w| w[1].1.parse().ok())
        .unwrap_or(0);
    let scale = units(code, &mut out.report);
    let mut records = Vec::new();
    let mut start: Option<usize> = None;
    for i in 0..=fields.len() {
        if i == fields.len() || fields[i].0 == 0 {
            if let Some(j) = start {
                let kind: &str = fields[j].1;
                if kind.len() > 128 {
                    return Err(invalid());
                }
                records.push(Record {
                    kind,
                    fields: &fields[j + 1..i],
                });
            }
            start = Some(i);
        }
    }
    let mut blocks = BTreeMap::new();
    let mut entities = Vec::new();
    let mut section = "";
    let mut i = 0;
    while i < records.len() {
        let r = records[i];
        i += 1;
        match r.kind {
            "SECTION" => section = r.get(2).unwrap_or(""),
            "ENDSEC" | "EOF" => section = "",
            "BLOCK" if section == "BLOCKS" => {
                let start = i;
                while i < records.len() && records[i].kind != "ENDBLK" {
                    i += 1;
                }
                if i == records.len() {
                    return Err(invalid());
                }
                let base = p(r.opt(10, 0.)?, r.opt(20, 0.)?);
                blocks.insert(
                    r.get(2).ok_or_else(invalid)?,
                    Block {
                        base,
                        items: &records[start..i],
                    },
                );
                i += 1;
            }
            _ if section == "ENTITIES" => entities.push(r),
            _ => {}
        }
    }
    expand(&entities, &blocks, Map::scale(scale, scale), "0", 0, out)
}
