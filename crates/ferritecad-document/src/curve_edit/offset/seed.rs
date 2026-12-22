// SPDX-License-Identifier: MIT
use super::{At, Id, LineSide, OffsetChain, Path, Rule, Sketch};
use ferritecad_types::Result;
use std::collections::BTreeMap;

/// Saved targets let a sketch edit distinguish a changed dimension from a
/// newly drawn chain. Parameter names and expression spelling play no role.
#[derive(Default)]
pub(crate) struct OffsetTargets(BTreeMap<Id, f64>);

impl OffsetTargets {
    pub(crate) fn read(sketch: &Sketch) -> Self {
        Self(
            sketch
                .constraints
                .iter()
                .filter_map(|c| match &c.rule {
                    Rule::RadiusDifference { distance, .. }
                    | Rule::PointLineDistance { distance, .. } => Some((c.id, distance.value())),
                    _ => None,
                })
                .collect(),
        )
    }

    // A symmetric solve can move both sides of a free wall. Supply a seed
    // by shifting only the connected copy, using its directed relations.
    pub(crate) fn seed(&mut self, sketch: &mut Sketch, eps: f64) -> Result<()> {
        let next = Self::read(sketch);
        let mut shifts = BTreeMap::new();
        for c in &sketch.constraints {
            let Some(old) = self.0.get(&c.id) else {
                continue;
            };
            let Some(new) = next.0.get(&c.id) else {
                continue;
            };
            let delta = new - old;
            if delta.abs() <= eps || *new <= 0. {
                continue;
            }
            let (id, shift) = match &c.rule {
                Rule::PointLineDistance {
                    point, line, side, ..
                } if point.at == At::Start => {
                    let Some(reversed) = sketch.constraints.iter().find_map(|c| match &c.rule {
                        Rule::Parallel { a, b }
                            if a.from.curve == *line
                                && b.from == *point
                                && b.to.curve == point.curve
                                && a.to.curve == *line =>
                        {
                            Some(a.from.at == At::End)
                        }
                        _ => None,
                    }) else {
                        continue;
                    };
                    (
                        point.curve,
                        if (*side == LineSide::Left) != reversed {
                            delta
                        } else {
                            -delta
                        },
                    )
                }
                Rule::RadiusDifference { copy, side, .. } => {
                    let Some(sign) = sketch
                        .curves
                        .iter()
                        .find(|c| c.id == *copy)
                        .and_then(|c| Path::new(&c.geometry, eps)?.sweep_sign())
                    else {
                        continue;
                    };
                    (*copy, -sign * side.signed(delta))
                }
                _ => continue,
            };
            shifts.insert(id, shift);
        }
        *self = next;
        if shifts.is_empty() {
            return Ok(());
        }
        let copies: Vec<_> = sketch
            .curves
            .iter()
            .filter(|c| shifts.contains_key(&c.id))
            .cloned()
            .collect();
        while let Some((id, shift)) = shifts.pop_first() {
            let Ok(chain) = OffsetChain::connected(&copies, id, eps) else {
                continue;
            };
            let mut consistent = true;
            for m in &chain.members {
                if m.id != id {
                    consistent &= shifts
                        .remove(&m.id)
                        .is_some_and(|d| (d - shift).abs() <= eps && !m.reversed);
                }
            }
            if !consistent {
                continue;
            }
            let left = chain.left_side();
            let pieces =
                chain.preview(shift.abs(), if shift > 0. { left } else { left.opposite() })?;
            for (id, geometry) in chain.curves().zip(pieces) {
                sketch
                    .curves
                    .iter_mut()
                    .find(|c| c.id == id)
                    .expect("selected")
                    .geometry = geometry;
            }
        }
        Ok(())
    }
}
