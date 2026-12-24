// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_document::ShellDirection::{Inward, Outward};
use ferritecad_document::{Point2, ShellDirection, Sketch, SketchCurve, SketchGeometry};
use ferritecad_fixtures::result_sets::rectangle;
use ferritecad_types::StableEntityId;
use shell_model::id;
use std::fmt::Write as _;
use std::path::Path;

#[derive(Clone, Copy, Debug)]
enum Stock {
    Block,
    Cylinder,
    Angle,
    Round,
    Slot,
}

use Stock::*;

fn blank(path: &Path, k: &mut OcctKernel, stock: Stock) -> Result<Model> {
    let plane = id(1);
    let profile = match stock {
        Block => return Model::new(path, k, Blank::Box),
        Cylinder => return Model::new(path, k, Blank::Cylinder),
        Slot => {
            let mut plate = rectangle(plane, [0., 0.], [60., 40.])?;
            let cut = rectangle(plane, [20., 18.], [40., 22.])?;
            plate.curves.extend(cut.curves);
            return Model::prism(Document::create(path)?, k, plate, 10.);
        }
        Angle | Round => {
            let points = if matches!(stock, Angle) {
                &[
                    [0., 0.],
                    [40., 0.],
                    [40., 12.],
                    [15., 12.],
                    [15., 30.],
                    [0., 30.],
                    [0., 0.],
                ][..]
            } else {
                &[[5., 0.], [40., 0.], [40., 30.], [0., 30.], [0., 5.]][..]
            };
            let mut curves = Vec::new();
            for pair in points.windows(2) {
                curves.push(SketchCurve {
                    projection: None,
                    id: StableEntityId::new(),
                    construction: false,
                    geometry: SketchGeometry::Line {
                        start: Point2::new(pair[0][0], pair[0][1])?,
                        end: Point2::new(pair[1][0], pair[1][1])?,
                    },
                });
            }
            if matches!(stock, Round) {
                curves.push(SketchCurve {
                    projection: None,
                    id: StableEntityId::new(),
                    construction: false,
                    geometry: SketchGeometry::Arc {
                        center: Point2::new(5., 5.)?,
                        radius: 5.,
                        start_angle: PI,
                        end_angle: 1.5 * PI,
                    },
                });
            }
            Sketch {
                plane,
                curves,
                constraints: vec![],
            }
        }
    };
    Model::prism(Document::create(path)?, k, profile, 20.)
}

pub(super) fn add(m: &mut Model, direction: ShellDirection, openings: usize, t: f64) -> Result<()> {
    let faces = [m.top, m.side][..openings].to_vec();
    m.document.write_changes(&[EditChange::AddFeature {
        object: id(20),
        body: m.body,
        name: Some("Housing".into()),
        feature: FeatureAddition::Shell {
            direction,
            faces,
            thickness_mm: Expression::constant(t)?,
        },
    }])?;
    Ok(())
}

fn check(k: &mut OcctKernel, b: &RebuildResult, expected: f64) -> Result<()> {
    assert!(b.all_built(), "{:?}", b.report());
    let shape = b.shape(id(20)).expect("shell");
    assert!(k.is_valid(shape)?);
    assert_eq!(k.solid_count(shape)?, 1);
    let actual = k.shape_stats(shape)?.1;
    let relative = (actual - expected).abs() / expected;
    println!("wall {actual:.14} expected {expected:.14} relative {relative:e}");
    assert!(relative < 1e-12);
    Ok(())
}

fn case(
    stock: Stock,
    direction: ShellDirection,
    openings: usize,
    t: f64,
    expected: f64,
) -> Result<()> {
    if !available() {
        return Ok(());
    }
    let root = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let mut m = blank(&root.path().join("wall.fcad"), &mut k, stock)?;
    add(&mut m, direction, openings, t)?;
    let b = rebuild_cold(&m.document, &mut k, &OperationContext::default())?;
    check(&mut k, &b, expected)?;
    b.release_all(&mut k);
    Ok(())
}

#[test]
fn open_outward_box() -> Result<()> {
    case(Block, Outward, 1, 2., 44. * 34. * 22. - 40. * 30. * 20.)
}
#[test]
fn adjacent_outward_openings() -> Result<()> {
    case(Block, Outward, 2, 2., 44. * 32. * 22. - 40. * 30. * 20.)
}
#[test]
fn closed_outward_box() -> Result<()> {
    case(Block, Outward, 0, 2., 44. * 34. * 24. - 40. * 30. * 20.)
}
#[test]
fn closed_inward_box() -> Result<()> {
    case(Block, Inward, 0, 2., 40. * 30. * 20. - 36. * 26. * 16.)
}
#[test]
fn open_outward_cylinder() -> Result<()> {
    case(
        Cylinder,
        Outward,
        1,
        1.,
        PI * (11. * 11. * 21. - 10. * 10. * 20.),
    )
}
#[test]
fn closed_outward_cylinder() -> Result<()> {
    case(
        Cylinder,
        Outward,
        0,
        1.,
        PI * (11. * 11. * 22. - 10. * 10. * 20.),
    )
}
#[test]
fn closed_inward_cylinder() -> Result<()> {
    case(
        Cylinder,
        Inward,
        0,
        1.,
        PI * (10. * 10. * 20. - 9. * 9. * 18.),
    )
}
#[test]
fn a_reentrant_corner_meets_sharply() -> Result<()> {
    let a = 40. * 12. + 15. * 18.;
    let p = 2. * (40. + 30.);
    case(
        Angle,
        Outward,
        0,
        2.,
        (a + p * 2. + 4. * 4.) * 24. - a * 20.,
    )
}
#[test]
fn a_tangent_round_grows_with_the_wall() -> Result<()> {
    let q = 1. - PI / 4.;
    case(
        Round,
        Outward,
        0,
        2.,
        (44. * 34. - q * 49.) * 24. - (40. * 30. - q * 25.) * 20.,
    )
}

fn failure(stock: Stock, direction: ShellDirection, n: usize, t: f64) -> Result<String> {
    let dir = tempfile::tempdir()?;
    let mut k = OcctKernel::new()?;
    let mut m = blank(&dir.path().join("wall.fcad"), &mut k, stock)?;
    add(&mut m, direction, n, t)?;
    let b = rebuild_cold(&m.document, &mut k, &OperationContext::default())?;
    assert!(b.shape(id(20)).is_none());
    let errors = &b.report().failed;
    assert_eq!(errors.len(), 1, "{errors:?}");
    let e = &errors[0];
    assert_eq!((e.id, e.kind.as_str()), (id(20), "kernel"));
    println!("{stock:?} {t} {n}: {}", e.message);
    let text = e.message.clone();
    b.release_all(&mut k);
    Ok(text)
}
#[test]
fn inverted_outward_disk_is_refused() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let text = failure(Cylinder, Outward, 2, 1.)?;
    assert_eq!(
        text,
        format!(
            "geometry kernel failure: Shell {} at wall thickness 1 mm: geometry kernel failure: \
         hollowing a solid: the outward wall has a retained face with the wrong orientation",
            id(20)
        )
    );
    Ok(())
}
#[test]
fn the_box_cavity_collapses_at_half_height() -> Result<()> {
    if !available() {
        return Ok(());
    }
    case(Block, Inward, 0, 9.9, 40. * 30. * 20. - 20.2 * 10.2 * 0.2)?;
    for t in [10f64.next_down(), 10., 10f64.next_up(), 15.] {
        failure(Block, Inward, 0, t)?;
    }
    Ok(())
}
#[test]
fn the_offset_fills_a_slot_only_after_contact() -> Result<()> {
    if !available() {
        return Ok(());
    }
    for n in [0, 1] {
        for t in [1., 3.] {
            let area =
                (60. + 2. * t) * (40. + 2. * t) - (20. - 2. * t) * (4.0_f64 - 2. * t).max(0.);
            let volume =
                area * (10. + if n == 0 { 2. * t } else { t }) - (60. * 40. - 20. * 4.) * 10.;
            case(Slot, Outward, n, t, volume)?;
        }
        for t in [2f64.next_down(), 2., 2f64.next_up()] {
            failure(Slot, Outward, n, t)?;
        }
    }
    Ok(())
}
#[test]
fn measure_walls() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let mut rows = measurement::header();
    for (stock, direction, n, t) in [
        (Block, Outward, 1, 2.),
        (Block, Outward, 2, 2.),
        (Block, Inward, 0, 2.),
        (Block, Outward, 0, 2.),
        (Block, Inward, 0, 9.9),
        (Cylinder, Outward, 1, 1.),
        (Cylinder, Inward, 0, 1.),
        (Cylinder, Outward, 0, 1.),
        (Round, Outward, 0, 2.),
        (Angle, Outward, 0, 2.),
        (Slot, Outward, 0, 1.),
        (Slot, Outward, 0, 3.),
        (Slot, Outward, 1, 1.),
        (Slot, Outward, 1, 3.),
    ] {
        let dir = tempfile::tempdir()?;
        let mut k = OcctKernel::new()?;
        let mut m = blank(&dir.path().join("case.fcad"), &mut k, stock)?;
        add(&mut m, direction, n, t)?;
        let b = rebuild_cold(&m.document, &mut k, &OperationContext::default())?;
        let label = format!("{stock:?}-{}-{n}-{t}", direction.as_str());
        assert!(b.all_built(), "{label} {:?}", b.report());
        writeln!(rows, "{}", measurement::row(&label, &b, &mut k, id(20))?).expect("table");
        b.release_all(&mut k);
    }
    if let Some(dir) = std::env::var_os("FCAD_SWEEP_ARTIFACTS") {
        use std::io::Write;
        std::fs::File::create_new(Path::new(&dir).join("shell-offset.tsv"))?
            .write_all(rows.as_bytes())?;
    }
    Ok(())
}

use ferritecad_document::ExpressionSlot;
use ferritecad_kernel::{NamingOperation, SubShapeKind as Kind};
use ferritecad_topology::generative::{Name, generated};

fn names(b: &RebuildResult) -> BTreeSet<Name> {
    b.topology().features[&id(20)]
        .bindings
        .keys()
        .copied()
        .collect()
}

fn history(
    b: &RebuildResult,
    k: &mut OcctKernel,
    stock: Stock,
    direction: ShellDirection,
    open: bool,
) -> Result<()> {
    let old = &b.topology().features[&id(3)];
    let new = &b.topology().features[&id(20)];
    let ops = k.naming_history(b.shape(id(20)).expect("shell"))?;
    let mut kept = [0; 3];
    let mut made = [0; 3];
    let mut modified = 0;
    for (source, relation, output) in ops.relations {
        let NamingInput::SubShape(input) = source else {
            unreachable!("a shell uses sub-shapes")
        };
        let dest = output.expect("single lid has a rim");
        let index = [Kind::Face, Kind::Edge, Kind::Vertex]
            .iter()
            .position(|&x| x == input.kind())
            .expect("named kind");
        assert_eq!(dest.kind(), input.kind());
        let name = old.entities[&input];
        match relation {
            NamingRelation::Kept => {
                kept[index] += 1;
                assert_eq!(new.entities[&dest], name);
            }
            NamingRelation::Modified => {
                modified += 1;
                assert_eq!(dest.kind(), Kind::Face);
                assert_eq!(new.entities[&dest], name);
            }
            NamingRelation::Generated => {
                made[index] += 1;
                if dest.kind() == Kind::Face {
                    let offset = generated(id(20), NamingOperation::Shell, name, Kind::Face);
                    assert_eq!(new.resolve(offset)?, dest);
                }
            }
            _ => unreachable!("all source entities survive"),
        }
    }
    let n = usize::from(open);
    let expected = if matches!(stock, Block) {
        [6 - n, 12, 8]
    } else {
        [3 - n, 3, 2]
    };
    assert_eq!(kept, expected);
    assert_eq!(modified, n);
    assert_eq!(
        made,
        match (stock, direction) {
            (_, Outward) => expected,
            (Block, Inward) => [6 - n, 4 * n, 4 * n],
            (Cylinder, Inward) => [3 - n, 1 + n, 2],
            _ => unreachable!("history fixtures"),
        }
    );
    assert_eq!(
        new.topology.entities(Kind::Face).count(),
        kept[0] + made[0] + modified
    );
    Ok(())
}

#[test]
fn shell_history_keeps_the_original_surface_and_its_offset_names_across_edits() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let ctx = OperationContext::default();
    for stock in [Block, Cylinder] {
        let dir = tempfile::tempdir()?;
        let mut k = OcctKernel::new()?;
        let mut m = blank(&dir.path().join("box.fcad"), &mut k, stock)?;
        add(&mut m, Inward, 1, 1.)?;
        let mut previous = BTreeSet::new();
        // Intersections of successive face, edge and vertex name sets.
        // Original names survive. Boundaries with different generation
        // witnesses can change even where their incident faces survive.
        for (direction, open, block, cylinder) in [
            (Inward, true, [0, 0, 0], [0, 0, 0]),
            (Outward, true, [11, 16, 12], [5, 5, 2]),
            (Outward, false, [11, 20, 12], [5, 5, 3]),
            (Inward, false, [12, 12, 8], [6, 4, 2]),
            (Inward, true, [11, 20, 12], [5, 5, 3]),
        ] {
            m.document.write_changes(&[
                EditChange::SetShellDirection {
                    object: id(20),
                    direction,
                },
                EditChange::SetFaces {
                    object: id(20),
                    faces: if open { vec![m.top] } else { vec![] },
                },
            ])?;

            for t in [1., 1.5] {
                m.document.write_changes(&[EditChange::constant(
                    id(20),
                    ExpressionSlot::ShellThickness,
                    t,
                )?])?;
                let b = rebuild_cold(&m.document, &mut k, &ctx)?;
                let d = if direction == Inward { -t } else { t };
                let h = 20. + if open { d } else { 2. * d };
                let volume = if matches!(stock, Block) {
                    ((40. + 2. * d) * (30. + 2. * d) * h - 40. * 30. * 20.).abs()
                } else {
                    PI * ((10. + d).powi(2) * h - 10. * 10. * 20.).abs()
                };
                check(&mut k, &b, volume)?;
                history(&b, &mut k, stock, direction, open)?;
                let current = names(&b);
                if t == 1.5 {
                    assert_eq!(current, previous);
                } else {
                    let same = [Kind::Face, Kind::Edge, Kind::Vertex].map(|kind| {
                        current
                            .intersection(&previous)
                            .filter(|name| name.kind == kind)
                            .count()
                    });
                    assert_eq!(
                        same,
                        if matches!(stock, Block) {
                            block
                        } else {
                            cylinder
                        }
                    );
                }
                previous = current;
                b.release_all(&mut k);
            }
        }
    }
    Ok(())
}

#[test]
fn both_directions_restore_the_closed_void_and_names_from_the_cache() -> Result<()> {
    if !available() {
        return Ok(());
    }
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("wall.fcad");
    let mut k = OcctKernel::new()?;
    let mut m = blank(&path, &mut k, Block)?;
    add(&mut m, Inward, 0, 2.)?;
    let mut cache = CacheStore::open(
        dir.path().join("cache"),
        m.document.meta().document_id,
        k.identity().id(),
        k.identity().version(),
    )?;
    let ctx = OperationContext::default();
    for (direction, volume) in [
        (Inward, 40. * 30. * 20. - 36. * 26. * 16.),
        (Outward, 44. * 34. * 24. - 40. * 30. * 20.),
    ] {
        m.document.write_changes(&[EditChange::SetShellDirection {
            object: id(20),
            direction,
        }])?;
        let before = rebuild_cold(&m.document, &mut k, &ctx)?;
        check(&mut k, &before, volume)?;
        let expected = names(&before);
        before.release_all(&mut k);
        m.document.close()?;
        m.document = Document::open(&path)?;
        let mut fresh = OcctKernel::new()?;
        let cold = rebuild_cold(&m.document, &mut fresh, &ctx)?;
        check(&mut fresh, &cold, volume)?;
        assert_eq!(names(&cold), expected);
        cold.release_all(&mut fresh);
        for want in [CacheOutcome::Miss, CacheOutcome::Hit] {
            let (warm, events) = rebuild_cached(&m.document, &mut fresh, &mut cache, &ctx)?;
            assert!(
                events
                    .iter()
                    .any(|e| e.feature == id(20) && e.outcome == want),
                "{events:?}"
            );
            check(&mut fresh, &warm, volume)?;
            assert_eq!(names(&warm), expected);
            warm.release_all(&mut fresh);
        }
    }
    Ok(())
}
