// SPDX-License-Identifier: MIT
//! FCAD_SEED selects the first independent specimen, FCAD_PARTS the count
//! per family. Run the ignored test with --nocapture --test-threads=1.
//! To replay a single specimen set FCAD_FAMILY and FCAD_PARTS=1 as well.
#[allow(dead_code)]
#[path = "../../ferritecad-fixtures/tests/support/pattern_model.rs"]
mod model;
#[path = "random_parts/models.rs"]
mod models;

use ferritecad_document::*;
use ferritecad_eval::{RebuildResult, rebuild_cold};
use ferritecad_jobs::drawing::{LineKind, Options, Paper, Sheet, View};
use ferritecad_kernel::{
    DrawingPart, GeometryKernel, Mesh, OperationContext, ProgressSink, ShapeHandle,
    TessellationParams,
};
use ferritecad_occt::OcctKernel;
use ferritecad_types::{CadError, Result, Transform};
use model::id;
use std::{collections::HashSet, time::Duration};

struct Random(u64);
impl Random {
    fn next(&mut self) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 32) as u32
    }
    fn range(&mut self, low: f64, high: f64) -> f64 {
        low + (high - low) * f64::from(self.next()) / f64::from(u32::MAX)
    }
    fn index(&mut self, n: usize) -> usize {
        self.next() as usize % n
    }
}

// A progress callback is deterministic for rebuilds. Meshing and outline
// reading have no progress reports, so race a timer against those workers.
fn at_progress(r: &mut Random) -> OperationContext {
    let ctx = OperationContext::default();
    let token = ctx.cancel().clone();
    let threshold = r.range(0.01, 0.95);
    ctx.with_progress(ProgressSink::new(move |f| {
        if f >= threshold && f < 1. {
            token.cancel()
        }
    }))
}

fn interrupt<T>(
    r: &mut Random,
    mut work: impl FnMut(&OperationContext) -> Result<T>,
) -> Result<()> {
    let ctx = OperationContext::default();
    let delay = Duration::from_micros(r.index(350) as u64);
    let result = std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(delay);
            ctx.cancel().cancel();
        });
        work(&ctx)
    });
    match result {
        Err(CadError::Cancelled) => Ok(()),
        Err(e) => Err(e),
        // A tiny input can finish first. Still exercise the cancelled path.
        Ok(_) => {
            assert!(matches!(work(&ctx), Err(CadError::Cancelled)));
            Ok(())
        }
    }
}

fn mesh_volume(m: &Mesh) -> Result<f64> {
    m.validate()?;
    assert!(!m.indices.is_empty());
    let mut edges = HashSet::new();
    let vertices = m.positions.as_chunks::<3>().0;
    let mut volume = 0.;
    for tri in m.indices.as_chunks::<3>().0 {
        let points = tri.map(|i| vertices[i as usize]);
        let keys = points.map(|p| p.map(|x| if x == 0. { 0 } else { x.to_bits() }));
        for i in 0..3 {
            let (a, b) = (keys[i], keys[(i + 1) % 3]);
            assert!(
                a != b && edges.insert((a, b)),
                "collapsed or repeated link {points:?}"
            );
        }
        let [a, b, c] = points.map(|p| p.map(f64::from));
        volume += a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0]);
    }
    for &(a, b) in &edges {
        assert!(
            edges.contains(&(b, a)),
            "unpaired link {:?} to {:?}",
            a.map(f32::from_bits),
            b.map(f32::from_bits)
        );
    }
    Ok(volume / 6.)
}

fn drawing(
    k: &mut OcctKernel,
    d: &Document,
    b: &RebuildResult,
    shape: ShapeHandle,
    r: &mut Random,
    kind: &str,
) -> Result<()> {
    let part = DrawingPart {
        shape,
        placement: Transform::IDENTITY,
    };
    let views = &[View::Top, View::Front, View::Right, View::Isometric][..1 + r.index(4)];
    let scale = [0.2, 0.5, 1., 1.5][r.index(4)];
    let ctx = OperationContext::default();
    let live = k.live_shape_count();
    interrupt(r, |c| k.drawing(&[part], views, scale, c))?;
    assert_eq!(k.live_shape_count(), live);
    let raw = k.drawing(&[part], views, scale, &ctx)?;
    assert!(raw.omitted.is_empty());
    assert_eq!(raw.views.len(), views.len());
    for v in &raw.views {
        assert!(v.iter().any(|l| l.kind == LineKind::Visible));
        assert!(
            v.iter()
                .flat_map(|l| [l.start, l.end])
                .flatten()
                .all(f64::is_finite)
        );
    }
    let opts = Options {
        views: views.iter().copied().collect(),
        scale,
        paper: Paper::A2,
        ..Default::default()
    };
    let mut layout = Sheet::defaults(d);
    layout.auto_scale = false;
    layout.auto_paper = false;
    let mut compose =
        |plan, c: &OperationContext| Sheet::compose_live(d, &opts, plan, layout, b, k, c);
    let mut plan = compose(None, &ctx)?.plan;
    let section = kind != "shaft" && kind != "pipe";
    if section {
        plan.section = Some(SectionView {
            source: View::Top,
            vertical: true,
            offset: 20.,
            center: [0.; 2],
        });
    }
    let cancelled = at_progress(r);
    let stopped = compose(Some(plan.clone()), &cancelled);
    assert!(
        matches!(stopped, Err(CadError::Cancelled)),
        "sheet cancellation: {:?}",
        stopped.err()
    );
    assert_eq!(k.live_shape_count(), live);
    let mut sheet = Sheet::compose_live(d, &opts, Some(plan), layout, b, k, &ctx)?;
    assert_eq!(k.live_shape_count(), live);
    if section {
        assert!(sheet.section_area() > 0.);
    }
    assert!(sheet.drawing.omissions.is_empty());
    assert_eq!(sheet.drawing.views.len(), views.len());
    for requested in views {
        let v = sheet
            .drawing
            .views
            .iter()
            .find(|v| v.view == *requested)
            .expect("missing projection");
        assert!(
            v.strokes
                .iter()
                .any(|s| s.kind == LineKind::Visible && s.points.len() >= 2)
        );
        assert!(
            v.strokes
                .iter()
                .flat_map(|s| &s.points)
                .flatten()
                .all(|v| v.is_finite())
        );
    }
    let before = sheet.plan.clone();
    if let Err(e) = sheet.auto() {
        assert!(e.to_string().contains("No space for dimensions"), "{e}");
        assert_eq!(sheet.plan, before);
        eprintln!("No space for dimensions");
    }
    assert!(!sheet.page().svg(&ctx)?.is_empty());
    Ok(())
}

const FAMILIES: [&str; 9] = [
    "drawing", "mesh", "scale", "pipe", "curve", "outline", "snap", "grid", "joint",
];
fn sweep(families: &[&str], start: u64, n: u64) -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut k = OcctKernel::new()?;
    for &family in families {
        let index = FAMILIES
            .iter()
            .position(|&name| name == family)
            .expect("FCAD_FAMILY");
        for seed in start..start + n {
            let mut r = Random(seed ^ ((index as u64 + 1) << 47));
            let kind = match family {
                "drawing" | "mesh" => {
                    ["plate", "housing", "pipe", "shaft", "step"][(seed % 5) as usize]
                }
                _ => family,
            };
            eprintln!("BEGIN {family} {kind} seed={seed}");
            let dir = tempfile::tempdir()?;
            let mut d = Document::create(dir.path().join("part.fcad"))?;
            let expected = models::make(kind, &mut d, &mut k, &mut r)?;
            let version = d.content_version()?;
            d.close()?;
            let d = Document::open_read_only(dir.path().join("part.fcad"))?;
            assert_eq!(d.content_version()?, version);
            let cancelled = at_progress(&mut r);
            match rebuild_cold(&d, &mut k, &cancelled) {
                Ok(b) => {
                    b.release_all(&mut k);
                    assert!(!cancelled.cancel().is_cancelled());
                }
                Err(CadError::Cancelled) => {}
                Err(e) => return Err(e),
            }
            assert_eq!(k.live_shape_count(), 0, "cancelled rebuild");
            let ctx = OperationContext::default();
            let b = rebuild_cold(&d, &mut k, &ctx)?;
            assert!(b.all_built(), "{:?}", b.report());
            let shape = b.shape(id(2)).expect("body");
            assert_eq!(k.solid_count(shape)?, 1);
            let volume = k.shape_stats(shape)?.1;
            assert!(
                (expected - volume).abs() <= 1e-7 * expected,
                "expected {expected}, got {volume}"
            );
            let params = TessellationParams::new(r.range(0.004, 0.012), r.range(0.2, 0.5), false)?;

            let live = k.live_shape_count();
            if family == "mesh" {
                interrupt(&mut r, |c| k.tessellate_for_view(shape, &params, c))?;
                assert_eq!(k.live_shape_count(), live);
            }
            let mesh = k.tessellate_for_view(shape, &params, &ctx)?;
            let packed = mesh_volume(&mesh)?;
            assert!(
                (volume - packed).abs() <= 0.025 * volume,
                "packed {packed}, solid {volume}"
            );
            if family == "drawing" {
                drawing(&mut k, &d, &b, shape, &mut r, kind)?;
            }
            b.release_all(&mut k);
            assert_eq!(k.live_shape_count(), 0, "released part");
            eprintln!("END {family} {kind} seed={seed}");
        }
    }
    Ok(())
}

#[test]
fn short_parts() -> Result<()> {
    sweep(&FAMILIES, 0, 5)
}

#[test]
fn partial_thread_keeps_a_closed_mesh_and_a_complete_projection() -> Result<()> {
    // These runouts respectively lost a face, a projection and a boundary link.
    sweep(&["mesh"], 8, 1)?;
    sweep(&["drawing"], 53, 1)?;
    sweep(&["drawing"], 63, 1)
}

#[test]
#[ignore = "500 specimens per family"]
fn extended_parts() -> Result<()> {
    let family = std::env::var("FCAD_FAMILY").ok();
    let number =
        |name: &str, default| std::env::var(name).map_or(default, |s| s.parse().expect("number"));
    let filter = family.as_deref();
    sweep(
        filter.as_ref().map_or(&FAMILIES[..], std::slice::from_ref),
        number("FCAD_SEED", 0),
        number("FCAD_PARTS", 500),
    )
}
