// SPDX-License-Identifier: MIT
//! Bounded, non-linking import of independent planar sketch geometry.
mod dxf;
mod geometry;
mod svg;
mod welding;
use ferritecad_document::{Point2 as P, SketchCurve, SketchGeometry as G};
use ferritecad_kernel::CancelToken;
use ferritecad_types::{CadError, Result, StableEntityId};
use geometry::*;
use std::{collections::BTreeMap, io::Read, path::Path};

const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_CURVES: usize = 50_000;
/// Original numerical snap, independent of the drawing scale.
pub const JOIN_MM: f64 = 1e-7;

#[derive(Debug, Default, Clone)]
pub struct Report {
    /// Indices into the placed drawing, before insertion into a sketch.
    pub branches: Vec<Vec<usize>>,
    pub repeated: std::collections::BTreeSet<usize>,
    pub join_mm: f64,
    pub joined_ends: usize,
    pub largest_gap_mm: f64,
    pub open_ends: Vec<P>,
    pub layers: BTreeMap<String, usize>,
    pub notices: BTreeMap<String, usize>,
}
impl Report {
    fn note(&mut self, message: &str) {
        let key = if message.len() > 120
            || (self.notices.len() >= 64 && !self.notices.contains_key(message))
        {
            "other unsupported items"
        } else {
            message
        };
        *self.notices.entry(key.to_string()).or_default() += 1;
    }
    pub fn summary(&self, count: usize) -> String {
        let mut s = self.contents(count);
        if self.join_mm > 0. {
            s.push_str(&format!(
                " · join up to {} mm · {} · {} open ends",
                self.join_mm,
                self.join_summary(),
                self.open_ends.len()
            ));
        }
        s
    }
    pub fn join_summary(&self) -> String {
        let gap = format!("{:.7}", self.largest_gap_mm);
        let gap = gap.trim_end_matches('0').trim_end_matches('.');
        format!("{} ends joined · largest gap {gap} mm", self.joined_ends)
    }
    pub fn contents(&self, count: usize) -> String {
        let mut s = format!("{count} curves");
        for (k, v) in &self.layers {
            s.push_str(&format!(" · layer {k:?} {v}"));
        }
        for (k, v) in &self.notices {
            s.push_str(&format!(" · {k} {v}"));
        }
        s
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinePolicy {
    /// Preserve the original import behaviour for non-interactive callers.
    #[default]
    Exact,
    Review,
    RemoveOverlaps,
}

#[derive(Debug, Clone)]
pub struct Outline {
    curves: Vec<SketchCurve>,
    pub bounds: [P; 2],
    pub report: Report,
}
#[derive(Debug, Clone, Copy)]
pub struct Placement {
    pub anchor: P,
    pub at: P,
    pub scale: f64,
    pub radians: f64,
}
impl Default for Placement {
    fn default() -> Self {
        Self {
            anchor: P::ORIGIN,
            at: P::ORIGIN,
            scale: 1.,
            radians: 0.,
        }
    }
}
impl Placement {
    fn map(self) -> Map {
        Map::offset(self.at)
            .compose(Map::rotate(self.radians))
            .compose(Map::scale(self.scale, self.scale))
            .compose(Map::offset(mul(self.anchor, -1.)))
    }
    pub fn transform(self, point: P) -> P {
        self.map().point(point)
    }
}

struct Reader<'a> {
    report: Report,
    curves: Vec<SketchCurve>,
    cancel: &'a CancelToken,
    layer: Option<&'a str>,
    work: usize,
}
impl Reader<'_> {
    fn spend(&mut self, n: usize) -> Result<()> {
        self.cancel.check()?;
        self.work = self
            .work
            .checked_sub(n)
            .ok_or_else(|| CadError::input("outline expansion limit exceeded"))?;
        Ok(())
    }
    fn emit(&mut self, layer: &str, map: Map, geometry: G) -> Result<()> {
        self.spend(1)?;
        if self.layer.is_some_and(|wanted| wanted != layer) {
            self.report.note("skipped on other layers");
            return Ok(());
        }
        // An open spline edge needs two distinct ends. Split a closed
        // cubic loop once at t = 1/2 without changing its shape.
        if let G::Bezier {
            poles: [a, b, c, d],
        } = geometry
            && a == d
        {
            let mid = |x, y| mul(add(x, y), 0.5);
            let (u, v, w) = (mid(a, b), mid(b, c), mid(c, d));
            let (l, r) = (mid(u, v), mid(v, w));
            let joint = mid(l, r);
            if joint == a {
                self.report.note("degenerate cubic skipped");
                return Ok(());
            }
            self.emit(
                layer,
                map,
                G::Bezier {
                    poles: [a, u, l, joint],
                },
            )?;
            return self.emit(
                layer,
                map,
                G::Bezier {
                    poles: [joint, r, w, d],
                },
            );
        }
        if self.curves.len() >= MAX_CURVES {
            return Err(CadError::input("outline exceeds 50000 curves"));
        }
        let Ok(geometry) = map.curve(&geometry) else {
            self.report.note("invalid geometry skipped");
            return Ok(());
        };
        if geometry.validate().is_err() || bounds(&geometry).is_err() {
            self.report.note("invalid geometry skipped");
            return Ok(());
        }
        let layer = if layer.len() > 120
            || (self.report.layers.len() >= 128 && !self.report.layers.contains_key(layer))
        {
            "other"
        } else {
            layer
        };
        *self.report.layers.entry(layer.to_owned()).or_default() += 1;
        self.curves.push(SketchCurve {
            id: StableEntityId::new(),
            construction: false,
            projection: None,
            geometry,
        });
        Ok(())
    }
}

impl Outline {
    pub fn read(path: &Path, layer: Option<&str>, cancel: &CancelToken) -> Result<Self> {
        cancel.check()?;
        if !path.is_file() {
            return Err(CadError::input("select a regular DXF or SVG file"));
        }
        let mut buf = Vec::new();
        std::fs::File::open(path)?
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut buf)?;
        Self::parse(
            path.extension().and_then(|s| s.to_str()).unwrap_or(""),
            &buf,
            layer,
            cancel,
        )
    }
    pub fn parse(
        extension: &str,
        bytes: &[u8],
        layer: Option<&str>,
        cancel: &CancelToken,
    ) -> Result<Self> {
        cancel.check()?;
        if bytes.len() > MAX_BYTES {
            return Err(CadError::input("outline exceeds 8 MiB"));
        }
        let text = std::str::from_utf8(bytes)
            .map_err(|_| CadError::input("expected UTF-8 SVG or text DXF"))?
            .trim_start_matches('\u{feff}');
        let mut reader = Reader {
            report: Report::default(),
            curves: vec![],
            cancel,
            layer,
            work: 2_000_000,
        };
        match extension.to_ascii_lowercase().as_str() {
            "dxf" => dxf::parse(text, &mut reader)?,
            "svg" => svg::parse(text, &mut reader)?,
            _ => return Err(CadError::input("choose a .dxf or .svg file")),
        }
        let mut lo = p(f64::INFINITY, f64::INFINITY);
        let mut hi = mul(lo, -1.);
        for curve in &reader.curves {
            let [a, b] = bounds(&curve.geometry)?;
            lo = p(lo.x.min(a.x), lo.y.min(a.y));
            hi = p(hi.x.max(b.x), hi.y.max(b.y));
        }
        if reader.curves.is_empty() {
            return Err(CadError::input(reader.report.summary(0)));
        }
        Ok(Self {
            bounds: [lo, hi],
            curves: reader.curves,
            report: reader.report,
        })
    }
    pub fn curves(&self) -> &[SketchCurve] {
        &self.curves
    }
    /// One part per thousand of the placed drawing, capped below fine webs.
    pub fn default_join_mm(&self, scale: f64) -> f64 {
        let [a, b] = self.bounds;
        let gap = ((b.x - a.x).max(b.y - a.y) * scale * 0.001).clamp(JOIN_MM, 0.02);
        // Keep the effective default identical to the editable value.
        (gap * 1e7).round() / 1e7
    }
    /// Identities are minted once per read, and survive every preview transform.
    pub fn place(
        &self,
        placement: Placement,
        cancel: &CancelToken,
    ) -> Result<(Vec<SketchCurve>, Report)> {
        self.place_with_join(placement, self.default_join_mm(placement.scale), cancel)
    }
    /// The gap is always measured in sketch millimetres after placement.
    pub fn place_with_join(
        &self,
        placement: Placement,
        join_mm: f64,
        cancel: &CancelToken,
    ) -> Result<(Vec<SketchCurve>, Report)> {
        self.place_reviewed(placement, join_mm, LinePolicy::Exact, cancel)
    }

    /// Review and insertion use the same line policy at the final scale.
    pub fn place_reviewed(
        &self,
        placement: Placement,
        join_mm: f64,
        policy: LinePolicy,
        cancel: &CancelToken,
    ) -> Result<(Vec<SketchCurve>, Report)> {
        if !join_mm.is_finite() || join_mm < 0. {
            return Err(CadError::input("use a finite, nonnegative join gap in mm"));
        }
        if !placement.scale.is_finite() || placement.scale <= 0. || !placement.radians.is_finite() {
            return Err(CadError::input("use a positive scale and finite rotation"));
        }
        let mut report = self.report.clone();
        report.join_mm = join_mm.max(JOIN_MM);
        let mut curves = self.curves.clone();
        let map = placement.map();
        for curve in &mut curves {
            cancel.check()?;
            curve.geometry = map.curve(&curve.geometry)?;
            curve.geometry.validate()?;
            bounds(&curve.geometry)?;
        }
        welding::check(&mut curves, &mut report, policy, cancel)?;
        if curves.is_empty() {
            return Err(CadError::input(report.summary(0)));
        }
        Ok((curves, report))
    }
}
#[cfg(test)]
mod tests;
