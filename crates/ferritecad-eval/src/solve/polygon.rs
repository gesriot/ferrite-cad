// SPDX-License-Identifier: MIT
//! Equal chords fix the magnitude of the central turn but admit a walk
//! that reverses direction. Keep the winding of a regular starting loop.
use super::{
    Point2, Sketch, SketchConstraintRule as R, SketchGeometry as G, SketchPointRef as P,
    SketchPointSelector::{Center, End, Start},
    SketchSegmentRef,
};
use ferritecad_document::LineSide;
use ferritecad_types::StableEntityId as Id;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::TAU;

struct Loop {
    circle: usize,
    edges: Vec<usize>,
    apothem: f64,
}

fn edge(id: Id) -> SketchSegmentRef {
    SketchSegmentRef::new(P::new(id, Start), P::new(id, End))
}

impl Loop {
    fn read(sketch: &Sketch, circle: Id, first: Id, apothem: f64) -> Option<Self> {
        let index = |id| {
            sketch
                .curves
                .iter()
                .position(|c| c.id == id && c.projection.is_none())
        };
        let center = index(circle)?;
        if !sketch.curves[center].construction {
            return None;
        }
        let G::Circle { radius, .. } = sketch.curves[center].geometry else {
            return None;
        };
        let mut next = BTreeMap::new();
        let mut on = BTreeSet::new();
        let mut equal = BTreeSet::from([first]);
        for c in &sketch.constraints {
            match c.rule {
                R::PointOnCurve { point, curve } if curve == circle && point.at == Start => {
                    on.insert(point.curve);
                }
                R::Coincident { a, b } if a.at == End && b.at == Start => {
                    next.insert(a.curve, b.curve);
                }
                R::EqualLength { a, b } if a == edge(first) && b == edge(b.from.curve) => {
                    equal.insert(b.from.curve);
                }
                _ => {}
            }
        }
        if on.len() < 3 || on != equal {
            return None;
        }
        let mut edges = Vec::new();
        let mut id = first;
        while on.remove(&id) {
            edges.push(index(id)?);
            id = *next.get(&id)?;
        }
        if id != first || !on.is_empty() {
            return None;
        }
        let ring = Self {
            circle: center,
            edges,
            apothem,
        };
        let old = radius * (ring.step() / 2.).cos();
        if (old - apothem).abs() <= 1e-10 * old || !ring.regular(sketch) {
            return None;
        }
        Some(ring)
    }

    fn step(&self) -> f64 {
        TAU / self.edges.len() as f64
    }

    fn regular(&self, sketch: &Sketch) -> bool {
        let G::Circle { center, radius } = sketch.curves[self.circle].geometry else {
            return false;
        };
        let (sin, cos) = self.step().sin_cos();
        self.edges.iter().enumerate().all(|(i, &index)| {
            let next = self.edges[(i + 1) % self.edges.len()];
            let (G::Line { start, end }, G::Line { start: joint, .. }) = (
                &sketch.curves[index].geometry,
                &sketch.curves[next].geometry,
            ) else {
                return false;
            };
            let (x, y) = (start.x - center.x, start.y - center.y);
            let eps = radius * 1e-7;
            (x.hypot(y) - radius).abs() <= eps
                && (end.x - joint.x).hypot(end.y - joint.y) <= eps
                && (end.x - center.x - x * cos + y * sin)
                    .hypot(end.y - center.y - x * sin - y * cos)
                    <= eps
        })
    }

    fn seed(&self, sketch: &mut Sketch) {
        let G::Circle { center, .. } = sketch.curves[self.circle].geometry else {
            return;
        };
        let G::Line { start, .. } = sketch.curves[self.edges[0]].geometry else {
            return;
        };
        let radius = self.apothem / (self.step() / 2.).cos();
        let phase = (start.y - center.y).atan2(start.x - center.x);
        let vertices: Vec<_> = (0..self.edges.len())
            .map(|i| {
                let (s, c) = (phase + self.step() * i as f64).sin_cos();
                Point2 {
                    x: center.x + radius * c,
                    y: center.y + radius * s,
                }
            })
            .collect();
        sketch.curves[self.circle].geometry = G::Circle { center, radius };
        for (i, &edge) in self.edges.iter().enumerate() {
            sketch.curves[edge].geometry = G::Line {
                start: vertices[i],
                end: vertices[(i + 1) % vertices.len()],
            };
        }
    }
}

pub(super) fn retry(sketch: &Sketch, direct: Option<&Sketch>) -> Option<Sketch> {
    let mut seed = None;
    for c in &sketch.constraints {
        if let R::PointLineDistance {
            point,
            line,
            side: LineSide::Left,
            ref distance,
        } = c.rule
            && point.at == Center
            && let Some(ring) = Loop::read(sketch, point.curve, line, distance.value())
            && !direct.is_some_and(|s| ring.regular(s))
        {
            ring.seed(seed.get_or_insert_with(|| sketch.clone()));
        }
    }
    seed
}
