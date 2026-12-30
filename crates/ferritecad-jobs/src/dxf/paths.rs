// SPDX-License-Identifier: MIT
//! Weld endpoint incidences once, before converting the units. Keep circles
//! whole. A vertex owns the bulge of its outgoing segment, including at a seam.
use ferritecad_document::Point2 as P;
use ferritecad_types::{CadError, Result, Unit};
use std::collections::BTreeMap;
use std::fmt::Write;

struct Edge {
    ends: [usize; 2],
    bulge: f64,
    used: bool,
}

struct Node {
    p: P,
    incident: Vec<usize>,
    elliptic_ends: usize,
}

pub(super) struct Paths {
    eps: f64,
    nodes: Vec<Node>,
    cells: BTreeMap<(i64, i64), Vec<usize>>,
    edges: Vec<Edge>,
    ellipses: Vec<ferritecad_kernel::Ellipse>,
    circles: Vec<(P, f64)>,
}

impl Paths {
    pub fn new(eps: f64) -> Self {
        Self {
            eps,
            nodes: Vec::new(),
            cells: BTreeMap::new(),
            edges: Vec::new(),
            ellipses: Vec::new(),
            circles: Vec::new(),
        }
    }

    fn node(&mut self, p: P) -> Result<usize> {
        let cell = |x: f64| (x / self.eps).floor() as i64;
        let (x, y) = (cell(p.x), cell(p.y));
        let mut found = None;
        for i in x.saturating_sub(1)..=x.saturating_add(1) {
            for j in y.saturating_sub(1)..=y.saturating_add(1) {
                for &k in self.cells.get(&(i, j)).into_iter().flatten() {
                    let q = self.nodes[k].p;
                    if (p.x - q.x).hypot(p.y - q.y) <= self.eps && found.replace(k).is_some() {
                        return Err(CadError::input(
                            "ambiguous contour joint within the modelling tolerance",
                        ));
                    }
                }
            }
        }
        if let Some(k) = found {
            return Ok(k);
        }
        let id = self.nodes.len();
        self.cells.entry((x, y)).or_default().push(id);
        self.nodes.push(Node {
            p,
            incident: Vec::new(),
            elliptic_ends: 0,
        });
        Ok(id)
    }

    pub fn ellipse(&mut self, e: ferritecad_kernel::Ellipse) -> Result<()> {
        e.validate()?;
        if let Some(span) = e.trim {
            for p in span.map(|t| e.point(t)) {
                let index = self.node(P { x: p.x, y: p.y })?;
                self.nodes[index].elliptic_ends += 1;
            }
        }
        self.ellipses.push(e);
        Ok(())
    }

    pub fn circle(&mut self, center: P, radius: f64) {
        self.circles.push((center, radius));
    }

    pub fn segment(&mut self, a: P, b: P, sweep: f64) -> Result<()> {
        let ends = [self.node(a)?, self.node(b)?];
        if ends[0] == ends[1] {
            return Err(CadError::input(
                "a contour segment collapses at the modelling tolerance",
            ));
        }
        for k in ends {
            self.nodes[k].incident.push(self.edges.len());
        }
        let bulge = (sweep / 4.).tan();
        self.edges.push(Edge {
            ends,
            bulge,
            used: false,
        });
        Ok(())
    }

    // Follow degree-two chains in either direction. A branch in an open
    // drawing ends a path instead of silently choosing a cutting order.
    fn walk(&mut self, start: usize, mut edge: usize) -> (Vec<(P, f64)>, bool) {
        let mut path = Vec::new();
        let mut at = start;
        loop {
            let e = &mut self.edges[edge];
            e.used = true;
            let forward = e.ends[0] == at;
            path.push((self.nodes[at].p, if forward { e.bulge } else { -e.bulge }));
            at = e.ends[usize::from(forward)];
            if at == start {
                return (path, true);
            }
            let next = &self.nodes[at].incident;
            if next.len() != 2 || self.nodes[at].elliptic_ends != 0 {
                path.push((self.nodes[at].p, 0.));
                return (path, false);
            }
            edge = if next[0] == edge { next[1] } else { next[0] };
        }
    }

    pub fn encode(mut self, unit: Unit, require_closed: bool) -> Result<(Vec<u8>, usize)> {
        let code = match unit {
            Unit::Millimeter => 4,
            Unit::Centimeter => 5,
            Unit::Meter => 6,
            Unit::Inch => 1,
            Unit::Foot => 2,
            _ => return Err(CadError::input("DXF needs a length unit")),
        };
        let scale = unit.per_base_unit();
        let mut out = format!(
            "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1015\n9\n$INSUNITS\n70\n{code}\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n"
        );
        if require_closed
            && self
                .nodes
                .iter()
                .any(|n| !(n.incident.len() + n.elliptic_ends).is_multiple_of(2))
        {
            return Err(CadError::input("a planar face boundary is open"));
        }
        let mut count = 0;
        for &(center, radius) in &self.circles {
            count += 1;
            writeln!(out,"0\nCIRCLE\n5\n{:X}\n100\nAcDbEntity\n8\n0\n100\nAcDbCircle\n10\n{}\n20\n{}\n30\n0\n40\n{}",256+count,center.x/scale,center.y/scale,radius/scale).expect("String");
        }
        for e in &self.ellipses {
            use std::f64::consts::{FRAC_PI_2, TAU};
            count += 1;
            let turn = if e.a < e.b { FRAC_PI_2 } else { 0. };
            let u = e.vector(turn);
            let (start, end) = if let Some([a, b]) = e.trim {
                let first = (a.min(b) - turn).rem_euclid(TAU);
                (first, (first + (b - a).abs()).rem_euclid(TAU))
            } else {
                (0., TAU)
            };
            writeln!(out,"0\nELLIPSE\n5\n{:X}\n100\nAcDbEntity\n8\n0\n100\nAcDbEllipse\n10\n{}\n20\n{}\n30\n0\n11\n{}\n21\n{}\n31\n0\n40\n{}\n41\n{start}\n42\n{end}",256+count,e.center.x/scale,e.center.y/scale,u.x/scale,u.y/scale,e.a.min(e.b)/e.a.max(e.b)).expect("String");
        }
        for loops in [false, true] {
            for start in 0..self.nodes.len() {
                if (self.nodes[start].incident.len() == 2 && self.nodes[start].elliptic_ends == 0)
                    != loops
                {
                    continue;
                }
                for i in 0..self.nodes[start].incident.len() {
                    let first = self.nodes[start].incident[i];
                    if self.edges[first].used {
                        continue;
                    }
                    let (path, closed) = self.walk(start, first);
                    count += 1;
                    writeln!(out,"0\nLWPOLYLINE\n5\n{:X}\n100\nAcDbEntity\n8\n0\n100\nAcDbPolyline\n90\n{}\n70\n{}",256+count,path.len(),u8::from(closed)).expect("String");
                    for (p, bulge) in path {
                        writeln!(out, "10\n{}\n20\n{}\n42\n{bulge}", p.x / scale, p.y / scale)
                            .expect("String");
                    }
                }
            }
        }
        if count == 0 {
            return Err(CadError::input("no cutting curves to export"));
        }
        out.push_str("0\nENDSEC\n0\nEOF\n");
        Ok((out.into_bytes(), count))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reversed_arc_closes_on_the_first_vertex_with_the_opposite_bulge() -> Result<()> {
        let mut drawing = Paths::new(1e-7);
        let a = P::new(0., 0.)?;
        let b = P::new(2., 0.)?;
        drawing.segment(a, b, 0.)?;
        drawing.segment(P::new(0., 1e-10)?, b, std::f64::consts::PI)?;
        let (bytes, count) = drawing.encode(Unit::Millimeter, true)?;
        assert_eq!(count, 1);
        let text = String::from_utf8(bytes).expect("ASCII");
        assert!(text.contains("90\n2\n70\n1\n"));
        let bulge = text
            .split("\n42\n")
            .nth(2)
            .expect("closing bulge")
            .lines()
            .next()
            .expect("number")
            .parse::<f64>()
            .expect("signed value");
        assert!((bulge + 1.).abs() < 1e-14);
        Ok(())
    }
}
