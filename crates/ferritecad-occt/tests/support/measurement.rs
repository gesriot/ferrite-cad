// SPDX-License-Identifier: MIT
use ferritecad_eval::RebuildResult;
use ferritecad_kernel::{GeometryKernel, SubShapeKind as Kind};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{ObjectId, Result, Vec3};
use std::fmt::Write;

pub fn header() -> String {
    String::from(
        "case\tvolume\txmin\txmax\tymin\tymax\tzmin\tzmax\t\
         faces\tedges\tvertices\tambiguous\tsolids\tnames\n",
    )
}

pub fn row(case: &str, b: &RebuildResult, k: &mut OcctKernel, object: ObjectId) -> Result<String> {
    let n = &b.topology().features[&object];
    let h = b.shape(object).expect("measured feature");
    let mut line = format!("{case}\t{:.12}", k.shape_stats(h)?.1);
    for v in [Vec3::X, Vec3::Y, Vec3::Z] {
        let [lo, hi] = k.projected_bounds(h, v)?;
        write!(line, "\t{lo:.12}\t{hi:.12}").expect("string");
    }
    for kind in [Kind::Face, Kind::Edge, Kind::Vertex] {
        write!(line, "\t{}", n.topology.entities(kind).count()).expect("string");
    }
    write!(line, "\t{}\t{}\t", n.ambiguous().count(), k.solid_count(h)?).expect("string");
    for (name, set) in &n.ancestry {
        let owner = b.topology().producer(&name.digest).expect("producer");
        let mut members: Vec<_> = set.iter().map(|h| n.entities[h].digest).collect();
        members.sort();
        write!(line, "{owner}:{}:{}=", name.kind, name.digest).expect("string");
        for digest in members {
            write!(line, "{digest},").expect("string");
        }
        line.push(';');
    }
    Ok(line)
}
