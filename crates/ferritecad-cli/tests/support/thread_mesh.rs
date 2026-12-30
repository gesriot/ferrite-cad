// SPDX-License-Identifier: MIT
//! Check the triangles as delivered, including conversion to binary32.
use ferritecad_document::ThreadSpec;
use std::collections::BTreeSet;
type Point = [f64; 3];
type Triangle = [Point; 3];
fn delta(a: Point, b: Point) -> Point {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: Point, b: Point) -> Point {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn edges(t: Triangle) -> Triangle {
    [delta(t[1], t[0]), delta(t[2], t[1]), delta(t[0], t[2])]
}
fn range(t: Triangle, axis: Point) -> (f64, f64) {
    let [a, b, c] = t.map(|p| dot(p, axis));
    (a.min(b).min(c), a.max(b).max(c))
}

// Separating axes for two triangles, including in-plane edge normals for
// coplanar caps. Neighbours may meet along their shared edge or vertex.
fn crosses(a: Triangle, b: Triangle) -> bool {
    let touching = a.iter().any(|p| b.contains(p));
    let separated = |axis: Point| {
        let tol = 1e-10 * dot(axis, axis).sqrt();
        let (al, ah) = range(a, axis);
        let (bl, bh) = range(b, axis);
        let overlap = ah.min(bh) - al.max(bl);
        overlap < -tol
            || (touching
                && overlap <= tol
                && (ah - bl).min(bh - al) <= tol
                && (ah - al).max(bh - bl) > tol)
    };
    let ea = edges(a);
    let eb = edges(b);
    let n = cross(ea[0], ea[1]);
    let m = cross(eb[0], eb[1]);
    !separated(n)
        && !separated(m)
        && !ea
            .iter()
            .any(|&u| separated(cross(n, u)) || eb.iter().any(|&v| separated(cross(u, v))))
        && !eb.iter().any(|&v| separated(cross(m, v)))
}

pub(super) fn check(bytes: &[u8], inside: bool, s: ThreadSpec) {
    let count = u32::from_le_bytes(bytes[80..84].try_into().expect("count")) as usize;
    assert_eq!(bytes.len(), 84 + 50 * count);
    let mut directed = BTreeSet::new();
    let mut triangles = Vec::new();
    let mut section = 0;
    let mut error: f64 = 0.;
    let axis = [0., 0., 1.];
    for record in bytes[84..].as_chunks::<50>().0 {
        let t: Triangle = std::array::from_fn(|i| {
            std::array::from_fn(|j| {
                let pos = 12 + 12 * i + 4 * j;
                f32::from_le_bytes(record[pos..pos + 4].try_into().expect("point")).into()
            })
        });
        let bits = t.map(|p| p.map(f64::to_bits));
        for i in 0..3 {
            let j = (i + 1) % 3;
            assert_ne!(bits[i], bits[j]);
            assert!(
                directed.insert((bits[i], bits[j])),
                "repeated directed edge"
            );
            // Meridional section through the positive Y half-plane.
            let (a, b) = (t[i], t[j]);
            if a[0] <= 30. && b[0] > 30. {
                let u = (30. - a[0]) / (b[0] - a[0]);
                let z = a[2] + u * (b[2] - a[2]);
                let r = a[1] + u * (b[1] - a[1]) - 20.;
                if r > 0. && r < 6. && z > 1e-4 && z < 9.9999 {
                    let turn = ((10. - z) / s.pitch - 0.25).rem_euclid(1.);
                    let flank = (turn - 0.125).min(1. - turn).max(0.);
                    let basic = (5. - 3_f64.sqrt() * s.pitch * flank).max(s.minor_radius());
                    let radius = if inside {
                        basic.max(4.25) + 0.1
                    } else {
                        basic - 0.1
                    };
                    error = error.max((r - radius).abs());
                    section += 1;
                }
            }
        }
        let (low, high) = range(t, axis);
        triangles.push((low, high, t));
    }
    eprintln!("{count} triangles, {section} section points, maximum radial error {error} mm");
    assert!(section > 20 && error < 0.05);
    assert!(
        directed.iter().all(|&(a, b)| directed.contains(&(b, a))),
        "open boundary"
    );
    triangles.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (i, &(_, high, a)) in triangles.iter().enumerate() {
        let [x, y] = [0, 1].map(|j| a.map(|p| p[j]));
        let lower = [x, y].map(|[a, b, c]| a.min(b).min(c));
        let upper = [x, y].map(|[a, b, c]| a.max(b).max(c));
        for &(low, _, b) in &triangles[i + 1..] {
            if low > high {
                break;
            }
            if (0..2)
                .any(|j| b.iter().all(|p| p[j] < lower[j]) || b.iter().all(|p| p[j] > upper[j]))
            {
                continue;
            }
            assert!(!crosses(a, b), "self-intersection {a:?} {b:?}");
        }
    }
}
