// SPDX-License-Identifier: MIT
//! A non-resolving XML subset. Only geometry and its coordinate frames
//! are interpreted. No DTD, entity expansion, CSS or resource fetching.
mod path;
use super::*;
use path::Input;
use std::f64::consts::FRAC_PI_2;

type Attrs<'a> = BTreeMap<&'a str, &'a str>;
const PX: f64 = 25.4 / 96.;
fn invalid() -> CadError {
    CadError::input("malformed SVG geometry or attribute")
}

fn numbers(value: &str, limit: usize) -> Result<Vec<f64>> {
    let mut input = Input(value);
    let mut list = vec![];
    while input.skip() {
        if list.len() >= limit {
            return Err(invalid());
        }
        list.push(input.number()?);
    }
    Ok(list)
}
fn transform(mut text: &str) -> Result<Map> {
    let mut map = Map::scale(1., 1.);
    while !text.trim().is_empty() {
        let (op, rest) = text.split_once('(').ok_or_else(invalid)?;
        let (values, rest) = rest.split_once(')').ok_or_else(invalid)?;
        let step = match (op.trim(), numbers(values, 6)?.as_slice()) {
            ("matrix", &[a, b, c, d, e, f]) => Map(a, b, c, d, e, f),
            ("translate", &[x, y]) => Map::offset(p(x, y)),
            ("translate", &[x]) => Map::offset(p(x, 0.)),
            ("scale", &[x]) => Map::scale(x, x),
            ("scale", &[x, y]) => Map::scale(x, y),
            ("rotate", &[a]) => Map::rotate(a.to_radians()),
            ("rotate", &[a, x, y]) => Map::offset(p(x, y))
                .compose(Map::rotate(a.to_radians()))
                .compose(Map::offset(p(-x, -y))),
            ("skewX", &[a]) => Map(1., 0., a.to_radians().tan(), 1., 0., 0.),
            ("skewY", &[a]) => Map(1., a.to_radians().tan(), 0., 1., 0., 0.),
            _ => return Err(invalid()),
        };
        map = map.compose(step);
        text = rest.trim_start_matches(|c: char| c == ',' || c.is_ascii_whitespace());
    }
    Ok(map)
}
fn length(text: &str, relative: f64) -> Result<f64> {
    let mut input = Input(text);
    let n = input.number()?;
    Ok(n * match input.0.trim() {
        "" | "px" => 1.,
        "mm" => 1. / PX,
        "cm" => 10. / PX,
        "Q" => 0.25 / PX,
        "in" => 96.,
        "pt" => 96. / 72.,
        "pc" => 16.,
        "%" => relative / 100.,
        _ => return Err(invalid()),
    })
}
#[derive(Clone, Copy)]
struct Frame<'a> {
    map: Map,
    size: P,
    layer: &'a str,
    skip: bool,
}
impl Frame<'_> {
    fn viewport(&mut self, a: &Attrs<'_>, root: bool, report: &mut Report) -> Result<()> {
        let dim = |key, relative| a.get(key).map(|s| length(s, relative)).transpose();
        let vb = a.get("viewBox").map(|s| numbers(s, 4)).transpose()?;
        let mut size = self.size;
        if let Some(v) = &vb {
            if v.len() != 4 || v[2] <= 0. || v[3] <= 0. {
                return Err(invalid());
            }
            if root {
                size = p(v[2], v[3]);
            }
        }
        let w = dim("width", size.x)?;
        let h = dim("height", size.y)?;
        if root
            && !["width", "height"].iter().any(|k| {
                a.get(k)
                    .is_some_and(|s| s.trim().ends_with(|c: char| c.is_ascii_alphabetic()))
            })
        {
            report.note("SVG dimensions assumed in px at 96 dpi");
        }
        let ratio = size.x / size.y;
        let width = w.unwrap_or_else(|| h.filter(|_| vb.is_some()).map_or(size.x, |h| h * ratio));
        let height = h.unwrap_or_else(|| w.filter(|_| vb.is_some()).map_or(size.y, |w| w / ratio));
        if width <= 0. || height <= 0. {
            return Err(invalid());
        }
        self.map = self.map.compose(Map::offset(p(
            dim("x", self.size.x)?.unwrap_or(0.),
            dim("y", self.size.y)?.unwrap_or(0.),
        )));
        self.size = p(width, height);
        if let Some(v) = vb {
            let (mut sx, mut sy) = (width / v[2], height / v[3]);
            let align = a
                .get("preserveAspectRatio")
                .copied()
                .unwrap_or("xMidYMid meet");
            if align.trim() != "none" {
                sx = if align.contains("slice") {
                    sx.max(sy)
                } else {
                    sx.min(sy)
                };
                sy = sx;
                let shift = |space, lo, hi| {
                    if align.contains(lo) {
                        0.
                    } else if align.contains(hi) {
                        space
                    } else {
                        space * 0.5
                    }
                };
                self.map = self.map.compose(Map::offset(p(
                    shift(width - v[2] * sx, "xMin", "xMax"),
                    shift(height - v[3] * sy, "YMin", "YMax"),
                )));
            }
            self.map = self
                .map
                .compose(Map::scale(sx, sy))
                .compose(Map::offset(p(-v[0], -v[1])));
            self.size = p(width / sx, height / sy);
        }
        Ok(())
    }
}

fn shape(tag: &str, a: &Attrs<'_>, size: P, cancel: &CancelToken) -> Result<Vec<G>> {
    let val = |key, relative| length(a.get(key).copied().unwrap_or("0"), relative);
    let xy = |x, y| -> Result<P> { Ok(p(val(x, size.x)?, val(y, size.y)?)) };
    match tag {
        "path" => path::path(a.get("d").ok_or_else(invalid)?, cancel),
        "line" => Ok(vec![line(xy("x1", "y1")?, xy("x2", "y2")?)]),
        "circle" | "ellipse" => {
            let center = xy("cx", "cy")?;
            let r = if tag == "circle" {
                let r = val("r", len(size) / 2f64.sqrt())?;
                p(r, r)
            } else {
                xy("rx", "ry")?
            };
            Ok(vec![G::Ellipse {
                center,
                semi_a: r.x,
                semi_b: r.y,
                angle: 0.,
                trim: None,
            }])
        }
        "polyline" | "polygon" => {
            let mut input = Input(a.get("points").ok_or_else(invalid)?);
            let first = input.point(P::ORIGIN)?;
            let mut at = first;
            let mut edges = Vec::new();
            while input.skip() {
                if edges.len() >= MAX_CURVES {
                    return Err(invalid());
                }
                let q = input.point(P::ORIGIN)?;
                edges.push(line(at, q));
                at = q;
            }
            if tag == "polygon" && at != first {
                edges.push(line(at, first));
            }
            Ok(edges)
        }
        "rect" => {
            let origin = xy("x", "y")?;
            let P { x: w, y: h } = xy("width", "height")?;
            let P {
                x: mut rx,
                y: mut ry,
            } = xy("rx", "ry")?;
            if w <= 0. || h <= 0. || rx < 0. || ry < 0. {
                return Err(invalid());
            }
            if !a.contains_key("rx") {
                rx = ry;
            }
            if !a.contains_key("ry") {
                ry = rx;
            }
            rx = rx.min(w * 0.5);
            ry = ry.min(h * 0.5);
            if rx == 0. || ry == 0. {
                rx = 0.;
                ry = 0.;
            }
            let mut edges = vec![];
            for (i, (start, end, center)) in [
                (p(rx, 0.), p(w - rx, 0.), p(w - rx, ry)),
                (p(w, ry), p(w, h - ry), p(w - rx, h - ry)),
                (p(w - rx, h), p(rx, h), p(rx, h - ry)),
                (p(0., h - ry), p(0., ry), p(rx, ry)),
            ]
            .into_iter()
            .enumerate()
            {
                if start != end {
                    edges.push(line(add(origin, start), add(origin, end)));
                }
                if rx > 0. {
                    let t = i as f64 * FRAC_PI_2;
                    edges.push(G::Ellipse {
                        center: add(origin, center),
                        semi_a: rx,
                        semi_b: ry,
                        angle: 0.,
                        trim: Some([t - FRAC_PI_2, t]),
                    });
                }
            }
            Ok(edges)
        }
        _ => Err(invalid()),
    }
}

fn attributes(mut s: &str) -> Result<Attrs<'_>> {
    let mut a = Attrs::new();
    while !s.trim_start().is_empty() {
        let (key, rest) = s.split_once('=').ok_or_else(invalid)?;
        let rest = rest.trim_start();
        let quote = rest
            .chars()
            .next()
            .filter(|c| matches!(c, '"' | '\''))
            .ok_or_else(invalid)?;
        let (value, after) = rest[1..].split_once(quote).ok_or_else(invalid)?;
        if a.len() >= 256 || a.insert(key.trim(), value).is_some() {
            return Err(invalid());
        }
        s = after;
    }
    Ok(a)
}

pub(super) fn parse(mut text: &str, out: &mut Reader<'_>) -> Result<()> {
    let mut stack: Vec<(&str, Frame<'_>)> = vec![];
    let mut seen = false;
    while let Some((before, rest)) = text.split_once('<') {
        out.spend(1)?;
        if !before.trim().is_empty() && !stack.last().is_some_and(|(_, f)| f.skip) {
            out.report.note("stray text skipped");
        }
        if let Some(body) = rest.strip_prefix("!--") {
            text = body.split_once("-->").ok_or_else(invalid)?.1;
            continue;
        }
        if let Some(body) = rest.strip_prefix('?') {
            text = body.split_once("?>").ok_or_else(invalid)?.1;
            continue;
        }
        if rest.starts_with('!') {
            return Err(CadError::input(
                "SVG declarations and external entities are disabled",
            ));
        }
        let mut quote = None;
        let end = rest
            .find(|c| match (quote, c) {
                (None, '\'' | '"') => {
                    quote = Some(c);
                    false
                }
                (Some(q), _) if q == c => {
                    quote = None;
                    false
                }
                (None, '>') => true,
                _ => false,
            })
            .ok_or_else(invalid)?;
        let raw = rest[..end].trim();
        text = &rest[end + 1..];
        if let Some(name) = raw.strip_prefix('/') {
            if stack.pop().map(|(n, _)| n) != Some(name.trim()) {
                return Err(invalid());
            }
            continue;
        }
        if stack.len() >= 64 {
            return Err(CadError::input("SVG nesting exceeds 64"));
        }
        let item = raw.trim_end_matches('/').trim();
        let (name, attrs) = item.split_once(char::is_whitespace).unwrap_or((item, ""));
        let tag = name.rsplit(':').next().ok_or_else(invalid)?;
        let root = stack.is_empty();
        if root && (seen || tag != "svg") {
            return Err(invalid());
        }
        seen = true;
        let mut frame = stack.last().map(|(_, f)| *f).unwrap_or(Frame {
            map: Map::scale(PX, -PX),
            size: p(300., 150.),
            layer: "0",
            skip: false,
        });
        if !frame.skip {
            let a = attributes(attrs)?;
            if a.keys()
                .any(|k| matches!(*k, "class" | "style" | "fill" | "stroke" | "stroke-width"))
            {
                out.report.note("styles ignored");
            }
            if a.contains_key("href") || a.contains_key("xlink:href") {
                out.report.note("links ignored");
            }
            if let Some(t) = a.get("transform") {
                if let Ok(local) = transform(t) {
                    frame.map = frame.map.compose(local);
                } else {
                    frame.skip = true;
                    out.report.note("invalid transform skipped");
                }
            }
            if !frame.skip {
                match tag {
                    "svg" => frame.viewport(&a, root, &mut out.report)?,
                    "g" | "a" => {
                        if let Some(layer) = a.get("inkscape:label").or_else(|| a.get("id")) {
                            frame.layer = layer;
                        }
                    }
                    "path" | "line" | "polyline" | "polygon" | "rect" | "circle" | "ellipse" => {
                        match shape(tag, &a, frame.size, out.cancel) {
                            Ok(edges) if !edges.is_empty() => {
                                for g in edges {
                                    out.emit(frame.layer, frame.map, g)?;
                                }
                            }
                            _ => {
                                out.cancel.check()?;
                                out.report.note("empty or malformed SVG element skipped");
                            }
                        }
                    }
                    _ => {
                        frame.skip = true;
                        out.report
                            .note(&format!("skipped {}", tag.escape_default()));
                    }
                }
            }
        }
        if !raw.ends_with('/') {
            stack.push((name, frame));
        }
    }
    if !seen || !stack.is_empty() || !text.trim().is_empty() {
        return Err(invalid());
    }
    Ok(())
}
