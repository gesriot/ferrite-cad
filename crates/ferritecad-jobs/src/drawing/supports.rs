// SPDX-License-Identifier: MIT
//! Only uniquely named, measured supports leave the owning kernel thread.
use super::{View, project};
use ferritecad_document::{
    DrawingTarget, EntityKind, ObjectPayload, ObjectRecord, ReferenceMeaning, Screw, Selection,
    Thread,
};
use ferritecad_eval::RebuildResult;
use ferritecad_kernel::{
    FacePlane, GeometryKernel, Measurement, OperationContext, SubShapeKind, ThreadCylinder,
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
    plane: Option<FacePlane>,
    pub length: Option<f64>,
    pub center: Option<World>,
    pub axis: Option<World>,
    pub radius: Option<f64>,
    pub callout: Option<Callout>,
    pub straight: bool,
    pub full: bool,
}

fn dot(a: World, b: World) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: World, b: World) -> World {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn length(v: World) -> f64 {
    dot(v, v).sqrt()
}
fn delta(a: World, b: World) -> World {
    std::array::from_fn(|i| a[i] - b[i])
}

fn depth(view: View, [x, y, z]: World) -> f64 {
    match view {
        View::Front => -y,
        View::Right => x,
        View::Top => z,
        View::Isometric => (x - y + z) / 3_f64.sqrt(),
    }
}

impl Support {
    fn line(&self) -> Option<(World, World)> {
        if let Some(axis) = self.axis {
            return Some((self.center?, axis));
        }
        if !self.straight {
            return None;
        }
        let v = delta(self.points[1], self.points[0]);
        let d = length(v);
        (d > 1e-9).then(|| (self.points[0], v.map(|x| x / d)))
    }

    fn edge_on(&self, view: View) -> Option<(World, World)> {
        let (point, normal) = if let Some(plane) = self.plane {
            let n = plane.normal();
            (xyz(plane.point()), [n.x, n.y, n.z])
        } else if self.full && self.length.is_some() {
            (self.center?, self.axis?)
        } else {
            return None;
        };
        (depth(view, normal).abs() < 1e-8).then_some((point, normal))
    }

    pub fn separation(
        &self,
        other: &Self,
        view: View,
        same_body: bool,
        end_on: bool,
    ) -> Option<f64> {
        match (self.edge_on(view), other.edge_on(view)) {
            (Some((a, n)), Some((b, m))) => {
                let d = delta(b, a);
                if length(cross(n, m)) > 1e-8 {
                    return None;
                }
                // A pair of rims must belong to one axis. Parallel rims
                // of unrelated holes must never specify a thickness.
                if self.plane.is_none()
                    && other.plane.is_none()
                    && (!same_body || length(cross(d, n)) > 1e-7)
                {
                    return None;
                }
                Some(dot(d, n).abs())
            }
            (Some((a, n)), None) | (None, Some((a, n))) => {
                let line = if self.edge_on(view).is_some() {
                    other
                } else {
                    self
                };
                let (b, v) = line.line()?;
                (dot(n, v).abs() < 1e-8).then(|| dot(delta(a, b), n).abs())
            }
            (None, None) => {
                let (angle, distance) = self.relation(other)?;
                (end_on || angle <= 1e-8).then_some(distance)
            }
        }
    }

    /// Acute angle and perpendicular separation of the two infinite
    /// supports, in model space. Circle seams never contribute a direction.
    pub fn relation(&self, other: &Self) -> Option<(f64, f64)> {
        let ((a, u), (b, v)) = (self.line()?, other.line()?);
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
            plane: None,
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

#[derive(Debug)]
pub(super) struct Pipe {
    pub diameter: f64,
    pub spans: Vec<Vec<[f64; 3]>>,
    pub leader: Option<(f64, [f64; 2])>,
}

#[derive(Debug, Default)]
pub(super) struct Model {
    pub pipes: Vec<Pipe>,
    pub threads: BTreeSet<ObjectId>,
    pub grids: BTreeSet<ObjectId>,
    pub chamfers: BTreeSet<ObjectId>,
    pub fillets: BTreeSet<ObjectId>,
    pub bore_floors: BTreeSet<DrawingTarget>,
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
    /// Only cylindrical faces can make a straight edge a seam. Collect
    /// those once per dimension pass, in the same order as the supports.
    pub(super) fn seam_walls(&self) -> BTreeMap<ObjectId, Vec<(&Support, f64)>> {
        let mut walls = BTreeMap::<_, Vec<_>>::new();
        for (target, support) in &self.members {
            if support.length.is_none()
                && let Some(radius) = support.radius
            {
                walls
                    .entry(target.body)
                    .or_default()
                    .push((support, radius));
            }
        }
        walls
    }

    pub fn collect(
        &mut self,
        object: &ObjectRecord,
        objects: &[ObjectRecord],
        built: &RebuildResult,
        kernel: &mut dyn GeometryKernel,
        context: &OperationContext,
    ) -> Result<()> {
        let body = object.id;
        self.grids.extend(
            objects
                .iter()
                .filter(|o| matches!(o.payload, ObjectPayload::Grid(_)))
                .map(|o| o.id),
        );
        for o in objects {
            match o.payload {
                ObjectPayload::Chamfer(_) => {
                    self.chamfers.insert(o.id);
                }
                ObjectPayload::Fillet(_) => {
                    self.fillets.insert(o.id);
                }
                _ => {}
            }
        }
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
        let mut planes = BTreeMap::new();
        let mut internal_walls = BTreeSet::new();
        let mut edges = BTreeMap::new();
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
                    if let Ok(plane) = kernel.support_plane(&[*handle], context) {
                        planes.insert(*handle, (target, plane, Vec::new()));
                    }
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
                if wall.internal {
                    internal_walls.insert(*handle);
                }
                Support::wall(wall, callout)
            } else {
                edges.insert(*handle, target);
                let analytic = kernel.analytic_edge(*handle).ok();
                let circle = analytic.and_then(|e| e.circle);
                let straight = analytic.is_some_and(|e| e.circle.is_none() && e.ellipse.is_none());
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
                // A STEP pole can have a topological edge whose entire
                // sampled path is one point. It has no measurable curve.
                if points.len() < 2 || points.iter().all(|&p| p == points[0]) {
                    continue;
                }
                let Measurement::Edge { length, radius } = kernel.measure(shape, Some(*handle))?
                else {
                    continue;
                };
                Support {
                    plane: None,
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
        // Only the hit area comes from the boundary. The support itself
        // is the kernel plane of this exact named face.
        let mut rims = BTreeMap::new();
        for (edge, faces) in &named.topology.adjacent_faces {
            if edge.kind() != SubShapeKind::Edge || !faces.iter().any(|f| planes.contains_key(f)) {
                continue;
            }
            context.check_cancelled()?;
            let sampled;
            let points = if let Some(s) = edges.get(edge).and_then(|t| self.members.get(t)) {
                &s.points
            } else if let Ok(path) = kernel.edge_polyline(*edge, 0.01) {
                sampled = path.into_iter().map(xyz).collect();
                &sampled
            } else {
                continue;
            };
            for face in faces {
                if let Some((target, _, boundary)) = planes.get_mut(face) {
                    let count = rims.entry(*target).or_insert((0, false));
                    count.0 += 1;
                    count.1 = faces.iter().any(|other| internal_walls.contains(other));
                    boundary.extend_from_slice(points);
                }
            }
        }
        // A single circular boundary on the end of an internal wall is
        // already measured by its depth callout. Shoulders have two rims.
        for (target, plane, points) in planes.into_values() {
            if rims.get(&target) == Some(&(1, true)) {
                self.bore_floors.insert(target);
            }
            if points.len() >= 2 {
                self.members.insert(
                    target,
                    Support {
                        points,
                        plane: Some(plane),
                        length: None,
                        center: None,
                        axis: None,
                        radius: None,
                        callout: None,
                        straight: false,
                        full: false,
                    },
                );
            }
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
    pub(super) plane_direction: Option<[f64; 2]>,
}

impl Support {
    pub fn pick(
        &self,
        target: DrawingTarget,
        view: View,
        place: impl Fn([f64; 2]) -> [f64; 2],
        scale: f64,
    ) -> Option<Pick> {
        let plane_direction = self.edge_on(view).map(|(_, n)| {
            let [x, y] = project(view, n);
            [y, x] // paper Y points down
        });
        if self.plane.is_some() && plane_direction.is_none() {
            return None;
        }
        let center = self.center.map(|c| place(project(view, c)));
        let radius = self.radius.filter(|_| {
            self.axis.is_some_and(|a| {
                let [x, y] = project(view, a);
                x.hypot(y) < 1e-7
            })
        });
        let path = if let (Some(_), Some([x, y])) = (self.plane, plane_direction) {
            let along = |p: &[f64; 2]| p[0] * x + p[1] * y;
            let points = self.points.iter().map(|&p| place(project(view, p)));
            vec![
                points
                    .clone()
                    .min_by(|a, b| along(a).total_cmp(&along(b)))?,
                points.max_by(|a, b| along(a).total_cmp(&along(b)))?,
            ]
        } else if let (Some([x, y]), Some(r), None) = (center, radius, self.length) {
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
        Some(Pick {
            plane_direction,
            target,
            view,
            depth: self
                .points
                .iter()
                .map(|&p| depth(view, p))
                .fold(f64::NEG_INFINITY, f64::max),
            path,
            center,
            radius: radius.map(|r| r * scale),
            callout: self.callout.is_some(),
            straight: self.straight,
        })
    }
}

#[test]
fn seam_candidates_exclude_flat_faces_and_circular_edges_and_stay_on_their_body() {
    use ferritecad_types::ContentHash;
    let mut model = Model::default();
    let first = ObjectId::new();
    let second = ObjectId::new();
    let target = |body, kind, i| DrawingTarget {
        body,
        name: ReferenceMeaning {
            producer: body,
            kind,
            digest: ContentHash::from_bytes([i; 32]),
            selection: Selection::One,
        },
    };
    let wall = |diameter| {
        Support::wall(
            ThreadCylinder {
                origin: [0.; 3],
                axis: [0., 0., 1.],
                diameter,
                length: 10.,
                internal: true,
                through: true,
            },
            None,
        )
    };
    for i in 0..100 {
        let flat = Support {
            radius: None,
            axis: None,
            center: None,
            ..wall(2.)
        };
        model
            .members
            .insert(target(first, EntityKind::Face, i), flat);
        let rim = Support {
            length: Some(std::f64::consts::TAU),
            ..wall(2.)
        };
        model
            .members
            .insert(target(first, EntityKind::Edge, i), rim);
    }
    assert!(model.seam_walls().is_empty());
    model
        .members
        .insert(target(first, EntityKind::Face, 100), wall(4.));
    model
        .members
        .insert(target(second, EntityKind::Face, 100), wall(8.));
    let walls = model.seam_walls();
    assert_eq!(walls[&first].len(), 1);
    assert_eq!(walls[&first][0].1, 2.);
    assert_eq!(walls[&second].len(), 1);
    assert_eq!(walls[&second][0].1, 4.);
}
