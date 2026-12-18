// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_kernel::{FaceSurface, ShapeTopology};
use ferritecad_types::{CadError, Vec3};
use std::fmt::Write as _;
use std::time::Instant;

// These cases have planar faces and complete vertical cylindrical faces. The seam
// vertices give the axial extent of each cylinder, including the inner wall.
fn area(kernel: &mut OcctKernel, topology: &ShapeTopology) -> Result<f64> {
    let mut total = 0.;
    for face in topology.entities(SubShapeKind::Face) {
        total += match kernel.face_surface(face)? {
            FaceSurface::Plane => kernel.face_plane(face)?.2,
            FaceSurface::Cylinder { radius } => {
                let (_, axis) = kernel.cylinder_axis(face)?;
                close_to(axis[2].abs(), 1.);
                let mut low = f64::INFINITY;
                let mut high = f64::NEG_INFINITY;
                for vertex in topology.entities(SubShapeKind::Vertex) {
                    if topology.adjacent_faces[&vertex].contains(&face) {
                        let z = kernel.vertex_point(vertex)?.z;
                        low = low.min(z);
                        high = high.max(z);
                    }
                }
                assert!(high > low);
                2. * PI * radius * (high - low)
            }
            _ => return Err(CadError::input("unexpected surface in the shell corpus")),
        };
    }
    Ok(total)
}

#[test]
fn shell_corpus_compares_semantic_names_bounds_and_surfaces_and_times_cold_rebuilds() -> Result<()>
{
    if !available() {
        return Ok(());
    }
    let ctx = OperationContext::default();
    let mut table = String::from(
        "case\tvolume\tarea\txmin\txmax\tymin\tymax\tzmin\tzmax\tfaces\tedges\tvertices\tambiguous\tsolids\tnames\n",
    );
    for (label, blank, openings, wall, volume, surface) in [
        (
            "box-top",
            Blank::Box,
            1,
            2.,
            7152.,
            2. * (40. * 30. + 40. * 20. + 30. * 20.) + 2. * (36. + 26.) * 18.,
        ),
        (
            "box-through",
            Blank::Box,
            2,
            2.,
            5280.,
            2. * (40. + 30. + 36. + 26.) * 20. + 2. * 264.,
        ),
        (
            "box-adjacent",
            Blank::Box,
            3,
            2.,
            5856.,
            2. * (40. * 30. + 40. * 20. + 30. * 20.) + 2. * 28. * 18.,
        ),
        ("cylinder-top", Blank::Cylinder, 1, 1., 461. * PI, 942. * PI),
        (
            "cylinder-adjacent",
            Blank::Cylinder,
            3,
            1.,
            100. * PI,
            220. * PI,
        ),
    ] {
        let root = tempfile::tempdir()?;
        let path = root.path().join("model.fcad");
        let mut m = Model::new(&path, &mut OcctKernel::new()?, blank)?;
        let mut faces = vec![m.top];
        match openings {
            2 => faces.push(m.bottom),
            3 => faces.push(m.side),
            _ => {}
        }
        let shell = shell_model::id(20);
        m.document.write_changes(&[EditChange::AddFeature {
            object: shell,
            body: m.body,
            name: None,
            feature: FeatureAddition::Shell {
                direction: ferritecad_document::ShellDirection::Inward,
                faces,
                thickness_mm: Expression::constant(wall)?,
            },
        }])?;
        m.document.close()?;
        let mut times = Vec::new();
        let mut first = None;
        for _ in 0..11 {
            let doc = Document::open_read_only(&path)?;
            let mut k = OcctKernel::new()?;
            let start = Instant::now();
            let b = rebuild_cold(&doc, &mut k, &ctx)?;
            times.push(start.elapsed());
            assert!(b.all_built(), "{:?}", b.report());
            let n = &b.topology().features[&shell];
            let h = b.shape(shell).expect("shell");
            let v = k.shape_stats(h)?.1;
            let a = area(&mut k, &n.topology)?;
            close_to(v, volume);
            close_to(a, surface);
            let mut row = format!("{label}\t{v:.12}\t{a:.12}");
            for direction in [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]] {
                let [x, y, z] = direction;
                let [min, max] = k.projected_bounds(h, Vec3::new(x, y, z)?)?;
                write!(row, "\t{min:.12}\t{max:.12}").expect("string");
            }
            for kind in [SubShapeKind::Face, SubShapeKind::Edge, SubShapeKind::Vertex] {
                write!(row, "\t{}", n.topology.entities(kind).count()).expect("string");
            }
            write!(row, "\t{}\t{}\t", n.ambiguous().count(), k.solid_count(h)?).expect("string");
            for (name, descendants) in &n.ancestry {
                let owner = b
                    .topology()
                    .producer(&name.digest)
                    .expect("semantic producer");
                let mut outputs: Vec<_> =
                    descendants.iter().map(|h| n.entities[h].digest).collect();
                outputs.sort();
                write!(row, "{owner}:{}:{}=", name.kind, name.digest).expect("string");
                for digest in outputs {
                    write!(row, "{digest},").expect("string");
                }
                row.push(';');
            }
            if let Some(first) = &first {
                assert_eq!(first, &row, "repeat of {label}");
            } else {
                first = Some(row);
            }
            b.release_all(&mut k);
        }
        writeln!(table, "{}", first.expect("measurements")).expect("string");
        times.sort();
        println!(
            "{label}: 11 cold rebuilds, median {:?}, range {:?} to {:?}",
            times[5], times[0], times[10]
        );
    }
    if let Some(dir) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write;
        std::fs::File::create_new(std::path::PathBuf::from(dir).join("shell.tsv"))?
            .write_all(table.as_bytes())?;
    }
    Ok(())
}
