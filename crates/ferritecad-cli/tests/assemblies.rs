// SPDX-License-Identifier: MIT
//! End-to-end verification for PR 1 assemblies (ADR 0064):
//! 1. Box + lid + 4 external `.fcad` screws (disk status, update, lost-anchor refusal + repair,
//!    STEP / 3MF / STL / FBX exports and STEP round-trip).
//! 2. Shaft + 2 bearings (Revolute 1 DOF, cycle refusal with participant names, dual-grounded refusal).
//! 3. Hinge with 0..110 deg angular limits.
//! 4. Drawer on rails with 0..300 mm linear limits.
//! 5. 200 identical screws on a plate (1 shared mesh, 0 kernel calls on instance move,
//!    1000 back-and-forth moves <= 1e-9 mm, benchmark vs 200 CopyBody copies).
//! 6. Randomized trees up to 50 instances (all 5 mate kinds, part edit, Undo, save, reopen).
//! 7. Part documents without assemblies stay byte-compatible without assembly tables.
//! 8. STEP definition component inside an assembly.
#![allow(clippy::panic)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use ferritecad_document::{
    AssemblyEdit, AssemblyMate, ComponentSource, CopySource, DatumPlane, Document, EditChange,
    EndCondition, EntityKind, EntityReference, Expression, ExpressionSlot, ExternalSourceStatus,
    FeatureAddition, MateAnchor, MateEnd, MateKind, MateLimits, Motion, ObjectPayload, Point2,
    ReferenceMeaning, Selection, Sketch, SketchCurve, SketchGeometry, SolidOperation, invert_rigid,
};
use ferritecad_eval::{rebuild_cold, solve_child_placement};
use ferritecad_jobs::{
    BodySelection, DocumentSession, EditRequest, Existing, FbxExportRequest, LiveDocument,
    StlExportRequest, edit_copy, export_document_as_fbx, export_document_as_step,
    export_selected_stl, prepare_external_part, three_mf, update_external_part,
};
use ferritecad_kernel::{
    AnalyticEdge, ArchiveSlot, BooleanRequest, BrepBlob, ChamferRequest, ExtrudeRequest, FacePlane,
    FilletRequest, GeometryKernel, KernelIdentity, Measurement, Mesh, NamingHistory,
    OperationContext, OperationResult, RevolveRequest, ShapeHandle, ShapeTopology, ShellRequest,
    SketchPlane, StepModel, SubShapeHandle, SubShapeKind, TessellationParams, ThreadCylinder,
};
use ferritecad_occt::{OcctKernel, is_available};
use ferritecad_scene::snapshot_of;
use ferritecad_types::{ObjectId, OccurrenceId, Point3, Result, StableEntityId, Transform, Vec3};
use serde_json::Value;

fn ferritecad_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_ferritecad"))
}

fn run_cli(args: &[&str]) -> (bool, String, String) {
    let out = Command::new(ferritecad_bin())
        .args(args)
        .output()
        .expect("run ferritecad CLI");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn parse_cli_json(args: &[&str]) -> Value {
    let (ok, stdout, stderr) = run_cli(args);
    assert!(
        ok,
        "CLI {:?} failed:\nstdout: {stdout}\nstderr: {stderr}",
        args
    );
    serde_json::from_str(&stdout).unwrap_or_else(|e| panic!("invalid JSON: {e}\n{stdout}"))
}

fn max_transform_error(a: &Transform, b: &Transform) -> f64 {
    let ra = a.rows();
    let rb = b.rows();
    let mut err = 0.0_f64;
    for i in 0..3 {
        for j in 0..4 {
            err = err.max((ra[i][j] - rb[i][j]).abs());
        }
    }
    err
}

fn max_point_error(a: Point3, b: Point3) -> f64 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt()
}

fn assert_orthonormal(t: &Transform) {
    let r = t.rows();
    for i in 0..3 {
        for j in 0..3 {
            let dot = r[0][i] * r[0][j] + r[1][i] * r[1][j] + r[2][i] * r[2][j];
            let target = if i == j { 1.0 } else { 0.0 };
            assert!(
                (dot - target).abs() <= 1e-11,
                "non-orthonormal matrix ({i},{j}): dot={dot}, rows={r:?}"
            );
        }
    }
    let det = r[0][0] * (r[1][1] * r[2][2] - r[1][2] * r[2][1])
        - r[0][1] * (r[1][0] * r[2][2] - r[1][2] * r[2][0])
        + r[0][2] * (r[1][0] * r[2][1] - r[1][1] * r[2][0]);
    assert!((det - 1.0).abs() <= 1e-11, "det={det}");
}

fn translation(x: f64, y: f64, z: f64) -> Transform {
    Transform::from_rows([[1.0, 0.0, 0.0, x], [0.0, 1.0, 0.0, y], [0.0, 0.0, 1.0, z]])
        .expect("translation")
}

fn rotation_z(rad: f64) -> Transform {
    let (s, c) = rad.sin_cos();
    Transform::from_rows([[c, -s, 0.0, 0.0], [s, c, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]])
        .expect("rot_z")
}

/// Adds a rectangular prism `w x d x h` centered at `(cx, cy)` on Z=0..h as a new Body.
struct BoxIds {
    plane: ObjectId,
    extrude: ObjectId,
    body: ObjectId,
}

fn add_box_body(
    doc: &mut Document,
    name: &str,
    cx: f64,
    cy: f64,
    w: f64,
    d: f64,
    h: f64,
) -> BoxIds {
    let plane = ObjectId::new();
    let sketch = ObjectId::new();
    let extrude = ObjectId::new();
    let body = ObjectId::new();
    let (x0, x1) = (cx - w / 2.0, cx + w / 2.0);
    let (y0, y1) = (cy - d / 2.0, cy + d / 2.0);
    let line = |ax: f64, ay: f64, bx: f64, by: f64| SketchCurve {
        id: StableEntityId::new(),
        construction: false,
        projection: None,
        geometry: SketchGeometry::Line {
            start: Point2::new(ax, ay).expect("pt"),
            end: Point2::new(bx, by).expect("pt"),
        },
    };
    let changes = vec![
        EditChange::AddDatumPlane {
            object: plane,
            name: Some(format!("{name} Plane")),
            plane: DatumPlane::Fixed {
                placement: Transform::IDENTITY,
            },
        },
        EditChange::AddSketch {
            object: sketch,
            name: Some(format!("{name} Sketch")),
            sketch: Sketch {
                plane,
                curves: vec![
                    line(x0, y0, x1, y0),
                    line(x1, y0, x1, y1),
                    line(x1, y1, x0, y1),
                    line(x0, y1, x0, y0),
                ],
                constraints: Vec::new(),
            },
        },
        EditChange::AddBody {
            object: body,
            name: Some(name.to_owned()),
            feature_object: extrude,
            feature_name: Some(format!("{name} Extrude")),
            feature: FeatureAddition::Extrude {
                profile: sketch,
                regions: Vec::new(),
                end_condition: EndCondition::Blind {
                    distance: Expression::constant(h).expect("h"),
                },
                reversed: false,
                operation: SolidOperation::NewBody,
            },
        },
    ];
    doc.write_changes(&changes).expect("add box body");
    BoxIds {
        plane,
        extrude,
        body,
    }
}

/// Adds a cylinder of radius `r` and height `h` centered at `(cx, cy)` on Z=0..h as a new Body.
fn add_cylinder_body(doc: &mut Document, name: &str, cx: f64, cy: f64, r: f64, h: f64) -> BoxIds {
    let plane = ObjectId::new();
    let sketch = ObjectId::new();
    let extrude = ObjectId::new();
    let body = ObjectId::new();
    let changes = vec![
        EditChange::AddDatumPlane {
            object: plane,
            name: Some(format!("{name} Plane")),
            plane: DatumPlane::Fixed {
                placement: Transform::IDENTITY,
            },
        },
        EditChange::AddSketch {
            object: sketch,
            name: Some(format!("{name} Sketch")),
            sketch: Sketch {
                plane,
                curves: vec![SketchCurve {
                    id: StableEntityId::new(),
                    construction: false,
                    projection: None,
                    geometry: SketchGeometry::Circle {
                        center: Point2::new(cx, cy).expect("c"),
                        radius: r,
                    },
                }],
                constraints: Vec::new(),
            },
        },
        EditChange::AddBody {
            object: body,
            name: Some(name.to_owned()),
            feature_object: extrude,
            feature_name: Some(format!("{name} Extrude")),
            feature: FeatureAddition::Extrude {
                profile: sketch,
                regions: Vec::new(),
                end_condition: EndCondition::Blind {
                    distance: Expression::constant(h).expect("h"),
                },
                reversed: false,
                operation: SolidOperation::NewBody,
            },
        },
    ];
    doc.write_changes(&changes).expect("add cylinder body");
    BoxIds {
        plane,
        extrude,
        body,
    }
}

/// Adds a through-cut of circular holes at given centers on `target_body` (from Z=0 upward).
fn add_circle_cuts(
    doc: &mut Document,
    name: &str,
    plane: ObjectId,
    target_body: ObjectId,
    centers: &[(f64, f64)],
    radius: f64,
    depth: f64,
) -> ObjectId {
    let sketch = ObjectId::new();
    let cut = ObjectId::new();
    let curves: Vec<SketchCurve> = centers
        .iter()
        .map(|&(x, y)| SketchCurve {
            id: StableEntityId::new(),
            construction: false,
            projection: None,
            geometry: SketchGeometry::Circle {
                center: Point2::new(x, y).expect("c"),
                radius,
            },
        })
        .collect();
    doc.write_changes(&[
        EditChange::AddSketch {
            object: sketch,
            name: Some(format!("{name} Holes Sketch")),
            sketch: Sketch {
                plane,
                curves,
                constraints: Vec::new(),
            },
        },
        EditChange::AddFeature {
            object: cut,
            body: target_body,
            name: Some(format!("{name} Holes Cut")),
            feature: FeatureAddition::Extrude {
                profile: sketch,
                regions: Vec::new(),
                end_condition: EndCondition::Blind {
                    distance: Expression::constant(depth).expect("d"),
                },
                reversed: false,
                operation: SolidOperation::Cut,
            },
        },
    ])
    .expect("add circle cuts");
    cut
}

/// Creates a standalone `.fcad` screw file: cylinder shank Z=0..shank_h (r=2.5) + head Z=-3..0 (r=4.5).
struct ScrewDoc {
    body: ObjectId,
    shank_extrude: ObjectId,
    head_extrude: ObjectId,
    shoulder_circle: EntityReference,
    under_head_face: EntityReference,
}

fn create_screw_fcad(path: &Path, shank_len: f64) -> ScrewDoc {
    let mut doc = Document::create(path).expect("create screw.fcad");
    let plane = ObjectId::new();
    let shank_sketch = ObjectId::new();
    let shank_extrude = ObjectId::new();
    let body = ObjectId::new();
    let head_sketch = ObjectId::new();
    let head_extrude = ObjectId::new();
    doc.write_changes(&[
        EditChange::AddDatumPlane {
            object: plane,
            name: Some("Screw Plane".into()),
            plane: DatumPlane::Fixed {
                placement: Transform::IDENTITY,
            },
        },
        EditChange::AddSketch {
            object: shank_sketch,
            name: Some("Shank Sketch".into()),
            sketch: Sketch {
                plane,
                curves: vec![SketchCurve {
                    id: StableEntityId::new(),
                    construction: false,
                    projection: None,
                    geometry: SketchGeometry::Circle {
                        center: Point2::new(0.0, 0.0).expect("c"),
                        radius: 2.5,
                    },
                }],
                constraints: Vec::new(),
            },
        },
        EditChange::AddBody {
            object: body,
            name: Some("M5 Screw".into()),
            feature_object: shank_extrude,
            feature_name: Some("Shank".into()),
            feature: FeatureAddition::Extrude {
                profile: shank_sketch,
                regions: Vec::new(),
                end_condition: EndCondition::Blind {
                    distance: Expression::constant(shank_len).expect("len"),
                },
                reversed: false,
                operation: SolidOperation::NewBody,
            },
        },
        EditChange::AddSketch {
            object: head_sketch,
            name: Some("Head Sketch".into()),
            sketch: Sketch {
                plane,
                curves: vec![SketchCurve {
                    id: StableEntityId::new(),
                    construction: false,
                    projection: None,
                    geometry: SketchGeometry::Circle {
                        center: Point2::new(0.0, 0.0).expect("c"),
                        radius: 4.5,
                    },
                }],
                constraints: Vec::new(),
            },
        },
        EditChange::AddFeature {
            object: head_extrude,
            body,
            name: Some("Head".into()),
            feature: FeatureAddition::Extrude {
                profile: head_sketch,
                regions: Vec::new(),
                end_condition: EndCondition::Blind {
                    distance: Expression::constant(3.0).expect("head h"),
                },
                reversed: true,
                operation: SolidOperation::Add,
            },
        },
    ])
    .expect("build screw");

    let mut kernel = OcctKernel::new().expect("occt");
    let built =
        rebuild_cold(&doc, &mut kernel, &OperationContext::default()).expect("rebuild screw");
    assert!(built.all_built(), "{:?}", built.report());
    let shoulder_circle = find_circle_edge(&built, head_extrude, &mut kernel, 0.0, 0.0, 0.0, 4.5);
    assert_eq!(shoulder_circle.meaning.producer, head_extrude);
    let under_head_face = find_planar_face(&built, head_extrude, &mut kernel, Vec3::Z, 0.0);
    built.release_all(&mut kernel);
    doc.close().expect("close screw");

    ScrewDoc {
        body,
        shank_extrude,
        head_extrude,
        shoulder_circle,
        under_head_face,
    }
}

/// Finds the unique named planar face on `feature` whose outward normal aligns with `normal`
/// and plane passes through `z_or_proj = origin · normal`.
fn find_planar_face(
    built: &ferritecad_eval::RebuildResult,
    feature: ObjectId,
    kernel: &mut OcctKernel,
    expected_normal: Vec3,
    expected_proj: f64,
) -> EntityReference {
    let ctx = OperationContext::default();
    let names = built.topology().feature(feature).expect("feature names");
    let mut found = Vec::new();
    for (name, handles) in &names.bindings {
        if name.kind != SubShapeKind::Face || handles.len() != 1 {
            continue;
        }
        let handle = *handles.first().expect("one");
        if let Ok(plane) = kernel.support_plane(&[handle], &ctx) {
            let n = plane.normal();
            let dot = n.dot(expected_normal);
            let proj = plane.point().x * expected_normal.x
                + plane.point().y * expected_normal.y
                + plane.point().z * expected_normal.z;
            if dot > 0.999 && (proj - expected_proj).abs() < 1e-4 {
                let producer = built.topology().producer(&name.digest).expect("producer");
                found.push(EntityReference::new(ReferenceMeaning {
                    producer,
                    kind: EntityKind::Face,
                    digest: name.digest,
                    selection: Selection::One,
                }));
            }
        }
    }
    assert_eq!(
        found.len(),
        1,
        "expected 1 planar face with normal={expected_normal:?} proj={expected_proj}, got {}",
        found.len()
    );
    found[0]
}

/// Finds the unique named cylindrical face on `feature` whose axis passes near `(cx, cy)` with radius `r`.
fn find_cylindrical_face(
    built: &ferritecad_eval::RebuildResult,
    feature: ObjectId,
    kernel: &mut OcctKernel,
    cx: f64,
    cy: f64,
    r: f64,
) -> EntityReference {
    let names = built.topology().feature(feature).expect("feature names");
    let mut found = Vec::new();
    for (name, handles) in &names.bindings {
        if name.kind != SubShapeKind::Face || handles.len() != 1 {
            continue;
        }
        let handle = *handles.first().expect("one");
        if let Ok(cyl) = kernel.thread_cylinder(handle) {
            let dx = cyl.origin[0] - cx;
            let dy = cyl.origin[1] - cy;
            if (dx * dx + dy * dy).sqrt() < 1e-3 && (cyl.diameter / 2.0 - r).abs() < 1e-3 {
                let producer = built.topology().producer(&name.digest).expect("producer");
                found.push(EntityReference::new(ReferenceMeaning {
                    producer,
                    kind: EntityKind::Face,
                    digest: name.digest,
                    selection: Selection::One,
                }));
            }
        }
    }
    assert_eq!(
        found.len(),
        1,
        "expected 1 cylindrical face near ({cx}, {cy}) r={r}, got {}",
        found.len()
    );
    found[0]
}

/// Finds the unique named circular edge on `feature` with center `(cx, cy, cz)` and radius `r`.
fn find_circle_edge(
    built: &ferritecad_eval::RebuildResult,
    feature: ObjectId,
    kernel: &mut OcctKernel,
    cx: f64,
    cy: f64,
    cz: f64,
    r: f64,
) -> EntityReference {
    let names = built.topology().feature(feature).expect("feature names");
    let mut found = Vec::new();
    for (name, handles) in &names.bindings {
        if name.kind != SubShapeKind::Edge || handles.len() != 1 {
            continue;
        }
        let handle = *handles.first().expect("one");
        if let Ok(AnalyticEdge {
            circle: Some(circle),
            ..
        }) = kernel.analytic_edge(handle)
            && (circle.center.x - cx).abs() < 1e-3
            && (circle.center.y - cy).abs() < 1e-3
            && (circle.center.z - cz).abs() < 1e-3
            && (circle.radius - r).abs() < 1e-3
        {
            let producer = built.topology().producer(&name.digest).expect("producer");
            found.push(EntityReference::new(ReferenceMeaning {
                producer,
                kind: EntityKind::Edge,
                digest: name.digest,
                selection: Selection::One,
            }));
        }
    }
    assert_eq!(
        found.len(),
        1,
        "expected 1 circle edge at ({cx},{cy},{cz}) r={r}, got {}",
        found.len()
    );
    found[0]
}

/// Counting wrapper around `OcctKernel` to prove 0 kernel calls on instance moves.
struct CountingKernel {
    inner: OcctKernel,
    calls: Arc<AtomicUsize>,
}

impl CountingKernel {
    fn new(calls: Arc<AtomicUsize>) -> Result<Self> {
        Ok(Self {
            inner: OcctKernel::new()?,
            calls,
        })
    }

    fn bump(&self) {
        self.calls.fetch_add(1, Ordering::SeqCst);
    }
}

impl GeometryKernel for CountingKernel {
    fn identity(&self) -> &KernelIdentity {
        self.inner.identity()
    }
    fn transfer_step(&mut self, bytes: &[u8]) -> Result<(Vec<u8>, ferritecad_kernel::SessionId)> {
        self.bump();
        self.inner.transfer_step(bytes)
    }
    fn step_faces(&mut self, shape: ShapeHandle) -> Result<Vec<u32>> {
        self.bump();
        self.inner.step_faces(shape)
    }
    fn shape_topology(&mut self, shape: ShapeHandle) -> Result<ShapeTopology> {
        self.bump();
        self.inner.shape_topology(shape)
    }
    fn solid_count(&mut self, shape: ShapeHandle) -> Result<usize> {
        self.bump();
        self.inner.solid_count(shape)
    }
    fn validate_solid_structure(&mut self, shape: ShapeHandle) -> Result<()> {
        self.bump();
        self.inner.validate_solid_structure(shape)
    }
    fn validate_solids(&mut self, shape: ShapeHandle) -> Result<()> {
        self.bump();
        self.inner.validate_solids(shape)
    }
    fn support_plane(
        &mut self,
        faces: &[SubShapeHandle],
        context: &OperationContext,
    ) -> Result<FacePlane> {
        self.bump();
        self.inner.support_plane(faces, context)
    }
    fn naming_history(&mut self, shape: ShapeHandle) -> Result<NamingHistory> {
        self.bump();
        self.inner.naming_history(shape)
    }
    fn extrude(
        &mut self,
        request: &ExtrudeRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        self.bump();
        self.inner.extrude(request, context)
    }
    fn write_step(&mut self, model: &StepModel<'_>) -> Result<Vec<u8>> {
        self.bump();
        self.inner.write_step(model)
    }
    fn measure(
        &mut self,
        shape: ShapeHandle,
        entity: Option<SubShapeHandle>,
    ) -> Result<Measurement> {
        self.bump();
        self.inner.measure(shape, entity)
    }
    fn analytic_edge(&mut self, edge: SubShapeHandle) -> Result<AnalyticEdge> {
        self.bump();
        self.inner.analytic_edge(edge)
    }
    fn vertex_point(&mut self, vertex: SubShapeHandle) -> Result<Point3> {
        self.bump();
        self.inner.vertex_point(vertex)
    }
    fn revolve(
        &mut self,
        request: &RevolveRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        self.bump();
        self.inner.revolve(request, context)
    }
    fn boolean(
        &mut self,
        request: &BooleanRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        self.bump();
        self.inner.boolean(request, context)
    }
    fn fillet_edges(
        &mut self,
        request: &FilletRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        self.bump();
        self.inner.fillet_edges(request, context)
    }
    fn chamfer_edges(
        &mut self,
        request: &ChamferRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        self.bump();
        self.inner.chamfer_edges(request, context)
    }
    fn thread_cylinder(&mut self, face: SubShapeHandle) -> Result<ThreadCylinder> {
        self.bump();
        self.inner.thread_cylinder(face)
    }
    fn tangent_plane(
        &mut self,
        face: SubShapeHandle,
        reference: Vec3,
        angle: f64,
        context: &OperationContext,
    ) -> Result<SketchPlane> {
        self.bump();
        self.inner.tangent_plane(face, reference, angle, context)
    }
    fn shell_faces(
        &mut self,
        request: &ShellRequest,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        self.bump();
        self.inner.shell_faces(request, context)
    }
    fn transform(
        &mut self,
        shape: ShapeHandle,
        transform: &Transform,
        context: &OperationContext,
    ) -> Result<OperationResult> {
        self.bump();
        self.inner.transform(shape, transform, context)
    }
    fn tessellate(
        &mut self,
        shape: ShapeHandle,
        params: &TessellationParams,
        context: &OperationContext,
    ) -> Result<Mesh> {
        self.bump();
        self.inner.tessellate(shape, params, context)
    }
    fn tessellate_for_view(
        &mut self,
        shape: ShapeHandle,
        params: &TessellationParams,
        context: &OperationContext,
    ) -> Result<Mesh> {
        self.bump();
        self.inner.tessellate_for_view(shape, params, context)
    }
    fn encode_shape_with(
        &mut self,
        shape: ShapeHandle,
        sub_shapes: &[SubShapeHandle],
    ) -> Result<(BrepBlob, Vec<ArchiveSlot>)> {
        self.bump();
        self.inner.encode_shape_with(shape, sub_shapes)
    }
    fn decode_shape_with(
        &mut self,
        blob: &BrepBlob,
        slots: &[ArchiveSlot],
    ) -> Result<(ShapeHandle, Vec<SubShapeHandle>)> {
        self.bump();
        self.inner.decode_shape_with(blob, slots)
    }
    fn encode_shape(&mut self, shape: ShapeHandle) -> Result<BrepBlob> {
        self.bump();
        self.inner.encode_shape(shape)
    }
    fn decode_shape(&mut self, blob: &BrepBlob) -> Result<ShapeHandle> {
        self.bump();
        self.inner.decode_shape(blob)
    }
    fn release(&mut self, shape: ShapeHandle) {
        self.inner.release(shape);
    }
}

#[test]
fn assembly_1_box_lid_four_external_screws_update_and_exports() {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let screw_path = dir.path().join("screw.fcad");
    let screw = create_screw_fcad(&screw_path, 12.0);

    let asm_path = dir.path().join("box_assembly.fcad");
    let mut doc = Document::create(&asm_path).expect("create assembly doc");
    let box_ids = add_box_body(&mut doc, "Box", 0.0, 0.0, 60.0, 40.0, 30.0);
    let lid_ids = add_box_body(&mut doc, "Lid", 0.0, 0.0, 60.0, 40.0, 5.0);
    let corners = [(-22.0, -12.0), (22.0, -12.0), (22.0, 12.0), (-22.0, 12.0)];
    let lid_cut = add_circle_cuts(
        &mut doc,
        "Lid",
        lid_ids.plane,
        lid_ids.body,
        &corners,
        2.5,
        5.0,
    );

    let mut kernel = OcctKernel::new().expect("occt");
    let ctx = OperationContext::default();
    let base_built = rebuild_cold(&doc, &mut kernel, &ctx).expect("rebuild local parts");
    let box_top = find_planar_face(&base_built, box_ids.extrude, &mut kernel, Vec3::Z, 30.0);
    let lid_bottom = find_planar_face(
        &base_built,
        lid_cut,
        &mut kernel,
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: -1.0,
        },
        0.0,
    );
    let hole_edges: Vec<EntityReference> = corners
        .iter()
        .map(|&(x, y)| find_circle_edge(&base_built, lid_cut, &mut kernel, x, y, 5.0, 2.5))
        .collect();
    base_built.release_all(&mut kernel);

    let asm_id = ObjectId::new();
    let c_box = ObjectId::new();
    let c_lid = ObjectId::new();
    let c_screw = ObjectId::new();
    let i_box = OccurrenceId::new();
    let i_lid = OccurrenceId::new();
    let i_screws = [
        OccurrenceId::new(),
        OccurrenceId::new(),
        OccurrenceId::new(),
        OccurrenceId::new(),
    ];
    let m_lid = ObjectId::new();
    let m_screws = [
        ObjectId::new(),
        ObjectId::new(),
        ObjectId::new(),
        ObjectId::new(),
    ];

    let screw_input = prepare_external_part(&screw_path, None).expect("prepare screw");
    let mut changes = vec![
        EditChange::Assembly(Box::new(AssemblyEdit::RenameAssembly {
            id: asm_id,
            name: "Enclosure".into(),
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddLocalComponent {
            id: c_box,
            name: Some("Box".into()),
            body: box_ids.body,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddLocalComponent {
            id: c_lid,
            name: Some("Lid".into()),
            body: lid_ids.body,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddExternalComponent {
            id: c_screw,
            name: Some("M5 Screw".into()),
            part: Box::new(screw_input),
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id: i_box,
            component: c_box,
            name: Some("Box 1".into()),
            placement: Transform::IDENTITY,
            grounded: true,
            visible: true,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id: i_lid,
            component: c_lid,
            name: Some("Lid 1".into()),
            placement: Transform::IDENTITY,
            grounded: false,
            visible: true,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddMate {
            mate: Box::new(AssemblyMate {
                id: m_lid,
                name: "Lid on Box".into(),
                kind: MateKind::Rigid,
                first: MateEnd {
                    instance: i_box,
                    anchor: MateAnchor::Face { entity: box_top },
                },
                second: MateEnd {
                    instance: i_lid,
                    anchor: MateAnchor::Face { entity: lid_bottom },
                },
                offset_mm: 0.0,
                slide_x_mm: 0.0,
                slide_y_mm: 0.0,
                angle_rad: 0.0,
                flipped: false,
                linear_limits: None,
                angular_limits: None,
            }),
        })),
    ];
    for idx in 0..4 {
        changes.push(EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id: i_screws[idx],
            component: c_screw,
            name: Some(format!("Screw {}", idx + 1)),
            placement: Transform::IDENTITY,
            grounded: false,
            visible: true,
        })));
        changes.push(EditChange::Assembly(Box::new(AssemblyEdit::AddMate {
            mate: Box::new(AssemblyMate {
                id: m_screws[idx],
                name: format!("Screw {} Hole", idx + 1),
                kind: MateKind::Rigid,
                first: MateEnd {
                    instance: i_lid,
                    anchor: MateAnchor::CircleCenter {
                        entity: hole_edges[idx],
                    },
                },
                second: MateEnd {
                    instance: i_screws[idx],
                    anchor: MateAnchor::CircleCenter {
                        entity: screw.shoulder_circle,
                    },
                },
                offset_mm: 0.0,
                slide_x_mm: 0.0,
                slide_y_mm: 0.0,
                angle_rad: 0.0,
                flipped: false,
                linear_limits: None,
                angular_limits: None,
            }),
        })));
    }
    doc.write_changes(&changes)
        .expect("assemble box + lid + 4 screws");

    // Evaluate and verify exact placements <= 1e-9 mm.
    let built = rebuild_cold(&doc, &mut kernel, &ctx).expect("cold rebuild assembly");
    assert!(built.all_built(), "{:?}", built.report());
    let eval_asm = built.assembly().expect("evaluated assembly");

    // Lid bottom (z=0, normal -Z) seated face-to-face on Box top (z=30, normal +Z):
    // Lid sits upright at z = +30..+35 mm!
    let lid_world = eval_asm.instance(i_lid).expect("lid").world;
    assert_orthonormal(&lid_world);
    let lid_origin = lid_world.apply_to_point(Point3::ORIGIN).expect("pt");
    let lid_top_pt = lid_world
        .apply_to_point(Point3 {
            x: 0.0,
            y: 0.0,
            z: 5.0,
        })
        .expect("top");
    assert!(
        max_point_error(
            lid_origin,
            Point3 {
                x: 0.0,
                y: 0.0,
                z: 30.0
            }
        ) <= 1e-9,
        "lid origin wrong: {lid_origin:?}"
    );
    assert!(
        max_point_error(
            lid_top_pt,
            Point3 {
                x: 0.0,
                y: 0.0,
                z: 35.0
            }
        ) <= 1e-9,
        "lid top wrong (normal flip check!): {lid_top_pt:?}"
    );
    assert_eq!(eval_asm.instance(i_lid).expect("lid").remaining_dof, 0);

    // Every screw shoulder sits at (cx, cy, 35) with shank pointing DOWN (-Z) into the lid+box
    // (head extends UP to z = 38, shank extends DOWN to z = 35 - 12 = 23).
    for (idx, &(cx, cy)) in corners.iter().enumerate() {
        let sw = eval_asm.instance(i_screws[idx]).expect("screw").world;
        assert_orthonormal(&sw);
        let shoulder = sw.apply_to_point(Point3::ORIGIN).expect("shoulder");
        let shank_tip = sw
            .apply_to_point(Point3 {
                x: 0.0,
                y: 0.0,
                z: 12.0,
            })
            .expect("tip");
        let head_top = sw
            .apply_to_point(Point3 {
                x: 0.0,
                y: 0.0,
                z: -3.0,
            })
            .expect("head");
        // Lid may be rotated in XY (180 deg about Z or 0 deg depending on face X tangent),
        // so check the screw lands at the lid's world corner!
        let expected_corner = lid_world
            .apply_to_point(Point3 {
                x: cx,
                y: cy,
                z: 5.0,
            })
            .expect("corner");
        assert!(
            max_point_error(shoulder, expected_corner) <= 1e-9,
            "screw {} shoulder mismatch: {shoulder:?} vs {expected_corner:?}",
            idx + 1
        );
        assert!(
            (shank_tip.z - 23.0).abs() <= 1e-9,
            "screw {} shank should go down into box (z=23), got {:?}",
            idx + 1,
            shank_tip
        );
        assert!(
            (head_top.z - 38.0).abs() <= 1e-9,
            "screw {} head should sit above lid (z=38), got {:?}",
            idx + 1,
            head_top
        );
    }
    let expected_worlds: BTreeMap<String, Transform> = eval_asm
        .instances
        .values()
        .map(|i| (i.name.clone(), i.world))
        .collect();
    built.release_all(&mut kernel);
    doc.close().expect("close asm");

    // CLI inspect --json checks assembly tree + disk_status == current.
    let inspected = parse_cli_json(&["inspect", asm_path.to_str().expect("test value"), "--json"]);
    assert_eq!(inspected["result"]["assembly"]["name"], "Enclosure");
    assert_eq!(
        inspected["result"]["assembly"]["components"][2]["source"]["disk_status"],
        "current"
    );
    assert_eq!(
        inspected["result"]["assembly"]["instances"]
            .as_array()
            .expect("test value")
            .len(),
        6
    );

    // Move screw.fcad away -> assembly STILL opens and builds; disk_status == missing_on_disk.
    let backup_screw = dir.path().join("screw.fcad.bak");
    std::fs::rename(&screw_path, &backup_screw).expect("move screw away");
    let inspected_missing =
        parse_cli_json(&["inspect", asm_path.to_str().expect("test value"), "--json"]);
    assert_eq!(
        inspected_missing["result"]["assembly"]["components"][2]["source"]["disk_status"],
        "missing_on_disk"
    );
    let rebuilt_missing = parse_cli_json(&[
        "rebuild",
        asm_path.to_str().expect("test value"),
        "--cold",
        "--json",
    ]);
    assert!(rebuilt_missing["ok"].as_bool().expect("test value"));
    std::fs::rename(&backup_screw, &screw_path).expect("restore screw");

    // Edit external screw.fcad shank length 12 -> 20 mm; disk_status == changed_on_disk.
    {
        let mut sdoc = Document::open(&screw_path).expect("open screw");
        sdoc.write_changes(&[EditChange::constant(
            screw.shank_extrude,
            ExpressionSlot::ExtrudeDistance,
            20.0,
        )
        .expect("20mm")])
            .expect("lengthen screw");
        sdoc.close().expect("close");
    }
    let inspected_changed =
        parse_cli_json(&["inspect", asm_path.to_str().expect("test value"), "--json"]);
    assert_eq!(
        inspected_changed["result"]["assembly"]["components"][2]["source"]["disk_status"],
        "changed_on_disk"
    );

    // Update external component via edit_copy -> all 4 screws update and preserve mates!
    let updated_asm_path = dir.path().join("box_assembly_updated.fcad");
    let version = {
        let d = Document::open_read_only(&asm_path).expect("open");
        let part = update_external_part(&d, c_screw, None, None).expect("update screw");
        let ver = ferritecad_document::DocumentVersion {
            document_id: d.meta().document_id,
            content: d.content_version().expect("ver"),
        };
        d.close().expect("close");
        edit_copy(
            &EditRequest {
                source: asm_path.clone(),
                expected: ver,
                changes: vec![EditChange::Assembly(Box::new(
                    AssemblyEdit::UpdateExternalComponent {
                        component: c_screw,
                        part: Box::new(part),
                    },
                ))],
                destination: updated_asm_path.clone(),
            },
            &mut kernel,
            &ctx,
        )
        .expect("update external screw preserves all 4 mates")
        .version
    };
    {
        let d = Document::open_read_only(&updated_asm_path).expect("open updated");
        let built = rebuild_cold(&d, &mut kernel, &ctx).expect("rebuild updated");
        assert!(built.all_built(), "{:?}", built.report());
        let comp = built
            .assembly()
            .expect("test value")
            .component(c_screw)
            .expect("test value");
        let Measurement::Body { dimensions, .. } = kernel
            .measure(comp.shape.expect("shape"), None)
            .expect("measure updated screw")
        else {
            panic!("expected body measurement");
        };
        let height = dimensions[2];
        assert!(
            (height - 23.0).abs() < 1e-4,
            "updated screw should be 20+3=23mm tall, got {height}"
        );
        built.release_all(&mut kernel);
        let asm = d.assembly().expect("test value").expect("test value");
        let ComponentSource::ExternalPart {
            source_name,
            source_hash,
            ..
        } = &asm.component(c_screw).expect("test value").source
        else {
            panic!("expected external part");
        };
        assert_eq!(
            d.external_source_status(source_name.as_deref(), *source_hash),
            ExternalSourceStatus::Current
        );
        d.close().expect("close");
    }

    // Break external screw.fcad by deleting the head feature (removing shoulder_circle anchor).
    // Updating without repairing mates MUST fail clearly; repairing in same edit MUST succeed!
    let broken_screw_path = dir.path().join("screw_broken.fcad");
    std::fs::copy(&screw_path, &broken_screw_path).expect("copy screw");
    {
        let mut sdoc = Document::open(&broken_screw_path).expect("open broken");
        sdoc.write_changes(&[EditChange::RemoveObject {
            object: screw.head_extrude,
        }])
        .expect("remove head");
        sdoc.close().expect("close");
    }
    let broken_input =
        prepare_external_part(&broken_screw_path, Some(screw.body)).expect("prepare broken");
    let refused_path = dir.path().join("box_assembly_refused.fcad");
    let err = edit_copy(
        &EditRequest {
            source: updated_asm_path.clone(),
            expected: version,
            changes: vec![EditChange::Assembly(Box::new(
                AssemblyEdit::UpdateExternalComponent {
                    component: c_screw,
                    part: Box::new(broken_input.clone()),
                },
            ))],
            destination: refused_path.clone(),
        },
        &mut kernel,
        &ctx,
    )
    .expect_err("updating external part that drops mated anchor must be refused");
    let msg = err.to_string();
    assert!(
        msg.contains("Screw")
            && (msg.contains("missing")
                || msg.contains("no longer exists")
                || msg.contains("not found")
                || msg.contains("resolve")),
        "refusal should name broken mate/anchor clearly, got: {msg}"
    );
    assert!(!refused_path.exists(), "refused update must write nothing");

    // Repair all 4 mates in the SAME transaction using the surviving shank top face/edge -> succeeds!
    let repaired_anchor = {
        let sdoc = Document::open_read_only(&broken_screw_path).expect("open broken");
        let sb = rebuild_cold(&sdoc, &mut kernel, &ctx).expect("rebuild broken");
        let edge = find_circle_edge(&sb, screw.shank_extrude, &mut kernel, 0.0, 0.0, 0.0, 2.5);
        sb.release_all(&mut kernel);
        sdoc.close().expect("close");
        edge
    };
    let repaired_path = dir.path().join("box_assembly_repaired.fcad");
    let mut repair_changes = vec![EditChange::Assembly(Box::new(
        AssemblyEdit::UpdateExternalComponent {
            component: c_screw,
            part: Box::new(broken_input),
        },
    ))];
    for idx in 0..4 {
        repair_changes.push(EditChange::Assembly(Box::new(AssemblyEdit::UpdateMate {
            mate: m_screws[idx],
            name: None,
            kind: None,
            first: None,
            second: Some(MateEnd {
                instance: i_screws[idx],
                anchor: MateAnchor::CircleCenter {
                    entity: repaired_anchor,
                },
            }),
            offset_mm: None,
            slide_x_mm: None,
            slide_y_mm: None,
            angle_rad: None,
            flipped: None,
            linear_limits: None,
            angular_limits: None,
        })));
    }
    edit_copy(
        &EditRequest {
            source: updated_asm_path.clone(),
            expected: version,
            changes: repair_changes,
            destination: repaired_path.clone(),
        },
        &mut kernel,
        &ctx,
    )
    .expect("updating external part with mate repair in same transaction must succeed");

    // Exports: STEP (with round-trip!), 3MF, STL, FBX on updated_asm_path!
    let step_out = dir.path().join("enclosure.step");
    let step_report = export_document_as_step(
        &updated_asm_path,
        &step_out,
        Existing::Replace,
        OcctKernel::new,
        &ctx,
    )
    .expect("STEP export");
    assert_eq!(step_report.bodies, 6);
    assert!(step_report.omissions.is_empty());

    // STEP round-trip: import back and verify assembly structure, shared definitions & <= 1e-9 mm placements!
    let step_bytes = std::fs::read(&step_out).expect("read step");
    let imported = kernel.import_step(&step_bytes).expect("re-import STEP");
    let persisted = imported
        .scene()
        .expect("step scene")
        .persist()
        .expect("persist step");
    let step_worlds = ferritecad_scene::world_placements(&persisted).expect("world placements");
    for shape in imported.scene().expect("step scene").shapes() {
        kernel.release(shape);
    }
    // 1 root assembly + 6 leaf instances = 7 instances; 1 root + 3 unique parts (Box, Lid, M5 Screw) = 4 definitions!
    let parents: std::collections::BTreeSet<_> = persisted
        .instances
        .iter()
        .filter_map(|i| i.parent)
        .collect();
    let leaves: Vec<_> = persisted
        .instances
        .iter()
        .enumerate()
        .filter(|(idx, _)| !parents.contains(&(*idx as u32)))
        .collect();
    assert_eq!(
        leaves.len(),
        6,
        "STEP round-trip must have 6 leaf occurrences"
    );
    let unique_leaf_defs: std::collections::BTreeSet<&str> = leaves
        .iter()
        .map(|(_, inst)| inst.definition.as_str())
        .collect();
    assert_eq!(
        unique_leaf_defs.len(),
        3,
        "STEP round-trip must share 1 screw definition across 4 occurrences (3 leaf defs total), got {unique_leaf_defs:?}"
    );
    for (idx, leaf) in &leaves {
        let orig = expected_worlds
            .get(&leaf.name)
            .unwrap_or_else(|| panic!("unexpected STEP instance {:?}", leaf.name));
        let err = max_transform_error(orig, &step_worlds[*idx]);
        assert!(
            err <= 1e-9,
            "STEP round-trip placement drift for {:?}: {err:e}",
            leaf.name
        );
    }

    // 3MF export: 3 shared meshes, 6 placed instances!
    let tmf_out = dir.path().join("enclosure.3mf");
    let tmf_report = three_mf::export(
        three_mf::Request {
            document: &updated_asm_path,
            destination: &tmf_out,
            existing: Existing::Replace,
            selection: three_mf::Selection::Names(&[]),
            params: TessellationParams::default(),
        },
        &mut kernel,
        |k, bytes| k.import_step(bytes),
        &ctx,
    )
    .expect("3MF export");
    assert_eq!(tmf_report.meshes, 3, "3MF must share 1 mesh for 4 screws");
    assert_eq!(tmf_report.instances, 6, "3MF must place all 6 instances");
    assert!(tmf_report.bytes > 0);

    // STL export (combined assembly with solved placements):
    let stl_out = dir.path().join("enclosure.stl");
    let stl_report = export_selected_stl(
        StlExportRequest {
            document: &updated_asm_path,
            destination: &stl_out,
            body: BodySelection::Only { advice: "" },
            params: TessellationParams::default(),
            existing: Existing::Replace,
        },
        &[],
        false,
        OcctKernel::new,
        &ctx,
    )
    .expect("STL export");
    assert!(stl_report.complete);
    assert_eq!(stl_report.bodies.len(), 6);
    assert!(stl_report.triangles > 0);

    // FBX export (3 shared definitions, 6 placed model nodes):
    let fbx_out = dir.path().join("enclosure.fbx");
    let fbx_report = export_document_as_fbx(
        FbxExportRequest::new(&updated_asm_path, &fbx_out, Existing::Replace),
        &mut kernel,
        |k, bytes| k.import_step(bytes),
        &TessellationParams::default(),
        &ctx,
    )
    .expect("FBX export");
    assert!(fbx_report.is_complete());
    let fbx_text = std::fs::read_to_string(&fbx_out).expect("read fbx");
    assert!(fbx_text.contains("Lid 1"));
    assert!(fbx_text.contains("Screw 4"));

    // The whole assembly has no drawing yet, and its parts at their own origins
    // are not one. A chosen body is drawn as before.
    let sheet = dir.path().join("enclosure.svg");
    let (asm, svg) = (updated_asm_path.to_str(), sheet.to_str());
    let (asm, svg) = (asm.expect("path"), svg.expect("path"));
    let (ok, _, stderr) = run_cli(&["export-drawing", asm, "--output", svg]);
    assert!(
        !ok && stderr.contains("Choose the bodies to draw"),
        "{stderr}"
    );
    assert!(!sheet.exists());
    let body = Document::open_read_only(&updated_asm_path)
        .and_then(|d| d.objects())
        .expect("objects")
        .into_iter()
        .find(|o| matches!(o.payload, ObjectPayload::Body(_)))
        .expect("local body")
        .id
        .to_string();
    let (ok, _, stderr) = run_cli(&["export-drawing", asm, "--body", &body, "--output", svg]);
    assert!(ok && sheet.exists(), "{stderr}");

    // Scene snapshot check: 3 shared meshes, 6 draw placements!
    let scene = snapshot_of(
        &updated_asm_path,
        &mut kernel,
        |k, b| k.import_step(b),
        &TessellationParams::default(),
        &ctx,
    )
    .expect("snapshot");
    assert_eq!(scene.snapshot.meshes().len(), 3);
    assert_eq!(scene.snapshot.draws().len(), 6);
    assert_eq!(kernel.live_shape_count(), 0);
}

#[test]
fn assembly_2_shaft_two_bearings_revolute_dof_and_cycle_refusal() {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("shaft_bearings.fcad");
    let mut doc = Document::create(&path).expect("create");
    let bearing = add_cylinder_body(&mut doc, "Bearing", 0.0, 0.0, 15.0, 10.0);
    let b_cut = add_circle_cuts(
        &mut doc,
        "Bore",
        bearing.plane,
        bearing.body,
        &[(0.0, 0.0)],
        6.0,
        10.0,
    );
    let shaft = add_cylinder_body(&mut doc, "Shaft", 0.0, 0.0, 6.0, 80.0);

    let mut kernel = OcctKernel::new().expect("occt");
    let ctx = OperationContext::default();
    let built = rebuild_cold(&doc, &mut kernel, &ctx).expect("rebuild");
    let bore_cyl = find_cylindrical_face(&built, b_cut, &mut kernel, 0.0, 0.0, 6.0);
    let bearing_top = find_planar_face(&built, b_cut, &mut kernel, Vec3::Z, 10.0);
    let bearing_bot = find_planar_face(
        &built,
        b_cut,
        &mut kernel,
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: -1.0,
        },
        0.0,
    );
    let shaft_cyl = find_cylindrical_face(&built, shaft.extrude, &mut kernel, 0.0, 0.0, 6.0);
    built.release_all(&mut kernel);

    let asm_id = ObjectId::new();
    let c_bearing = ObjectId::new();
    let c_shaft = ObjectId::new();
    let i_b1 = OccurrenceId::new();
    let i_b2 = OccurrenceId::new();
    let i_shaft = OccurrenceId::new();
    let m_b1_b2 = ObjectId::new();
    let m_b1_shaft = ObjectId::new();

    doc.write_changes(&[
        EditChange::Assembly(Box::new(AssemblyEdit::RenameAssembly {
            id: asm_id,
            name: "Shaft Assembly".into(),
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddLocalComponent {
            id: c_bearing,
            name: Some("Bearing".into()),
            body: bearing.body,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddLocalComponent {
            id: c_shaft,
            name: Some("Shaft".into()),
            body: shaft.body,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id: i_b1,
            component: c_bearing,
            name: Some("Bearing 1".into()),
            placement: Transform::IDENTITY,
            grounded: true,
            visible: true,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id: i_b2,
            component: c_bearing,
            name: Some("Bearing 2".into()),
            placement: Transform::IDENTITY,
            grounded: false,
            visible: true,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id: i_shaft,
            component: c_shaft,
            name: Some("Shaft 1".into()),
            placement: Transform::IDENTITY,
            grounded: false,
            visible: true,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddMate {
            mate: Box::new(AssemblyMate {
                id: m_b1_b2,
                name: "Bearing Spacing".into(),
                kind: MateKind::Rigid,
                first: MateEnd {
                    instance: i_b1,
                    anchor: MateAnchor::Face {
                        entity: bearing_top,
                    },
                },
                second: MateEnd {
                    instance: i_b2,
                    anchor: MateAnchor::Face {
                        entity: bearing_bot,
                    },
                },
                offset_mm: 50.0,
                slide_x_mm: 0.0,
                slide_y_mm: 0.0,
                angle_rad: 0.0,
                flipped: false,
                linear_limits: None,
                angular_limits: None,
            }),
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddMate {
            mate: Box::new(AssemblyMate {
                id: m_b1_shaft,
                name: "Shaft Revolute".into(),
                kind: MateKind::Revolute,
                first: MateEnd {
                    instance: i_b1,
                    anchor: MateAnchor::Axis { entity: bore_cyl },
                },
                second: MateEnd {
                    instance: i_shaft,
                    anchor: MateAnchor::Axis { entity: shaft_cyl },
                },
                offset_mm: 0.0,
                slide_x_mm: 0.0,
                slide_y_mm: 0.0,
                angle_rad: 0.0,
                flipped: true,
                linear_limits: None,
                angular_limits: None,
            }),
        })),
    ])
    .expect("build shaft assembly");

    // Verify 1 DOF and exact rotation for 0 deg, 37 deg, 180 deg without flying out.
    let mut base_radial: Option<Point3> = None;
    for deg in [0.0_f64, 37.0, 180.0] {
        doc.write_changes(&[EditChange::Assembly(Box::new(AssemblyEdit::UpdateMate {
            mate: m_b1_shaft,
            name: None,
            kind: None,
            first: None,
            second: None,
            offset_mm: None,
            slide_x_mm: None,
            slide_y_mm: None,
            angle_rad: Some(deg.to_radians()),
            flipped: None,
            linear_limits: None,
            angular_limits: None,
        }))])
        .expect("rotate shaft");
        let built = rebuild_cold(&doc, &mut kernel, &ctx).expect("rebuild");
        let eval_asm = built.assembly().expect("asm");
        let sh = eval_asm.instance(i_shaft).expect("shaft");
        assert_eq!(
            sh.remaining_dof, 1,
            "shaft must have exactly 1 rotational DOF"
        );
        assert_eq!(eval_asm.instance(i_b2).expect("b2").remaining_dof, 0);
        let origin = sh.world.apply_to_point(Point3::ORIGIN).expect("o");
        assert!(origin.x.abs() <= 1e-9 && origin.y.abs() <= 1e-9 && origin.z.abs() <= 1e-9);
        let p = sh
            .world
            .apply_to_point(Point3 {
                x: 6.0,
                y: 0.0,
                z: 0.0,
            })
            .expect("radial");
        if let Some(p0) = base_radial {
            let expected = rotation_z(deg.to_radians())
                .apply_to_point(p0)
                .expect("rot");
            assert!(
                max_point_error(p, expected) <= 1e-9,
                "angle {deg}: got {p:?}, expected {expected:?}"
            );
        } else {
            base_radial = Some(p);
        }
        built.release_all(&mut kernel);
    }

    // Turn the shaft in its own history. The same named rim must still
    // meet the same end of the bearing, and the tip must stay on the +Z side.
    let line = ferritecad_types::StableEntityId::new();
    let guide = ObjectId::new();
    doc.write_changes(&[
        EditChange::AddSketch {
            object: guide,
            name: None,
            sketch: Sketch {
                plane: shaft.plane,
                curves: vec![SketchCurve {
                    id: line,
                    construction: true,
                    projection: None,
                    geometry: SketchGeometry::Line {
                        start: Point2::new(0., 0.).expect("start"),
                        end: Point2::new(10., 0.).expect("end"),
                    },
                }],
                constraints: vec![],
            },
        },
        EditChange::AddFeature {
            object: ObjectId::new(),
            body: shaft.body,
            name: None,
            feature: FeatureAddition::MoveBody {
                motion: Motion::Rotate {
                    axis: ferritecad_document::DatumReference::Curve {
                        sketch: guide,
                        curve: line,
                    },
                    angle: Expression::constant(std::f64::consts::PI).expect("half turn"),
                },
            },
        },
    ])
    .expect("turn shaft in history");
    let turned = rebuild_cold(&doc, &mut kernel, &ctx).expect("turned shaft");
    let solved = turned.assembly().expect("assembly");
    let mate = &solved.mates[&m_b1_shaft];
    assert!(mate.error.is_none(), "{:?}", mate.error);
    let world = solved.instances[&i_shaft].world;
    assert!(
        max_point_error(
            world.apply_to_point(Point3::ORIGIN).expect("seat"),
            Point3::ORIGIN
        ) < 1e-9
    );
    let tip = world
        .apply_to_point(Point3::new(0., 0., -80.).expect("local tip"))
        .expect("tip");
    assert!(
        max_point_error(tip, Point3::new(0., 0., 80.).expect("world tip")) < 1e-9,
        "{tip:?}"
    );
    turned.release_all(&mut kernel);

    // Closing mate between Shaft and Bearing 2 MUST be refused with participant names!
    let cycle_err = doc
        .write_changes(&[EditChange::Assembly(Box::new(AssemblyEdit::AddMate {
            mate: Box::new(AssemblyMate {
                id: ObjectId::new(),
                name: "Second Bearing Mate".into(),
                kind: MateKind::Cylindrical,
                first: MateEnd {
                    instance: i_b2,
                    anchor: MateAnchor::Axis { entity: bore_cyl },
                },
                second: MateEnd {
                    instance: i_shaft,
                    anchor: MateAnchor::Axis { entity: shaft_cyl },
                },
                offset_mm: 0.0,
                slide_x_mm: 0.0,
                slide_y_mm: 0.0,
                angle_rad: 0.0,
                flipped: true,
                linear_limits: None,
                angular_limits: None,
            }),
        }))])
        .expect_err("closing loop must be refused");
    let msg = cycle_err.to_string();
    assert!(msg.contains("Bearing 1"), "{msg}");
    assert!(msg.contains("Bearing 2"), "{msg}");
    assert!(msg.contains("Shaft 1"), "{msg}");
    assert!(msg.contains("Second Bearing Mate"), "{msg}");

    // Grounding Bearing 2 while mated to grounded Bearing 1 MUST be refused!
    let grounded_err = doc
        .write_changes(&[EditChange::Assembly(Box::new(AssemblyEdit::MoveInstance {
            instance: i_b2,
            placement: None,
            delta: None,
            grounded: Some(true),
            visible: None,
            name: None,
        }))])
        .expect_err("two grounded instances in same tree must be refused");
    assert!(grounded_err.to_string().contains("Bearing 1"));
    assert!(grounded_err.to_string().contains("Bearing 2"));
    doc.close().expect("close");
    assert_eq!(kernel.live_shape_count(), 0);
}

#[test]
fn assembly_3_hinge_angular_limits_and_precision() {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("hinge.fcad");
    let mut doc = Document::create(&path).expect("create");
    let leaf = add_cylinder_body(&mut doc, "Leaf", 0.0, 0.0, 5.0, 40.0);

    let mut kernel = OcctKernel::new().expect("occt");
    let ctx = OperationContext::default();
    let built = rebuild_cold(&doc, &mut kernel, &ctx).expect("rebuild");
    let pin_cyl = find_cylindrical_face(&built, leaf.extrude, &mut kernel, 0.0, 0.0, 5.0);
    built.release_all(&mut kernel);

    let asm_id = ObjectId::new();
    let c_leaf = ObjectId::new();
    let i_l1 = OccurrenceId::new();
    let i_l2 = OccurrenceId::new();
    let m_hinge = ObjectId::new();

    doc.write_changes(&[
        EditChange::Assembly(Box::new(AssemblyEdit::RenameAssembly {
            id: asm_id,
            name: "Hinge".into(),
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddLocalComponent {
            id: c_leaf,
            name: Some("Leaf".into()),
            body: leaf.body,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id: i_l1,
            component: c_leaf,
            name: Some("Leaf 1".into()),
            placement: Transform::IDENTITY,
            grounded: true,
            visible: true,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id: i_l2,
            component: c_leaf,
            name: Some("Leaf 2".into()),
            placement: Transform::IDENTITY,
            grounded: false,
            visible: true,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddMate {
            mate: Box::new(AssemblyMate {
                id: m_hinge,
                name: "Hinge Pin".into(),
                kind: MateKind::Revolute,
                first: MateEnd {
                    instance: i_l1,
                    anchor: MateAnchor::Axis { entity: pin_cyl },
                },
                second: MateEnd {
                    instance: i_l2,
                    anchor: MateAnchor::Axis { entity: pin_cyl },
                },
                offset_mm: 0.0,
                slide_x_mm: 0.0,
                slide_y_mm: 0.0,
                angle_rad: 0.0,
                flipped: true,
                linear_limits: None,
                angular_limits: Some(
                    MateLimits::new(0.0_f64.to_radians(), 110.0_f64.to_radians()).expect("lim"),
                ),
            }),
        })),
    ])
    .expect("create hinge");

    for deg in [0.0_f64, 45.0, 110.0] {
        doc.write_changes(&[EditChange::Assembly(Box::new(AssemblyEdit::UpdateMate {
            mate: m_hinge,
            name: None,
            kind: None,
            first: None,
            second: None,
            offset_mm: None,
            slide_x_mm: None,
            slide_y_mm: None,
            angle_rad: Some(deg.to_radians()),
            flipped: None,
            linear_limits: None,
            angular_limits: None,
        }))])
        .expect("in-range angle accepted");
        let built = rebuild_cold(&doc, &mut kernel, &ctx).expect("rebuild");
        let eval_asm = built.assembly().expect("test value");
        let w = eval_asm.instance(i_l2).expect("test value").world;
        let expected = rotation_z(deg.to_radians());
        assert!(
            max_transform_error(&w, &expected) <= 1e-9,
            "hinge {deg} deg drift: {w:?} vs {expected:?}"
        );
        assert_eq!(
            eval_asm.instance(i_l2).expect("test value").remaining_dof,
            1
        );
        built.release_all(&mut kernel);
    }

    for bad_deg in [-1.0_f64, 111.0] {
        let err = doc
            .write_changes(&[EditChange::Assembly(Box::new(AssemblyEdit::UpdateMate {
                mate: m_hinge,
                name: None,
                kind: None,
                first: None,
                second: None,
                offset_mm: None,
                slide_x_mm: None,
                slide_y_mm: None,
                angle_rad: Some(bad_deg.to_radians()),
                flipped: None,
                linear_limits: None,
                angular_limits: None,
            }))])
            .expect_err("out-of-range hinge angle must be refused");
        assert!(err.to_string().contains("outside limits"), "{err}");
    }
    doc.close().expect("close");
    assert_eq!(kernel.live_shape_count(), 0);
}

#[test]
fn assembly_4_drawer_on_rails_linear_limits_and_precision() {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("drawer.fcad");
    let mut doc = Document::create(&path).expect("create");
    let rail = add_box_body(&mut doc, "Cabinet", 0.0, 0.0, 400.0, 350.0, 20.0);
    let drawer = add_box_body(&mut doc, "Drawer", 0.0, 0.0, 380.0, 300.0, 100.0);

    let mut kernel = OcctKernel::new().expect("occt");
    let ctx = OperationContext::default();
    let built = rebuild_cold(&doc, &mut kernel, &ctx).expect("rebuild");
    // Slide along +Y (front face of cabinet -> back face of drawer)
    let rail_front = find_planar_face(&built, rail.extrude, &mut kernel, Vec3::Y, 175.0);
    let drawer_back = find_planar_face(
        &built,
        drawer.extrude,
        &mut kernel,
        Vec3 {
            x: 0.0,
            y: -1.0,
            z: 0.0,
        },
        150.0,
    );
    built.release_all(&mut kernel);

    let asm_id = ObjectId::new();
    let c_rail = ObjectId::new();
    let c_drawer = ObjectId::new();
    let i_rail = OccurrenceId::new();
    let i_drawer = OccurrenceId::new();
    let m_slide = ObjectId::new();

    doc.write_changes(&[
        EditChange::Assembly(Box::new(AssemblyEdit::RenameAssembly {
            id: asm_id,
            name: "Dresser Drawer".into(),
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddLocalComponent {
            id: c_rail,
            name: Some("Cabinet".into()),
            body: rail.body,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddLocalComponent {
            id: c_drawer,
            name: Some("Drawer".into()),
            body: drawer.body,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id: i_rail,
            component: c_rail,
            name: Some("Cabinet 1".into()),
            placement: Transform::IDENTITY,
            grounded: true,
            visible: true,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id: i_drawer,
            component: c_drawer,
            name: Some("Drawer 1".into()),
            placement: Transform::IDENTITY,
            grounded: false,
            visible: true,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddMate {
            mate: Box::new(AssemblyMate {
                id: m_slide,
                name: "Drawer Rail".into(),
                kind: MateKind::Slider,
                first: MateEnd {
                    instance: i_rail,
                    anchor: MateAnchor::Face { entity: rail_front },
                },
                second: MateEnd {
                    instance: i_drawer,
                    anchor: MateAnchor::Face {
                        entity: drawer_back,
                    },
                },
                offset_mm: 0.0,
                slide_x_mm: 0.0,
                slide_y_mm: 0.0,
                angle_rad: 0.0,
                flipped: false,
                linear_limits: Some(MateLimits::new(0.0, 300.0).expect("limits")),
                angular_limits: None,
            }),
        })),
    ])
    .expect("create drawer");

    let mut base_y: Option<f64> = None;
    for slide_mm in [0.0_f64, 150.0, 300.0] {
        doc.write_changes(&[EditChange::Assembly(Box::new(AssemblyEdit::UpdateMate {
            mate: m_slide,
            name: None,
            kind: None,
            first: None,
            second: None,
            offset_mm: Some(slide_mm),
            slide_x_mm: None,
            slide_y_mm: None,
            angle_rad: None,
            flipped: None,
            linear_limits: None,
            angular_limits: None,
        }))])
        .expect("in-range slide accepted");
        let built = rebuild_cold(&doc, &mut kernel, &ctx).expect("rebuild");
        let eval_asm = built.assembly().expect("test value");
        let dr = eval_asm.instance(i_drawer).expect("test value");
        assert_eq!(dr.remaining_dof, 1);
        let pos = dr.world.apply_to_point(Point3::ORIGIN).expect("o");
        if let Some(y0) = base_y {
            assert!(
                (pos.y - (y0 + slide_mm)).abs() <= 1e-9,
                "slide {slide_mm}: got y={}, expected {}",
                pos.y,
                y0 + slide_mm
            );
        } else {
            base_y = Some(pos.y);
            assert!(
                (pos.y - 325.0).abs() <= 1e-9,
                "closed drawer back on rail front: y={}",
                pos.y
            );
        }
        built.release_all(&mut kernel);
    }

    for bad_mm in [-1.0_f64, 350.0] {
        let err = doc
            .write_changes(&[EditChange::Assembly(Box::new(AssemblyEdit::UpdateMate {
                mate: m_slide,
                name: None,
                kind: None,
                first: None,
                second: None,
                offset_mm: Some(bad_mm),
                slide_x_mm: None,
                slide_y_mm: None,
                angle_rad: None,
                flipped: None,
                linear_limits: None,
                angular_limits: None,
            }))])
            .expect_err("out-of-range drawer slide must be refused");
        assert!(err.to_string().contains("outside limits"), "{err}");
    }
    doc.close().expect("close");
    assert_eq!(kernel.live_shape_count(), 0);
}

#[test]
fn assembly_5_two_hundred_screws_zero_kernel_calls_1000_moves_and_benchmark() {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let screw_path = dir.path().join("screw.fcad");
    let screw = create_screw_fcad(&screw_path, 12.0);
    let screw_input = prepare_external_part(&screw_path, None).expect("screw input");

    // --- A. Assembly with 1 plate + 200 instances of 1 external screw component ---
    let asm_path = dir.path().join("plate_200_screws.fcad");
    let mut doc = Document::create(&asm_path).expect("create");
    let plate = add_box_body(&mut doc, "Plate", 0.0, 0.0, 220.0, 120.0, 10.0);

    let mut kernel = OcctKernel::new().expect("occt");
    let ctx = OperationContext::default();
    let built = rebuild_cold(&doc, &mut kernel, &ctx).expect("rebuild plate");
    let plate_top = find_planar_face(&built, plate.extrude, &mut kernel, Vec3::Z, 10.0);
    built.release_all(&mut kernel);

    let asm_id = ObjectId::new();
    let c_plate = ObjectId::new();
    let c_screw = ObjectId::new();
    let i_plate = OccurrenceId::new();
    let mut screw_insts = Vec::with_capacity(200);
    let mut screw_mates = Vec::with_capacity(200);

    let mut changes = vec![
        EditChange::Assembly(Box::new(AssemblyEdit::RenameAssembly {
            id: asm_id,
            name: "Plate with 200 Screws".into(),
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddLocalComponent {
            id: c_plate,
            name: Some("Plate".into()),
            body: plate.body,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddExternalComponent {
            id: c_screw,
            name: Some("M5 Screw".into()),
            part: Box::new(screw_input),
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id: i_plate,
            component: c_plate,
            name: Some("Plate 1".into()),
            placement: Transform::IDENTITY,
            grounded: true,
            visible: true,
        })),
    ];
    for row in 0..10 {
        for col in 0..20 {
            let idx = row * 20 + col;
            let inst_id = OccurrenceId::new();
            let mate_id = ObjectId::new();
            screw_insts.push(inst_id);
            screw_mates.push(mate_id);
            let x = -95.0 + (col as f64) * 10.0;
            let y = -45.0 + (row as f64) * 10.0;
            changes.push(EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
                id: inst_id,
                component: c_screw,
                name: Some(format!("Screw {:03}", idx + 1)),
                placement: Transform::IDENTITY,
                grounded: false,
                visible: true,
            })));
            changes.push(EditChange::Assembly(Box::new(AssemblyEdit::AddMate {
                mate: Box::new(AssemblyMate {
                    id: mate_id,
                    name: format!("Seat {:03}", idx + 1),
                    kind: MateKind::Planar,
                    first: MateEnd {
                        instance: i_plate,
                        anchor: MateAnchor::Face { entity: plate_top },
                    },
                    second: MateEnd {
                        instance: inst_id,
                        anchor: MateAnchor::Face {
                            entity: screw.under_head_face,
                        },
                    },
                    offset_mm: 0.0,
                    slide_x_mm: x,
                    slide_y_mm: y,
                    angle_rad: 0.0,
                    flipped: false,
                    linear_limits: None,
                    angular_limits: None,
                }),
            })));
        }
    }
    doc.write_changes(&changes).expect("write 200 screws");
    let objects_before_move = doc.objects().expect("objects before move");
    doc.close().expect("close");

    // Measure cold assembly snapshot: MUST have exactly 2 meshes (Plate + Screw) & 201 instances!
    let t0 = Instant::now();
    let asm_scene = snapshot_of(
        &asm_path,
        &mut kernel,
        |k, b| k.import_step(b),
        &TessellationParams::default(),
        &ctx,
    )
    .expect("snapshot 200 screws");
    let asm_load_ms = t0.elapsed().as_secs_f64() * 1000.0;
    assert_eq!(
        asm_scene.snapshot.meshes().len(),
        2,
        "200 identical screws + 1 plate must tessellate into exactly 2 shared meshes"
    );
    assert_eq!(asm_scene.snapshot.draws().len(), 201);
    let asm_mesh_bytes: usize = asm_scene
        .snapshot
        .meshes()
        .iter()
        .map(|m| std::mem::size_of_val(m.vertices()) + std::mem::size_of_val(m.indices()))
        .sum();
    let asm_verts: usize = asm_scene
        .snapshot
        .meshes()
        .iter()
        .map(|m| m.vertex_count())
        .sum();

    // Verify 0 kernel calls when moving 1 of 200 screws via LiveDocument!
    let calls = Arc::new(AtomicUsize::new(0));
    let counting = CountingKernel::new(Arc::clone(&calls)).expect("counting kernel");
    let live_dir = dir.path().join("live");
    std::fs::create_dir_all(&live_dir).expect("mkdir live");
    let session =
        DocumentSession::open_in(&live_dir, &asm_path, Default::default()).expect("session");
    let mut live = LiveDocument::open(
        session,
        counting,
        |k, b| k.inner.import_step(b),
        TessellationParams::default(),
        &ctx,
    )
    .expect("live open");
    assert_eq!(live.scene().snapshot.meshes().len(), 2);
    assert_eq!(live.scene().snapshot.draws().len(), 201);

    // Reset counter to 0, then move 1 screw instance via UpdateMate -> MUST make 0 kernel calls!
    calls.store(0, Ordering::SeqCst);
    let move_t0 = Instant::now();
    let ver = live.session().current().version();
    let pending = live
        .apply(
            ver,
            vec![EditChange::Assembly(Box::new(AssemblyEdit::UpdateMate {
                mate: screw_mates[42],
                name: None,
                kind: None,
                first: None,
                second: None,
                offset_mm: Some(2.5),
                slide_x_mm: Some(15.0),
                slide_y_mm: Some(-10.0),
                angle_rad: Some(0.5),
                flipped: None,
                linear_limits: None,
                angular_limits: None,
            }))],
            &ctx,
        )
        .expect("move 1 of 200 screws");
    let move_ms = move_t0.elapsed().as_secs_f64() * 1000.0;
    let calls_on_move = calls.load(Ordering::SeqCst);
    assert_eq!(
        calls_on_move, 0,
        "moving 1 of 200 assembly instances must make 0 kernel calls, made {calls_on_move}"
    );
    pending.commit_step().expect("commit");
    assert_eq!(live.scene().snapshot.meshes().len(), 2);
    assert_eq!(live.scene().snapshot.draws().len(), 201);

    // Verify part history (`objects` table) was NOT modified (catches MoveBody-in-history mutation!).
    let objects_after_move = Document::open_read_only(live.session().current().path())
        .expect("open live")
        .objects()
        .expect("objects");
    assert_eq!(
        objects_before_move, objects_after_move,
        "moving an assembly instance must not mutate part history"
    );

    // Also move the grounded LocalBody instance (Plate 1) via MoveInstance:
    // must make 0 kernel calls, leave part history untouched, and update instance placement.
    calls.store(0, Ordering::SeqCst);
    let ver2 = live.session().current().version();
    let pending_plate = live
        .apply(
            ver2,
            vec![EditChange::Assembly(Box::new(AssemblyEdit::MoveInstance {
                instance: i_plate,
                placement: None,
                delta: Some(translation(5.0, -3.0, 2.0)),
                grounded: None,
                visible: None,
                name: None,
            }))],
            &ctx,
        )
        .expect("move local plate instance");
    let calls_on_local_move = calls.load(Ordering::SeqCst);
    assert_eq!(
        calls_on_local_move, 0,
        "moving a LocalBody assembly instance must make 0 kernel calls, made {calls_on_local_move}"
    );
    pending_plate.commit_step().expect("commit plate move");
    let objects_after_local_move = Document::open_read_only(live.session().current().path())
        .expect("open live after local move")
        .objects()
        .expect("objects");
    assert_eq!(
        objects_before_move, objects_after_local_move,
        "moving a LocalBody assembly instance must not add MoveBody to part history"
    );
    drop(live);

    // 1000 back-and-forth moves: placement accuracy <= 1e-9 mm against closed-form formula!
    let free_inst = OccurrenceId::new();
    let mut move_doc = Document::open(&asm_path).expect("open");
    move_doc
        .write_changes(&[EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id: free_inst,
            component: c_screw,
            name: Some("Free Screw".into()),
            placement: translation(10.0, 20.0, 30.0),
            grounded: false,
            visible: true,
        }))])
        .expect("add free");
    let forward = rotation_z(0.123456789)
        .then(&translation(1.5, -2.25, 0.75))
        .expect("fwd");
    let backward = invert_rigid(&forward).expect("inv");
    let mut batch = Vec::with_capacity(1000);
    for _ in 0..500 {
        batch.push(EditChange::Assembly(Box::new(AssemblyEdit::MoveInstance {
            instance: free_inst,
            placement: None,
            delta: Some(forward),
            grounded: None,
            visible: None,
            name: None,
        })));
        batch.push(EditChange::Assembly(Box::new(AssemblyEdit::MoveInstance {
            instance: free_inst,
            placement: None,
            delta: Some(backward),
            grounded: None,
            visible: None,
            name: None,
        })));
    }
    move_doc
        .write_changes(&batch)
        .expect("1000 back-and-forth moves");
    let final_placement = move_doc
        .assembly()
        .expect("test value")
        .expect("test value")
        .instance(free_inst)
        .expect("test value")
        .placement;
    let drift = max_transform_error(&final_placement, &translation(10.0, 20.0, 30.0));
    assert!(
        drift <= 1e-9,
        "1000 back-and-forth moves drifted by {drift:e} mm"
    );
    move_doc.close().expect("close");

    // --- B. Benchmark comparison: 200 CopyBody copies on a plate ---
    let copy_path = dir.path().join("plate_200_copybody.fcad");
    let mut copy_doc = Document::create(&copy_path).expect("create copy doc");
    let _cplate = add_box_body(&mut copy_doc, "Plate", 0.0, 0.0, 220.0, 120.0, 10.0);
    let base_screw = add_cylinder_body(&mut copy_doc, "Screw 001", -95.0, -45.0, 2.5, 12.0);
    let mut copy_changes = Vec::new();
    for row in 0..10 {
        for col in 0..20 {
            let idx = row * 20 + col;
            if idx == 0 {
                continue;
            }
            let x = (col as f64) * 10.0;
            let y = (row as f64) * 10.0;
            copy_changes.push(EditChange::AddBody {
                object: ObjectId::new(),
                name: Some(format!("Screw {:03}", idx + 1)),
                feature_object: ObjectId::new(),
                feature_name: Some(format!("Copy {:03}", idx + 1)),
                feature: FeatureAddition::CopyBody {
                    source: CopySource::Body(base_screw.body),
                    motion: Motion::Translate {
                        x: Expression::constant(x).expect("test value"),
                        y: Expression::constant(y).expect("test value"),
                        z: Expression::constant(0.0).expect("test value"),
                    },
                },
            });
        }
    }
    copy_doc
        .write_changes(&copy_changes)
        .expect("write 199 CopyBody copies");
    copy_doc.close().expect("close copy doc");

    let t1 = Instant::now();
    let copy_scene = snapshot_of(
        &copy_path,
        &mut kernel,
        |k, b| k.import_step(b),
        &TessellationParams::default(),
        &ctx,
    )
    .expect("snapshot 200 CopyBody copies");
    let copy_load_ms = t1.elapsed().as_secs_f64() * 1000.0;
    let copy_mesh_bytes: usize = copy_scene
        .snapshot
        .meshes()
        .iter()
        .map(|m| std::mem::size_of_val(m.vertices()) + std::mem::size_of_val(m.indices()))
        .sum();
    let copy_verts: usize = copy_scene
        .snapshot
        .meshes()
        .iter()
        .map(|m| m.vertex_count())
        .sum();

    assert_eq!(copy_scene.snapshot.meshes().len(), 201);
    assert!(
        asm_mesh_bytes * 10 < copy_mesh_bytes,
        "assembly mesh memory ({asm_mesh_bytes} B) should be >10x smaller than 200 copies ({copy_mesh_bytes} B)"
    );
    assert!(
        asm_load_ms < copy_load_ms,
        "assembly load ({asm_load_ms:.1} ms) should be faster than 200 CopyBody copies ({copy_load_ms:.1} ms)"
    );
    eprintln!(
        "BENCH_200_SCREWS: assembly_meshes={} copy_meshes={} assembly_verts={} copy_verts={} \
         assembly_mesh_bytes={} copy_mesh_bytes={} assembly_load_ms={:.2} copy_load_ms={:.2} \
         move_one_instance_ms={:.2} kernel_calls_on_move={}",
        asm_scene.snapshot.meshes().len(),
        copy_scene.snapshot.meshes().len(),
        asm_verts,
        copy_verts,
        asm_mesh_bytes,
        copy_mesh_bytes,
        asm_load_ms,
        copy_load_ms,
        move_ms,
        calls_on_move
    );
    assert_eq!(kernel.live_shape_count(), 0);
}

#[test]
fn randomized_assembly_trees_up_to_50_instances_part_edit_undo_reopen() {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return;
    }
    struct Rng(u64);
    impl Rng {
        fn next_u64(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            self.0 = x;
            x
        }
        fn usize(&mut self, bound: usize) -> usize {
            (self.next_u64() as usize) % bound
        }
        fn range(&mut self, lo: f64, hi: f64) -> f64 {
            let u = (self.next_u64() >> 11) as f64 / ((1u64 << 53) as f64);
            lo + u * (hi - lo)
        }
    }

    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("random_50.fcad");
    let mut doc = Document::create(&path).expect("create");
    let block = add_box_body(&mut doc, "Block", 0.0, 0.0, 20.0, 20.0, 10.0);

    let mut kernel = OcctKernel::new().expect("occt");
    let ctx = OperationContext::default();
    let built = rebuild_cold(&doc, &mut kernel, &ctx).expect("rebuild");
    let top_face = find_planar_face(&built, block.extrude, &mut kernel, Vec3::Z, 10.0);
    let bot_face = find_planar_face(
        &built,
        block.extrude,
        &mut kernel,
        Vec3 {
            x: 0.0,
            y: 0.0,
            z: -1.0,
        },
        0.0,
    );
    let pos_x_face = find_planar_face(&built, block.extrude, &mut kernel, Vec3::X, 10.0);
    let neg_x_face = find_planar_face(
        &built,
        block.extrude,
        &mut kernel,
        Vec3 {
            x: -1.0,
            y: 0.0,
            z: 0.0,
        },
        10.0,
    );
    built.release_all(&mut kernel);

    let mut rng = Rng(0x5EED_A55E_0050_2026);
    let asm_id = ObjectId::new();
    let c_block = ObjectId::new();
    let count = 50usize;
    let insts: Vec<OccurrenceId> = (0..count).map(|_| OccurrenceId::new()).collect();
    let kinds = [
        MateKind::Rigid,
        MateKind::Revolute,
        MateKind::Slider,
        MateKind::Cylindrical,
        MateKind::Planar,
    ];
    let mut changes = vec![
        EditChange::Assembly(Box::new(AssemblyEdit::RenameAssembly {
            id: asm_id,
            name: "Random 50".into(),
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddLocalComponent {
            id: c_block,
            name: Some("Block".into()),
            body: block.body,
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id: insts[0],
            component: c_block,
            name: Some("Root 0".into()),
            placement: Transform::IDENTITY,
            grounded: true,
            visible: true,
        })),
    ];

    for i in 1..count {
        let parent_idx = rng.usize(i);
        let kind = kinds[rng.usize(kinds.len())];
        let use_z = rng.usize(2) == 0;
        let (f_first, f_second) = if use_z {
            (top_face, bot_face)
        } else {
            (pos_x_face, neg_x_face)
        };
        let flipped = rng.usize(2) == 0;
        let offset_mm = rng.range(-5.0, 15.0);
        let (slide_x_mm, slide_y_mm) = if kind == MateKind::Planar {
            (rng.range(-8.0, 8.0), rng.range(-8.0, 8.0))
        } else {
            (0.0, 0.0)
        };
        let angle_rad = rng.range(-1.5, 1.5);
        let linear_limits = if matches!(kind, MateKind::Slider | MateKind::Cylindrical) {
            Some(MateLimits::new(-10.0, 20.0).expect("test value"))
        } else {
            None
        };
        let angular_limits = if matches!(kind, MateKind::Revolute | MateKind::Cylindrical) {
            Some(MateLimits::new(-2.0, 2.0).expect("test value"))
        } else {
            None
        };
        changes.push(EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id: insts[i],
            component: c_block,
            name: Some(format!("Node {i}")),
            placement: Transform::IDENTITY,
            grounded: false,
            visible: true,
        })));
        changes.push(EditChange::Assembly(Box::new(AssemblyEdit::AddMate {
            mate: Box::new(AssemblyMate {
                id: ObjectId::new(),
                name: format!("Mate {parent_idx}->{i}"),
                kind,
                first: MateEnd {
                    instance: insts[parent_idx],
                    anchor: MateAnchor::Face { entity: f_first },
                },
                second: MateEnd {
                    instance: insts[i],
                    anchor: MateAnchor::Face { entity: f_second },
                },
                offset_mm,
                slide_x_mm,
                slide_y_mm,
                angle_rad,
                flipped,
                linear_limits,
                angular_limits,
            }),
        })));
    }
    doc.write_changes(&changes)
        .expect("write 50-instance random tree");
    doc.close().expect("close");

    // Verify every placement is orthonormal, matches independent tree composition <= 1e-9 mm,
    // and remaining_dof is valid.
    let read_doc = Document::open_read_only(&path).expect("reopen");
    let built = rebuild_cold(&read_doc, &mut kernel, &ctx).expect("rebuild 50");
    assert!(built.all_built(), "{:?}", built.report());
    let eval_asm = built.assembly().expect("test value");
    let stored_asm = read_doc
        .assembly()
        .expect("test value")
        .expect("test value");
    let tree = stored_asm.analyze_tree().expect("test value");
    let mate_map: BTreeMap<_, _> = stored_asm.mates.iter().map(|m| (m.id, m)).collect();
    let mut indep: BTreeMap<OccurrenceId, Transform> = BTreeMap::new();
    for node in &tree.order {
        let w = match (node.parent, node.parent_mate) {
            (None, _) => Transform::IDENTITY,
            (Some(p), Some(m_id)) => {
                let em = &eval_asm.mates[&m_id];
                solve_child_placement(
                    &indep[&p],
                    em.first_frame.expect("test value"),
                    em.second_frame.expect("test value"),
                    mate_map[&m_id],
                    node.traversed_forward,
                )
                .expect("test value")
            }
            _ => unreachable!(),
        };
        let actual = eval_asm.instance(node.instance).expect("test value");
        assert_orthonormal(&actual.world);
        assert!(max_transform_error(&actual.world, &w) <= 1e-9);
        assert!(actual.remaining_dof <= 6);
        indep.insert(node.instance, w);
    }
    let before_snapshot_worlds: BTreeMap<OccurrenceId, Transform> = eval_asm
        .instances
        .iter()
        .map(|(&id, inst)| (id, inst.world))
        .collect();
    built.release_all(&mut kernel);
    read_doc.close().expect("close");

    // Edit part dimension (Block height 10 -> 18 mm) inside LiveDocument, then Undo, save & reopen!
    let sess_dir = dir.path().join("sess");
    std::fs::create_dir_all(&sess_dir).expect("mkdir sess");
    let session = DocumentSession::open_in(&sess_dir, &path, Default::default()).expect("session");
    let mut live = LiveDocument::open(
        session,
        OcctKernel::new().expect("occt"),
        |k, b| k.import_step(b),
        TessellationParams::default(),
        &ctx,
    )
    .expect("live open");
    assert_eq!(live.scene().snapshot.meshes().len(), 1);
    assert_eq!(live.scene().snapshot.draws().len(), 50);

    let ver = live.session().current().version();
    let pending = live
        .apply(
            ver,
            vec![
                EditChange::constant(block.extrude, ExpressionSlot::ExtrudeDistance, 18.0)
                    .expect("18mm"),
            ],
            &ctx,
        )
        .expect("edit block height");
    pending.commit_step().expect("commit");
    assert_eq!(live.scene().snapshot.draws().len(), 50);

    // Check edited placements actually moved where Z-mates exist.
    {
        let d = Document::open_read_only(live.session().current().path()).expect("open");
        let b = rebuild_cold(&d, &mut kernel, &ctx).expect("rebuild");
        let moved_any = b
            .assembly()
            .expect("test value")
            .instances
            .iter()
            .any(|(id, inst)| max_transform_error(&inst.world, &before_snapshot_worlds[id]) > 1.0);
        assert!(moved_any, "editing block height must move Z-mated children");
        b.release_all(&mut kernel);
        d.close().expect("close");
    }

    // Undo restores exact pre-edit placements!
    let undo_pending = live.undo(&ctx).expect("undo");
    undo_pending.commit_step().expect("commit undo");
    {
        let d = Document::open_read_only(live.session().current().path()).expect("open");
        let b = rebuild_cold(&d, &mut kernel, &ctx).expect("rebuild");
        for (id, inst) in &b.assembly().expect("test value").instances {
            assert!(
                max_transform_error(&inst.world, &before_snapshot_worlds[id]) <= 1e-9,
                "Undo must restore exact placement for {id}"
            );
        }
        b.release_all(&mut kernel);
        d.close().expect("close");
    }

    // Save to new path and reopen -> exact placements preserved.
    let saved_copy = dir.path().join("random_50_saved.fcad");
    std::fs::copy(live.session().current().path(), &saved_copy).expect("copy saved");
    drop(live);
    let reopened = Document::open_read_only(&saved_copy).expect("reopen saved");
    let b = rebuild_cold(&reopened, &mut kernel, &ctx).expect("rebuild reopened");
    for (id, inst) in &b.assembly().expect("test value").instances {
        assert!(max_transform_error(&inst.world, &before_snapshot_worlds[id]) <= 1e-9);
    }
    b.release_all(&mut kernel);
    reopened.close().expect("close");
    assert_eq!(kernel.live_shape_count(), 0);
}

#[test]
fn part_document_without_assembly_has_no_assembly_tables_or_json_field() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("plain_part.fcad");
    let mut doc = Document::create(&path).expect("create");
    let b = add_box_body(&mut doc, "Plate", 0.0, 0.0, 40.0, 30.0, 8.0);
    doc.write_changes(&[
        EditChange::constant(b.extrude, ExpressionSlot::ExtrudeDistance, 12.0).expect("12"),
    ])
    .expect("edit");
    assert!(doc.assembly().expect("read").is_none());
    doc.close().expect("close");

    // Verify SQLite schema has neither `assembly` nor `assembly_sources`.
    let conn = rusqlite::Connection::open(&path).expect("sqlite");
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_schema WHERE type='table' AND name IN ('assembly', 'assembly_sources')",
            [],
            |r| r.get(0),
        )
        .expect("query");
    assert_eq!(
        count, 0,
        "part documents without assemblies must not create assembly tables"
    );
    drop(conn);

    // Verify CLI inspect --json omits `assembly` completely.
    let inspected = parse_cli_json(&["inspect", path.to_str().expect("test value"), "--json"]);
    assert!(
        inspected["result"].get("assembly").is_none(),
        "non-assembly inspect --json must omit assembly field"
    );
}

#[test]
fn step_definition_component_in_assembly_round_trips() {
    if !ferritecad_fixtures::native_dependencies(&[(is_available(), "OCCT")]) {
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    // Create a clean single-part STEP file from a cylinder part.
    let src_fcad = dir.path().join("bushing.fcad");
    {
        let mut d = Document::create(&src_fcad).expect("create");
        let _ = add_cylinder_body(&mut d, "Bushing", 0.0, 0.0, 8.0, 12.0);
        d.close().expect("close");
    }
    let step_src = dir.path().join("bushing.step");
    let ctx = OperationContext::default();
    export_document_as_step(
        &src_fcad,
        &step_src,
        Existing::Replace,
        OcctKernel::new,
        &ctx,
    )
    .expect("export bushing step");

    // Import into assembly document and register as StepDefinition component with 3 instances!
    let asm_path = dir.path().join("step_asm.fcad");
    let mut doc = Document::create(&asm_path).expect("create");
    let import_id = ObjectId::new();
    let mut kernel = OcctKernel::new().expect("occt");
    let batch = ferritecad_jobs::add_step(
        import_id,
        Some("Bushing STEP".into()),
        &step_src,
        false,
        &mut kernel,
        &ctx,
    )
    .expect("add step");
    doc.write_changes(&batch.changes).expect("write step");

    let def_key = {
        let obj = doc
            .object(import_id)
            .expect("test value")
            .expect("test value");
        let ObjectPayload::ImportedStep(step) = obj.payload else {
            panic!("expected imported step");
        };
        step.scene.definitions[0].key.clone()
    };

    let asm_id = ObjectId::new();
    let c_step = ObjectId::new();
    let insts = [
        OccurrenceId::new(),
        OccurrenceId::new(),
        OccurrenceId::new(),
    ];
    let mut changes = vec![
        EditChange::Assembly(Box::new(AssemblyEdit::RenameAssembly {
            id: asm_id,
            name: "STEP Bushings".into(),
        })),
        EditChange::Assembly(Box::new(AssemblyEdit::AddStepComponent {
            id: c_step,
            name: Some("Bushing".into()),
            import: import_id,
            definition_key: def_key,
        })),
    ];
    for (idx, &id) in insts.iter().enumerate() {
        changes.push(EditChange::Assembly(Box::new(AssemblyEdit::AddInstance {
            id,
            component: c_step,
            name: Some(format!("Bushing {}", idx + 1)),
            placement: translation((idx as f64) * 30.0, 0.0, 0.0),
            grounded: idx == 0,
            visible: true,
        })));
    }
    doc.write_changes(&changes).expect("write step assembly");
    doc.close().expect("close");

    // Verify snapshot shares 1 mesh across 3 instances and STEP export writes 3 placed occurrences!
    let scene = snapshot_of(
        &asm_path,
        &mut kernel,
        |k, b| k.import_step(b),
        &TessellationParams::default(),
        &ctx,
    )
    .expect("snapshot");
    assert_eq!(scene.snapshot.meshes().len(), 1);
    assert_eq!(scene.snapshot.draws().len(), 3);

    let step_out = dir.path().join("bushings_out.step");
    let exported = export_document_as_step(
        &asm_path,
        &step_out,
        Existing::Replace,
        OcctKernel::new,
        &ctx,
    )
    .expect("export step");
    assert_eq!(exported.bodies, 3);
    assert!(exported.omissions.is_empty());

    let re = kernel
        .import_step(&std::fs::read(&step_out).expect("test value"))
        .expect("reimport");
    let persisted = re
        .scene()
        .expect("step scene")
        .persist()
        .expect("test value");
    let worlds = ferritecad_scene::world_placements(&persisted).expect("test value");
    for s in re.scene().expect("step scene").shapes() {
        kernel.release(s);
    }
    let parents: std::collections::BTreeSet<_> = persisted
        .instances
        .iter()
        .filter_map(|i| i.parent)
        .collect();
    let leaves: Vec<_> = persisted
        .instances
        .iter()
        .enumerate()
        .filter(|(i, _)| !parents.contains(&(*i as u32)))
        .collect();
    assert_eq!(leaves.len(), 3);
    for (idx, (_, leaf)) in leaves.iter().enumerate() {
        let pos = worlds[leaves[idx].0]
            .apply_to_point(Point3::ORIGIN)
            .expect("test value");
        assert!(
            (pos.x - (idx as f64) * 30.0).abs() <= 1e-9,
            "leaf {:?} at {pos:?}",
            leaf.name
        );
    }
    assert_eq!(kernel.live_shape_count(), 0);
}
