// SPDX-License-Identifier: MIT
//! Portable, unhinted outlines. Only an explicit edit reads font bytes.
mod outline;
use crate::{Expression, Point2 as P};
use ferritecad_types::{
    CadError, CanonicalHasher, ContentHash, Result, StableEntityId as Id, normalize_f64,
};
use serde::{Deserialize, Serialize};
use skrifa::{
    FontRef, MetadataProvider,
    instance::{LocationRef, Size},
    outline::{DrawSettings, OutlinePen},
};
use std::{collections::BTreeSet, io::Read, path::Path};

const UBUNTU: &[u8] = include_bytes!("../fonts/Ubuntu-Light.ttf");
const MAX_FONT_BYTES: u64 = 64 * 1024 * 1024;
const MAX_SPANS: usize = 16384;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Identify the exact face without saving a machine-specific path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextFont {
    pub name: String,
    pub index: u32,
    pub digest: ContentHash,
}

#[derive(Debug, Clone)]
pub struct FontData {
    pub face: TextFont,
    bytes: std::borrow::Cow<'static, [u8]>,
}

impl FontData {
    pub fn ubuntu() -> Self {
        Self {
            face: TextFont {
                name: "Ubuntu Light".into(),
                index: 0,
                digest: ContentHash::of_bytes(UBUNTU),
            },
            bytes: UBUNTU.into(),
        }
    }

    pub fn open(path: &Path, index: u32) -> Result<Self> {
        let mut bytes = vec![];
        std::fs::File::open(path)
            .map_err(|e| {
                CadError::input_because(format!("Cannot open font {}", path.display()), e)
            })?
            .take(MAX_FONT_BYTES + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_FONT_BYTES {
            return Err(CadError::input("Choose a font file up to 64 MiB."));
        }
        let font = font_ref(&bytes, index)?;
        let name = font
            .localized_strings(skrifa::string::StringId::FULL_NAME)
            .english_or_first()
            .map(|name| name.to_string())
            .unwrap_or_else(|| {
                path.file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            });
        Ok(Self {
            face: TextFont {
                name,
                index,
                digest: ContentHash::of_bytes(&bytes),
            },
            bytes: bytes.into(),
        })
    }
}

fn font_ref(bytes: &[u8], index: u32) -> Result<FontRef<'_>> {
    FontRef::from_index(bytes, index).map_err(|_| {
        CadError::input("Cannot read this font face. Choose a valid TrueType or OpenType font.")
    })
}

/// A line uses repeated endpoints. All other spans are exact cubic Béziers.
pub type TextSpan = [P; 4];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Glyph {
    id: Id,
    advance: f64,
    contours: Vec<Vec<TextSpan>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SketchText {
    string: String,
    font: TextFont,
    pub height: Expression,
    pub angle: Expression,
    pub align: TextAlign,
    pub spacing_mm: f64,
    cap: f64,
    leading: f64,
    glyphs: Vec<Glyph>,
}

impl SketchText {
    pub fn string(&self) -> &str {
        &self.string
    }
    pub fn font(&self) -> &TextFont {
        &self.font
    }

    pub fn new(
        string: &str,
        data: &FontData,
        height: Expression,
        angle: Expression,
    ) -> Result<Self> {
        let font = font_ref(&data.bytes, data.face.index)?;
        let size = Size::unscaled();
        let loc = LocationRef::default();
        let metrics = font.metrics(size, loc);
        let cap = metrics
            .cap_height
            .filter(|h| *h > 0.)
            .map(f64::from)
            .unwrap_or(f64::from(metrics.units_per_em));
        let leading = f64::from(metrics.ascent - metrics.descent + metrics.leading).max(cap);
        let advances = font.glyph_metrics(size, loc);
        let map = font.charmap();
        let outlines = font.outline_glyphs();
        let mut glyphs = Vec::new();
        let mut remaining = MAX_SPANS;
        check_string(string)?;
        for ch in string.chars().filter(|&c| c != '\n') {
            let missing = || {
                CadError::input(format!(
                    "{} has no outline for ‘{ch}’ (U+{:04X}). Choose another font.",
                    data.face.name, ch as u32
                ))
            };
            let id = map
                .map(ch)
                .filter(|id| id.to_u32() != 0)
                .ok_or_else(missing)?;
            let mut pen = Pen {
                remaining,
                ..Default::default()
            };
            if let Some(glyph) = outlines.get(id) {
                glyph
                    .draw(DrawSettings::unhinted(size, loc), &mut pen)
                    .map_err(|_| {
                        CadError::input(format!("Cannot read the font outline for ‘{ch}’."))
                    })?;
                pen.close();
            }
            if pen.overflow {
                return Err(CadError::input("Text has too many outline segments."));
            }
            if pen.contours.is_empty() && !ch.is_whitespace() {
                return Err(missing());
            }
            remaining = pen.remaining;
            glyphs.push(Glyph {
                id: Id::new(),
                advance: f64::from(advances.advance_width(id).ok_or_else(missing)?),
                contours: pen.contours,
            });
        }
        let text = Self {
            string: string.into(),
            font: data.face.clone(),
            height,
            angle,
            align: TextAlign::Left,
            spacing_mm: 0.,
            cap,
            leading,
            glyphs,
        };
        text.validate()?;
        Ok(text)
    }

    /// Retain the identity of unchanged neighbours, including across insertion
    /// or deletion. A deliberate font change must supply its own face.
    pub fn edited(&self, string: &str, data: Option<&FontData>, change_font: bool) -> Result<Self> {
        if string == self.string && !change_font {
            return Ok(self.clone());
        }
        let unavailable = || {
            CadError::input(format!(
                "To change the text, locate the original {} font or select a different font.",
                self.font.name
            ))
        };
        let data = data.ok_or_else(unavailable)?;
        if !change_font
            && (self.font.digest != data.face.digest || self.font.index != data.face.index)
        {
            return Err(unavailable());
        }
        let mut new = Self::new(string, data, self.height.clone(), self.angle.clone())?;
        new.spacing_mm = self.spacing_mm;
        new.align = self.align;
        if self.font.digest == new.font.digest && self.font.index == new.font.index {
            let old_chars = self.string.chars().filter(|&c| c != '\n');
            let chars = string.chars().filter(|&c| c != '\n');
            let prefix = old_chars
                .clone()
                .zip(chars.clone())
                .take_while(|(a, b)| a == b)
                .count();
            let suffix = old_chars
                .rev()
                .zip(chars.rev())
                .take_while(|(a, b)| a == b)
                .count()
                .min(self.glyphs.len().min(new.glyphs.len()) - prefix);
            for (a, b) in self.glyphs.iter().zip(&mut new.glyphs).take(prefix) {
                b.id = a.id;
            }
            for (a, b) in self
                .glyphs
                .iter()
                .rev()
                .zip(new.glyphs.iter_mut().rev())
                .take(suffix)
            {
                b.id = a.id;
            }
        }
        Ok(new)
    }

    pub(crate) fn validate(&self) -> Result<()> {
        check_string(&self.string)?;
        normalize_f64(self.angle.value())?;
        normalize_f64(self.spacing_mm)?;
        if normalize_f64(self.height.value())? <= 0. {
            return Err(CadError::input("Enter a positive text height."));
        }
        if normalize_f64(self.cap)? <= 0.
            || normalize_f64(self.leading)? <= 0.
            || self.font.name.trim().is_empty()
            || self.glyphs.len() != self.string.chars().filter(|&c| c != '\n').count()
        {
            return Err(CadError::input("Invalid text metrics or glyph count."));
        }
        let mut ids = BTreeSet::new();
        let mut count = 0;
        for g in &self.glyphs {
            normalize_f64(g.advance)?;
            if !ids.insert(g.id) {
                return Err(CadError::input("Duplicate text glyph identity."));
            }
            for contour in &g.contours {
                count += contour.len();
                if count > MAX_SPANS
                    || contour.is_empty()
                    || contour[0][0] != contour[contour.len() - 1][3]
                    || contour.windows(2).any(|s| s[0][3] != s[1][0])
                {
                    return Err(CadError::input("Invalid or open text outline."));
                }
                for p in contour.iter().flatten() {
                    P::new(p.x, p.y)?;
                }
            }
        }
        Ok(())
    }

    /// Only boundaries that separate filled material from empty space.
    pub fn boundaries(&self, curve: Id, at: P) -> Result<Vec<(Id, TextSpan)>> {
        let spans = self.spans(curve, P::ORIGIN)?;
        let mut edges = outline::boundaries(curve, &spans)?;
        for (_, span) in &mut edges {
            for p in span {
                *p = P::new(p.x + at.x, p.y + at.y)?;
            }
        }
        Ok(edges)
    }

    /// Compact drawing strokes, independent of the model tolerance.
    pub fn strokes(&self, curve: Id, at: P) -> Result<Vec<Vec<P>>> {
        let mut strokes: Vec<Vec<P>> = vec![];
        for (_, s) in self.spans(curve, at)? {
            if strokes.last().and_then(|v| v.last()) != Some(&s[0]) {
                strokes.push(vec![s[0]]);
            }
            let stroke = strokes.last_mut().expect("started contour");
            if !(s[0] == s[1] && s[2] == s[3]) {
                for i in 1..12 {
                    let t = f64::from(i) / 12.;
                    let u = 1. - t;
                    let coord = |f: fn(P) -> f64| {
                        u * u * u * f(s[0])
                            + 3. * u * t * (u * f(s[1]) + t * f(s[2]))
                            + t * t * t * f(s[3])
                    };
                    stroke.push(P::new(coord(|p| p.x), coord(|p| p.y))?);
                }
            }
            stroke.push(s[3]);
        }
        Ok(strokes)
    }

    /// Layout in the oriented sketch frame. Advance includes blank characters.
    pub fn spans(&self, curve: Id, at: P) -> Result<Vec<(Id, TextSpan)>> {
        self.validate()?;
        let scale = self.height.value() / self.cap;
        let (sin, cos) = self.angle.value().sin_cos();
        let mut rest = self.glyphs.as_slice();
        let mut out = vec![];
        for (row, line) in self.string.split('\n').enumerate() {
            let (glyphs, tail) = rest.split_at(line.chars().count());
            rest = tail;
            let width = glyphs.iter().map(|g| g.advance * scale).sum::<f64>()
                + self.spacing_mm * glyphs.len().saturating_sub(1) as f64;
            let mut x = match self.align {
                TextAlign::Left => 0.,
                TextAlign::Center => -width / 2.,
                TextAlign::Right => -width,
            };
            let y = -(row as f64) * self.leading * scale;
            for g in glyphs {
                for (i, span) in g.contours.iter().flatten().enumerate() {
                    let mut placed = *span;
                    for p in &mut placed {
                        let (u, v) = (x + p.x * scale, y + p.y * scale);
                        *p = P::new(at.x + cos * u - sin * v, at.y + sin * u + cos * v)?;
                    }
                    out.push((text_id(curve, g.id, i), placed));
                }
                x += g.advance * scale + self.spacing_mm;
            }
        }
        Ok(out)
    }
}

fn check_string(s: &str) -> Result<()> {
    if s.is_empty() || s.chars().count() > 1024 || s.chars().any(|c| c.is_control() && c != '\n') {
        return Err(CadError::input(
            "Enter 1 to 1024 characters. Use a line break for a new line.",
        ));
    }
    Ok(())
}

fn text_id(curve: Id, glyph: Id, index: usize) -> Id {
    let mut hash = CanonicalHasher::new("sketch.text.span");
    hash.bytes(&curve.to_bytes())
        .bytes(&glyph.to_bytes())
        .u64(index as u64);
    let mut bytes = curve.to_bytes();
    bytes[6..].copy_from_slice(&hash.finish().as_bytes()[..10]);
    bytes[6] = (bytes[6] & 15) | 0x70;
    bytes[8] = (bytes[8] & 63) | 0x80;
    Id::from_bytes(bytes).expect("version and variant set above")
}

#[derive(Default)]
struct Pen {
    contours: Vec<Vec<TextSpan>>,
    path: Vec<TextSpan>,
    last: Option<P>,
    remaining: usize,
    overflow: bool,
}
fn point(x: f32, y: f32) -> P {
    P {
        x: x.into(),
        y: y.into(),
    }
}
impl Pen {
    fn push(&mut self, b: P, c: P, d: P) {
        if self.last == Some(d) && b == d && c == d {
            return;
        }
        if self.remaining == 0 {
            self.overflow = true;
            return;
        }
        self.remaining -= 1;
        self.path.push([self.last.unwrap_or(P::ORIGIN), b, c, d]);
        self.last = Some(d);
    }
}
impl OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.close();
        self.last = Some(point(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let d = point(x, y);
        self.push(self.last.unwrap_or(P::ORIGIN), d, d);
    }
    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let d = point(x, y);
        let q = point(cx, cy);
        let elevate = |p: P| P {
            x: (p.x + 2. * q.x) / 3.,
            y: (p.y + 2. * q.y) / 3.,
        };
        self.push(elevate(self.last.unwrap_or(P::ORIGIN)), elevate(d), d);
    }
    fn curve_to(&mut self, bx: f32, by: f32, cx: f32, cy: f32, x: f32, y: f32) {
        self.push(point(bx, by), point(cx, cy), point(x, y));
    }
    fn close(&mut self) {
        if let Some(first) = self.path.first() {
            let a = first[0];
            if Some(a) != self.last {
                self.push(self.last.unwrap_or(P::ORIGIN), a, a);
            }
            self.contours.push(std::mem::take(&mut self.path));
        }
    }
}

#[cfg(test)]
mod tests;
