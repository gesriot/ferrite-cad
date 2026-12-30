// SPDX-License-Identifier: MIT
//! Reserve the visible strokes first, then dimensions and finally icons.
//! Each row is a bit set in screen points, independent of display density.
use egui::{Pos2, Rect, Vec2, vec2};

const STEP: f32 = 2.;

pub(super) struct Layout {
    clip: Rect,
    stride: usize,
    rows: Vec<u64>,
}

impl Layout {
    pub fn new(clip: Rect) -> Self {
        let stride = ((clip.width() / STEP) as usize + 1).div_ceil(64);
        let mut layout = Self {
            clip,
            stride,
            rows: vec![0; stride * ((clip.height() / STEP) as usize + 1)],
        };
        if let Some(bounds) = crate::interface_frame::indicator_bounds(clip) {
            layout.reserve(bounds);
        }
        layout
    }

    fn cells(&self, rect: Rect) -> (usize, usize, usize, usize) {
        let to_cell = |p: Pos2| (p - self.clip.min) / STEP;
        let lo = to_cell(rect.min);
        let hi = to_cell(rect.max);
        (lo.x as usize, hi.x as usize, lo.y as usize, hi.y as usize)
    }

    fn reserve(&mut self, rect: Rect) {
        let rect = rect.intersect(self.clip);
        if !rect.is_positive() {
            return;
        }
        let (x, u, y, v) = self.cells(rect);
        for col in x / 64..=u / 64 {
            let bits = mask(col, x, u);
            for row in y..=v {
                self.rows[row * self.stride + col] |= bits;
            }
        }
    }

    fn vacant(&self, rect: Rect) -> bool {
        if !self.clip.contains_rect(rect) {
            return false;
        }
        let (x, u, y, v) = self.cells(rect);
        (x / 64..=u / 64).all(|col| {
            let bits = mask(col, x, u);
            (y..=v).all(|row| self.rows[row * self.stride + col] & bits == 0)
        })
    }

    pub fn handle(&mut self, p: Pos2) {
        self.reserve(Rect::from_center_size(p, Vec2::splat(11.)));
    }

    /// False if the segment stays outside the viewport.
    pub fn stroke(&mut self, a: Pos2, b: Pos2) -> bool {
        // Clip before sampling. A far zoom can make a short segment millions
        // of points long, including when both ends are outside the viewport.
        let bounds = self.clip.expand(4.);
        if !bounds.is_positive() {
            return false;
        }
        let (mut lo, mut hi) = (0f32, 1f32);
        for axis in 0..2 {
            let delta = b[axis] - a[axis];
            if delta == 0. {
                if a[axis] < bounds.min[axis] || a[axis] > bounds.max[axis] {
                    return false;
                }
            } else {
                let u = (bounds.min[axis] - a[axis]) / delta;
                let v = (bounds.max[axis] - a[axis]) / delta;
                lo = lo.max(u.min(v));
                hi = hi.min(u.max(v));
            }
        }
        if lo > hi {
            return false;
        }
        let count = ((hi - lo) * (b - a).length() / STEP)
            .ceil()
            .clamp(1., bounds.size().length()) as usize;
        for i in 0..=count {
            let p = a.lerp(b, lo + (hi - lo) * i as f32 / count as f32);
            self.reserve(Rect::from_center_size(p, Vec2::splat(7.)));
        }
        true
    }

    // Give equal-sized icons a common pitch. A crowded corner then takes
    // one candidate per free slot, without wasting gaps between icons.
    pub fn icon(&mut self, anchor: Pos2, compact: bool) -> Option<Rect> {
        let pitch = if compact { 12. } else { 16. };
        let first = self.clip.min + Vec2::splat(pitch * 0.5);
        let cell = ((self.clip.clamp(anchor) - first) / pitch).round();
        self.nearest(first + cell * pitch, Vec2::splat(pitch - STEP), pitch)
    }

    pub fn place(&mut self, anchor: Pos2, size: Vec2, preferred: Vec2) -> Option<Rect> {
        if self.clip.width() < size.x || self.clip.height() < size.y {
            return None;
        }
        let centers = self.clip.shrink2(size / 2.);
        let at = centers.clamp(anchor);
        let preferred = Rect::from_center_size(centers.clamp(anchor + preferred), size);
        if self.vacant(preferred) {
            self.reserve(preferred);
            return Some(preferred);
        }
        self.nearest(at, size, 6.)
    }

    fn nearest(&mut self, at: Pos2, size: Vec2, step: f32) -> Option<Rect> {
        // Search nearby first. Testing a candidate costs only the rows of
        // its own box, even when hundreds of other boxes are already placed.
        let limit = (self.clip.size().max_elem() / step).ceil() as i32;
        for ring in 0..=limit {
            for i in -ring..=ring {
                for (x, y) in [(i, -ring), (i, ring), (ring, i), (-ring, i)] {
                    let p = at + vec2(x as f32, y as f32) * step;
                    let r = Rect::from_center_size(p, size);
                    if self.vacant(r) {
                        self.reserve(r);
                        return Some(r);
                    }
                }
            }
        }
        None
    }
}

fn mask(col: usize, x: usize, u: usize) -> u64 {
    (u64::MAX << x.saturating_sub(col * 64)) & (u64::MAX >> (col * 64 + 63).saturating_sub(u))
}
