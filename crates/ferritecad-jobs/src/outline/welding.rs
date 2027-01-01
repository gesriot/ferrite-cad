// SPDX-License-Identifier: MIT
mod gaps;
mod overlaps;
use super::*;
use std::collections::BTreeSet;

#[derive(Default)]
struct Joints {
    grid: BTreeMap<(i64, i64), Vec<(P, usize)>>,
    count: usize,
}
impl Joints {
    fn snap(&mut self, pt: &mut P) -> usize {
        let x = (pt.x / JOIN_MM).floor() as i64;
        let y = (pt.y / JOIN_MM).floor() as i64;
        for i in x - 1..=x + 1 {
            for j in y - 1..=y + 1 {
                for &(q, id) in self.grid.get(&(i, j)).into_iter().flatten() {
                    if len(sub(q, *pt)) <= JOIN_MM {
                        *pt = q;
                        return id;
                    }
                }
            }
        }
        let id = self.count;
        self.count += 1;
        self.grid.entry((x, y)).or_default().push((*pt, id));
        id
    }
}
pub(super) fn check(
    curves: &mut Vec<SketchCurve>,
    report: &mut Report,
    policy: LinePolicy,
    cancel: &CancelToken,
) -> Result<()> {
    let mut joints = Joints::default();
    // Preserve the original numerical snap and duplicate removal before
    // looking for gaps. The adjustable distance must never erase a short edge.
    for c in curves.iter() {
        if matches!(c.geometry, G::Arc { .. } | G::Ellipse { trim: Some(_), .. }) {
            let edge = ferritecad_eval::segment_geometry(c)?;
            for q in [edge.start()?, edge.end()?] {
                joints.snap(&mut p(q.x, q.y));
            }
        }
    }
    let mut lines = BTreeSet::new();
    curves.retain_mut(|c| {
        match &mut c.geometry {
            G::Line { start, end } => {
                let a = joints.snap(start);
                let b = joints.snap(end);
                if a == b {
                    report.note("zero-length lines skipped");
                    return false;
                }
                if !lines.insert((a.min(b), a.max(b))) {
                    report.note("duplicate lines skipped");
                    return false;
                }
            }
            G::Bezier { poles } => {
                joints.snap(&mut poles[0]);
                joints.snap(&mut poles[3]);
                if poles[0] == poles[3] {
                    report.note("collapsed cubic skipped");
                    return false;
                }
            }
            _ => {}
        }
        true
    });
    if policy != LinePolicy::Exact {
        overlaps::review(curves, report, policy, cancel)?;
    }
    gaps::join(curves, joints, report, cancel)?;
    let mut edges = Vec::new();
    for c in curves.iter() {
        cancel.check()?;
        match ferritecad_eval::segment_geometry(c) {
            Ok(edge) => edges.push((bounds(&c.geometry)?, edge)),
            Err(_) if matches!(c.geometry, G::Bezier { .. }) => {
                report.note("self-intersecting or degenerate cubic")
            }
            Err(e) => return Err(e),
        }
    }
    edges.sort_unstable_by(|a, b| a.0[0].x.total_cmp(&b.0[0].x));
    let mut work = 2_000_000usize;
    for (i, ([a, b], first)) in edges.iter().enumerate() {
        cancel.check()?;
        for ([c, d], second) in &edges[i + 1..] {
            if c.x > b.x + JOIN_MM {
                break;
            }
            if work == 0 {
                report.note("intersection check incomplete (dense drawing)");
                return Ok(());
            }
            work -= 1;
            if c.y > b.y + JOIN_MM || d.y < a.y - JOIN_MM {
                continue;
            }
            if ferritecad_eval::intersects_except_joints(first, second, true) {
                report.note("self-intersections or overlaps (pairs)");
            }
        }
    }
    Ok(())
}
