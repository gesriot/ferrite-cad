// SPDX-License-Identifier: MIT
//! Keep the longer line, with input order breaking ties. The shorter
//! line can lose a prefix, a suffix, or both, never an interior interval.
//! This preserves the identity and direction of every surviving portion.
use super::*;

struct Span {
    index: usize,
    start: P,
    end: P,
    length: f64,
}

impl Span {
    fn left(&self) -> f64 {
        self.start.x.min(self.end.x)
    }

    fn covered_by(&self, other: &Span, keep: &mut (f64, f64)) -> bool {
        let axis = mul(sub(self.end, self.start), 1. / self.length);
        let project = |q: P| {
            let v = sub(q, self.start);
            let distance = v.x * axis.y - v.y * axis.x;
            (distance.abs() <= JOIN_MM).then_some(v.x * axis.x + v.y * axis.y)
        };
        let (Some(a), Some(b)) = (project(other.start), project(other.end)) else {
            return false;
        };
        let (lo, hi) = (a.min(b).max(0.), a.max(b).min(self.length));
        if hi - lo <= JOIN_MM {
            return false;
        }
        if lo <= JOIN_MM {
            keep.0 = keep.0.max(hi);
        } else if hi >= self.length - JOIN_MM {
            keep.1 = keep.1.min(lo);
        } else {
            return false;
        }
        true
    }
}

pub(super) fn review(
    curves: &mut Vec<SketchCurve>,
    report: &mut Report,
    policy: LinePolicy,
    cancel: &CancelToken,
) -> Result<()> {
    let mut spans = Vec::new();
    let mut keep = vec![(0., 0.); curves.len()];
    for (index, curve) in curves.iter().enumerate() {
        if let G::Line { start, end } = curve.geometry {
            let length = len(sub(end, start));
            keep[index].1 = length;
            spans.push(Span {
                index,
                start,
                end,
                length,
            });
        }
    }
    spans.sort_by(|a, b| a.left().total_cmp(&b.left()));
    let mut budget = 2_000_000;
    for (i, a) in spans.iter().enumerate() {
        cancel.check()?;
        for b in &spans[i + 1..] {
            if b.left() > a.start.x.max(a.end.x) + JOIN_MM {
                break;
            }
            if budget == 0 {
                report.repeated.clear();
                report.note("overlap check incomplete (dense drawing)");
                return Ok(());
            }
            budget -= 1;
            let (short, long) =
                if a.length < b.length || (a.length == b.length && a.index > b.index) {
                    (a, b)
                } else {
                    (b, a)
                };
            if short.covered_by(long, &mut keep[short.index]) {
                report.repeated.extend([short.index, long.index]);
            }
        }
    }
    if policy == LinePolicy::RemoveOverlaps {
        let mut removed = BTreeSet::new();
        for span in spans {
            let (lo, hi) = keep[span.index];
            if lo == 0. && hi == span.length {
                continue;
            }
            if hi - lo <= JOIN_MM {
                removed.insert(span.index);
            } else {
                let at = |t| add(span.start, mul(sub(span.end, span.start), t / span.length));
                curves[span.index].geometry = line(at(lo), at(hi));
            }
            report.note("repeated line portions removed");
        }
        let mut index = 0;
        curves.retain(|_| {
            let retain = !removed.contains(&index);
            index += 1;
            retain
        });
        report.repeated.clear();
    }
    Ok(())
}
