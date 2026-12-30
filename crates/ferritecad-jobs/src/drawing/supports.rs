// SPDX-License-Identifier: MIT
//! Only uniquely named, measured supports leave the owning kernel thread.
use super::{View, project};
use ferritecad_document::{
    DrawingTarget, EntityKind, ObjectPayload, ObjectRecord, ReferenceMeaning, Screw, Selection,
    Thread,
};
use ferritecad_eval::RebuildResult;
use ferritecad_kernel::{
    GeometryKernel, Measurement, OperationContext, SubShapeKind, ThreadCylinder,
};
use ferritecad_types::{ObjectId, Point3, Result};
use std::collections::{BTreeMap, BTreeSet};

type World = [f64; 3];
fn xyz(p: Point3) -> World {
    [p.x, p.y, p.z]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Callout {
    Through,
    Blind(f64),
    Thread {
        size: f64,
        pitch: f64,
        left: bool,
        depth: f64,
        through: bool,
        external: bool,
    },
}

#[derive(Debug)]
pub(super) struct Support {
    pub points: Vec<World>,
    pub length: Option<f64>,
    pub center: Option<World>,
    pub axis: Option<World>,
    pub radius: Option<f64>,
    pub callout: Option<Callout>,
    pub straight: bool,
    pub full: bool,
}

impl Support {
    /// Acute angle and perpendicular separation of the two infinite
    /// supports, in model space. Circle seams never contribute a direction.
    pub fn relation(&self, other: &Self) -> Option<(f64, f64)> {
        let dot = |a: World, b: World| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let cross = |a: World, b: World| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let length = |v: World| dot(v, v).sqrt();
        let delta = |a: World, b: World| std::array::from_fn(|i| a[i] - b[i]);
        let line = |s: &Self| {
            if let Some(axis) = s.axis {
                return Some((s.center?, axis));
            }
            if !s.straight {
                return None;
            }
            let v = delta(s.points[1], s.points[0]);
            let d = length(v);
            (d > 1e-9).then(|| (s.points[0], v.map(|x| x / d)))
        };
        let ((a, u), (b, v)) = (line(self)?, line(other)?);
        let n = cross(u, v);
        let sin = length(n);
        let d = delta(b, a);
        let distance = if sin < 1e-9 {
            length(cross(d, u))
        } else {
            dot(d, n).abs() / sin
        };
        Some((sin.atan2(dot(u, v).abs()), distance))
    }

    fn wall(wall: ThreadCylinder, callout: Option<Callout>) -> Self {
        Self {
            points: vec![
                wall.origin,
                std::array::from_fn(|i| wall.origin[i] + wall.axis[i] * wall.length),
            ],
            center: Some(wall.origin),
            axis: Some(wall.axis),
            radius: Some(wall.diameter / 2.),
            length: None,
            callout,
            straight: false,
            full: true,
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Model {
    pub threads: BTreeSet<ObjectId>,
    pub cut: Option<ferritecad_document::SectionView>,
    pub profiles: Vec<ferritecad_kernel::DrawingSection>,
    pub members: BTreeMap<DrawingTarget, Support>,
    pub materials: BTreeSet<String>,
    pub names: Vec<String>,
    pub mass: Option<f64>,
    pub results: BTreeMap<ObjectId, ObjectId>,
    pub sizes: BTreeMap<ObjectId, World>,
}

impl Model {
    pub fn collect(
        &mut self,
        object: &ObjectRecord,
        objects: &[ObjectRecord],
        built: &RebuildResult,
        kernel: &mut impl GeometryKernel,
        context: &OperationContext,
    ) -> Result<()> {
        let body = object.id;
        self.threads.extend(
            objects
                .iter()
                .filter(|o| matches!(o.payload, ObjectPayload::Thread(_)))
                .map(|o| o.id),
        );
        let ObjectPayload::Body(info) = &object.payload else {
            return Ok(());
        };
        let Some(shape) = built.shape(body) else {
            return Ok(());
        };
        if let Some(name) = &object.name {
            self.names.push(name.clone())
        }
        if let Measurement::Body {
            dimensions, volume, ..
        } = kernel.measure(shape, None)?
        {
            self.sizes.insert(body, dimensions);
            if let Some(m) = &info.material {
                self.materials.insert(m.name().to_owned());
                self.mass = self.mass.map(|sum| sum + volume * m.density_kg_m3() * 1e-6);
            } else {
                self.mass = None;
            }
        }
        let topology = built.topology();
        let Some((&result, named)) = topology
            .features
            .iter()
            .find(|(id, f)| f.shape() == Some(shape) && !topology.is_inherited_result(**id))
        else {
            return Ok(());
        };
        self.results.insert(body, result);
        for (handle, name) in &named.entities {
            context.check_cancelled()?;
            if handle.kind() == SubShapeKind::Vertex || named.resolve(*name).ok() != Some(*handle) {
                continue;
            }
            let Some(producer) = topology.producer(&name.digest) else {
                continue;
            };
            let kind = if handle.kind() == SubShapeKind::Face {
                EntityKind::Face
            } else {
                EntityKind::Edge
            };
            let target = DrawingTarget {
                body,
                name: ReferenceMeaning {
                    producer,
                    kind,
                    digest: name.digest,
                    selection: Selection::One,
                },
            };
            let support = if kind == EntityKind::Face {
                let Ok(wall) = kernel.thread_cylinder(*handle) else {
                    continue;
                };
                let source = objects
                    .iter()
                    .find(|o| o.id == producer)
                    .map(|o| &o.payload);
                let callout = wall.internal.then(|| {
                    if let Some(ObjectPayload::Hole(h)) = source
                        && (h.diameter.value() - wall.diameter).abs() < 1e-7
                        && let Some(Screw::Tapped { size, pitch }) = h.screw
                    {
                        Callout::Thread {
                            size,
                            pitch,
                            left: false,
                            depth: wall.length,
                            through: wall.through,
                            external: false,
                        }
                    } else if wall.through {
                        Callout::Through
                    } else {
                        Callout::Blind(wall.length)
                    }
                });
                Support::wall(wall, callout)
            } else {
                let analytic = kernel.analytic_edge(*handle).ok();
                let circle = analytic.and_then(|e| e.circle);
                let straight = analytic.is_some() && circle.is_none();
                let points = if let Some(edge) = analytic.filter(|_| straight) {
                    vec![
                        xyz(kernel.vertex_point(edge.ends[0])?),
                        xyz(kernel.vertex_point(edge.ends[1])?),
                    ]
                } else if let Ok(path) = kernel.edge_polyline(*handle, 0.01) {
                    path.into_iter().map(xyz).collect()
                } else {
                    continue;
                };
                if points.len() < 2 {
                    continue;
                }
                let Measurement::Edge { length, radius } = kernel.measure(shape, Some(*handle))?
                else {
                    continue;
                };
                Support {
                    points,
                    length: Some(length),
                    radius,
                    center: circle.map(|c| xyz(c.center)),
                    axis: circle.map(|c| [c.normal.x, c.normal.y, c.normal.z]),
                    straight,
                    full: circle.is_some_and(|c| (c.sweep - std::f64::consts::TAU).abs() < 1e-7),
                    callout: None,
                }
            };
            self.members.insert(target, support);
        }
        Ok(())
    }

    pub fn thread(&mut self, body: ObjectId, t: &Thread, mut wall: ThreadCylinder) {
        // A modeled thread can consume its entire cylindrical input. The thread
        // itself uniquely resolves this name on its predecessor on each rebuild.
        let target = DrawingTarget {
            body,
            name: t.faces[0].meaning,
        };
        if t.spec.reversed {
            wall.origin = std::array::from_fn(|i| wall.origin[i] + wall.axis[i] * wall.length);
            wall.axis = wall.axis.map(|v| -v);
        }
        wall.length = t.spec.length_mm.unwrap_or(wall.length);
        let note = Callout::Thread {
            size: t.spec.size,
            pitch: t.spec.pitch,
            left: t.spec.left_handed,
            depth: wall.length,
            through: wall.through && t.spec.length_mm.is_none(),
            external: !wall.internal,
        };
        self.members.insert(target, Support::wall(wall, Some(note)));
    }
}

#[derive(Debug)]
pub struct Pick {
    pub target: DrawingTarget,
    pub view: View,
    /// Larger values are closer to the viewer. Break ties between
    /// coincident projections before committing a named reference.
    pub depth: f64,
    pub path: Vec<[f64; 2]>,
    pub center: Option<[f64; 2]>,
    pub radius: Option<f64>,
    pub callout: bool,
    pub straight: bool,
}

impl Support {
    pub fn pick(
        &self,
        target: DrawingTarget,
        view: View,
        place: impl Fn([f64; 2]) -> [f64; 2],
        scale: f64,
    ) -> Pick {
        let center = self.center.map(|c| place(project(view, c)));
        let radius = self.radius.filter(|_| {
            self.axis.is_some_and(|a| {
                let [x, y] = project(view, a);
                x.hypot(y) < 1e-7
            })
        });
        let path = if let (Some([x, y]), Some(r), None) = (center, radius, self.length) {
            (0..=96)
                .map(|i| {
                    let a = std::f64::consts::TAU * f64::from(i) / 96.;
                    [x + r * scale * a.cos(), y + r * scale * a.sin()]
                })
                .collect()
        } else {
            self.points
                .iter()
                .map(|&p| place(project(view, p)))
                .collect()
        };
        Pick {
            target,
            view,
            depth: self
                .points
                .iter()
                .map(|&[x, y, z]| match view {
                    View::Front => -y,
                    View::Right => x,
                    View::Top => z,
                    View::Isometric => (x - y + z) / 3_f64.sqrt(),
                })
                .fold(f64::NEG_INFINITY, f64::max),
            path,
            center,
            radius: radius.map(|r| r * scale),
            callout: self.callout.is_some(),
            straight: self.straight,
        }
    }
}
