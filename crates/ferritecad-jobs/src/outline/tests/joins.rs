// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_kernel::{ExtrudeExtent, ExtrudeRequest, GeometryKernel, Profile, SketchPlane};
use ferritecad_types::ObjectId;

fn profile(curves: Vec<SketchCurve>) -> Result<Profile> {
    ferritecad_eval::profile_from_sketch(
        &ferritecad_document::Sketch {
            plane: ObjectId::new(),
            curves,
            constraints: vec![],
        },
        ObjectId::new(),
        SketchPlane::world_xy(),
    )?
    .profile
}

#[test]
fn gap_is_in_placed_mm_even_for_inches() -> Result<()> {
    let o = dxf("0\nLINE\n10\n0\n20\n0\n11\n1\n21\n0\n0\nLINE\n10\n1.0002\n20\n0\n11\n1\n21\n2\n")?;
    let pose = Placement {
        scale: 2.,
        radians: 0.7,
        ..Default::default()
    };
    let place = |gap| o.place_with_join(pose, gap, &Default::default());
    let (_, r) = place(0.01)?;
    assert_eq!((r.joined_ends, r.open_ends.len()), (0, 4));
    let (_, r) = place(0.011)?;
    assert_eq!((r.joined_ends, r.open_ends.len()), (2, 2));
    assert!((r.largest_gap_mm - 0.01016).abs() < 1e-12);
    for value in [-1., f64::INFINITY, f64::NAN] {
        assert!(place(value).is_err());
    }
    Ok(())
}

#[test]
fn never_pair_the_ends_of_one_curve() -> Result<()> {
    let o = svg("<circle r='2'/><path d='M15 5A5 5 0 1 1 15 5.005 M20 1h.004'/>")?;
    let (edges, r) = o.place(Default::default(), &Default::default())?;
    assert_eq!(edges.len(), 3);
    assert_eq!(r.open_ends.len(), 4);
    assert_eq!(r.joined_ends, 0);
    assert!(r.notices.is_empty(), "{:?}", r.notices);
    assert!(matches!(edges[0].geometry, G::Circle { .. }));
    assert!(
        matches!(edges[1].geometry,G::Arc {start_angle,end_angle,..} if (end_angle-start_angle).abs()>6.)
    );
    // Each end of a short edge has its own neighbour, even when
    // both gaps are larger than the edge itself.
    let chain = svg("<path d='M0 0H10 M10.003 0h.002 M10.008 0H20'/>")?;
    let (edges, r) = chain.place(Default::default(), &Default::default())?;
    assert_eq!(edges.len(), 3);
    assert_eq!((r.joined_ends, r.open_ends.len()), (4, 2));
    Ok(())
}

#[test]
fn small_drawings_scale_the_default_and_ambiguous_gaps_stay_open() -> Result<()> {
    let o = svg("<path d='M0 0H1 M1.004 0H2'/>")?;
    assert_eq!(o.default_join_mm(1.), 0.002);
    assert_eq!(o.default_join_mm(3.), 0.006);
    let (_, r) = o.place(Default::default(), &Default::default())?;
    assert_eq!(r.open_ends.len(), 4);
    let o = svg("<path d='M-10 0H0 M0 .01V5 M0 -.01V-5'/>")?;
    let (_, r) = o.place_with_join(Default::default(), 0.012, &Default::default())?;
    assert_eq!((r.joined_ends, r.open_ends.len()), (0, 6));
    Ok(())
}

#[test]
fn branches_short_edges_and_chains_ignore_input_order() -> Result<()> {
    let paths = [
        "M0 0H10",
        "M0 0V10",
        "M0 0L-10 -10",
        "M10.006 0V10",
        "M10.016 0H20",
        "M30 0h.005",
    ];
    let mut reference = None;
    for offset in 0..6 {
        let mut order = paths;
        order.rotate_left(offset);
        for _ in 0..2 {
            order.reverse();
            let o = svg(&format!("<path d='{}'/>", order.join(" ")))?;
            let (edges, r) = o.place_with_join(Default::default(), 0.012, &Default::default())?;
            assert_eq!(edges.len(), 6);
            assert_eq!(r.notices["branches with more than two ends"], 1);
            assert_eq!((r.joined_ends, r.open_ends.len()), (2, 7));
            assert!((r.largest_gap_mm - 0.006).abs() < 1e-12);
            let mut geometries = edges
                .iter()
                .map(|c| format!("{:?}", c.geometry))
                .collect::<Vec<_>>();
            geometries.sort();
            let result = (geometries, r.open_ends);
            assert_eq!(&result, reference.get_or_insert_with(|| result.clone()));
        }
    }
    Ok(())
}

#[test]
fn arc_gap_preserves_major_sweep_through_zero_and_bounds_changes() -> Result<()> {
    for flip in ["", "transform='scale(-1 1)'"] {
        let o = svg(&format!(
            "<path {flip} d='M10 0A10 10 0 1 1 0 -10 M.006 -10A10 10 0 0 1 10.006 0'/>"
        ))?;
        let (edges, r) = o.place(Default::default(), &Default::default())?;
        assert_eq!((r.joined_ends, r.open_ends.len()), (4, 0));
        for (c, original) in edges.iter().zip(o.curves()) {
            let arc = |g: &G| match *g {
                G::Arc {
                    center,
                    radius,
                    start_angle,
                    end_angle,
                } => (center, radius, end_angle - start_angle),
                _ => unreachable!(),
            };
            let (a, r1, s) = arc(&c.geometry);
            let (b, r2, t) = arc(&original.geometry);
            assert!(s * t > 0. && (s - t).abs() < 0.002);
            assert!(len(sub(a, b)) <= r.largest_gap_mm && (r1 - r2).abs() <= r.largest_gap_mm);
        }
        assert_eq!(profile(edges)?.regions().len(), 1);
    }
    Ok(())
}

#[test]
fn separated_trims_keep_their_common_circle_and_tangent() -> Result<()> {
    let o = dxf(
        "0\nARC\n10\n0\n20\n0\n40\n1\n50\n0\n51\n179.99\n0\nARC\n10\n0\n20\n0\n40\n1\n50\n180\n51\n360\n",
    )?;
    let (edges, r) = o.place(Default::default(), &Default::default())?;
    assert_eq!((r.joined_ends, r.open_ends.len()), (2, 0));
    for (a, b) in edges.iter().zip(o.curves()) {
        let circle = |g: &G| match *g {
            G::Arc { center, radius, .. } => (center, radius),
            _ => unreachable!(),
        };
        assert_eq!(circle(&a.geometry), circle(&b.geometry));
    }
    assert_eq!(profile(edges)?.regions().len(), 1);
    Ok(())
}

#[test]
fn short_arcs_can_move_a_loose_end_but_never_break_a_joint() -> Result<()> {
    let arcs = "0\nARC\n10\n0\n20\n0\n40\n1\n50\n350\n51\n360\n0\nARC\n10\n0\n20\n0\n40\n1.0004\n50\n0\n51\n10\n";
    let (edges, r) = dxf(arcs)?.place_with_join(Default::default(), 0.02, &Default::default())?;
    assert_eq!((r.joined_ends, r.open_ends.len()), (2, 2));
    let g = |i| ferritecad_eval::segment_geometry(&edges[i]);
    let a = g(0)?.end()?;
    let b = g(1)?.start()?;
    near(p(a.x, a.y), p(b.x, b.y));
    for q in [g(0)?.start()?, g(1)?.end()?] {
        assert!(
            r.open_ends
                .iter()
                .any(|&v| len(sub(v, p(q.x, q.y))) < JOIN_MM)
        );
    }
    let fixed = format!(
        "{arcs}0\nLINE\n10\n{:.16}\n20\n{:.16}\n11\n2\n21\n-1\n",
        10_f64.to_radians().cos(),
        -10_f64.to_radians().sin()
    );
    let (_, r) = dxf(&fixed)?.place_with_join(Default::default(), 0.02, &Default::default())?;
    assert_eq!((r.joined_ends, r.open_ends.len()), (0, 4));
    assert_eq!(r.notices["unsafe joins left open"], 1);
    Ok(())
}

#[test]
fn two_tangent_arcs_meet_at_the_original_contact() -> Result<()> {
    let o = dxf(
        "0\nARC\n10\n0\n20\n0\n40\n1\n50\n270\n51\n359.98\n0\nARC\n10\n2\n20\n0\n40\n1\n50\n90\n51\n179.99\n",
    )?;
    let (edges, r) = o.place(Default::default(), &Default::default())?;
    assert_eq!((r.joined_ends, r.open_ends.len()), (2, 2));
    for (i, c) in edges.iter().enumerate() {
        let G::Arc { center, radius, .. } = c.geometry else {
            unreachable!()
        };
        near(center, p(50.8 * i as f64, 0.));
        assert_eq!(radius, 25.4);
        let q = ferritecad_eval::segment_geometry(c)?.end()?;
        near(p(q.x, q.y), p(25.4, 0.));
    }
    Ok(())
}

#[test]
fn tangent_contacts_and_exact_geometry_survive_unchanged() -> Result<()> {
    let o = svg(
        "<circle cx='5' cy='5' r='5'/><circle cx='15' cy='5' r='5'/><path d='M0 10H20 M0 20C0 30 20 30 20 20Z'/>",
    )?;
    let (edges, r) = o.place(Default::default(), &Default::default())?;
    assert_eq!(r.joined_ends, 0);
    assert_eq!(r.open_ends.len(), 2);
    assert_eq!(r.notices["self-intersections or overlaps (pairs)"], 3);
    assert_eq!(edges, o.curves());
    Ok(())
}

#[test]
fn grid_keeps_fifty_micron_webs() -> Result<()> {
    use std::fmt::Write;
    let mut drawing = String::from("<rect width='40' height='40'/>");
    for i in 0..10 {
        for j in 0..10 {
            let (x, y) = (2. + 3.05 * i as f64, 2. + 3.05 * j as f64);
            write!(drawing, "<path d='M{x} {y}h3v3h-3v-2.99'/>").expect("path");
        }
    }
    let (edges, r) = svg(&drawing)?.place(Default::default(), &Default::default())?;
    assert_eq!(r.joined_ends, 200);
    assert!(r.open_ends.is_empty());
    let profile = profile(edges)?;
    assert_eq!(profile.regions().len(), 1);
    assert_eq!(profile.regions()[0].inner.len(), 100);
    Ok(())
}

// A straight top, circular right cap, elliptical left cap and a bowed
// cubic bottom. Split all four before writing independent DXF entities.
#[test]
fn five_hundred_shuffled_rounded_outlines_preserve_regions_and_area() -> Result<()> {
    if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
        return Ok(());
    }
    let mut kernel = ferritecad_occt::OcctKernel::new()?;
    let mut state = 349350_u64;
    let mut random = || {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        (state >> 32) as f64 / 4294967296.
    };
    let mut worst = [0_f64; 5];
    for case in 0..500 {
        let n = 2 + case % 5;
        let w = 28. + random() * 32.;
        let r = 3. + random() * 4.;
        let ratio = 0.55 + random() * 0.35;
        let h = 0.5 + random() * 3.;
        let angle = random() * 360.;
        let turn = Map::rotate(angle.to_radians());
        let at = Map::offset(p(random() * 50., random() * 50.)).compose(turn);
        let point = |x, y| {
            let q = at.point(p(x, y));
            format!("10\n{:.n$}\n20\n{:.n$}\n", q.x, q.y)
        };
        let top = |a, b| {
            let q = at.point(p(b, r));
            format!("0\nLINE\n{}11\n{:.n$}\n21\n{:.n$}\n", point(a, r), q.x, q.y)
        };
        let arc = |a: f64, b: f64| {
            format!(
                "0\nARC\n{}40\n{r:.n$}\n50\n{a:.n$}\n51\n{b:.n$}\n",
                point(w, 0.)
            )
        };
        let axis = turn.point(p(0., r));
        let ellipse = |a: f64, b: f64| {
            format!(
                "0\nELLIPSE\n{}11\n{:.n$}\n21\n{:.n$}\n40\n{ratio:.n$}\n41\n{a:.n$}\n42\n{b:.n$}\n",
                point(0., 0.),
                axis.x,
                axis.y
            )
        };
        let cubic = |x: [f64; 4], y: [f64; 4]| {
            let mut s = String::from("0\nSPLINE\n71\n3\n");
            for i in 0..4 {
                s.push_str(&point(x[i], -r - y[i]));
            }
            s
        };
        let split = w * (0.2 + random() * 0.6);
        let t = PI * (0.2 + random() * 0.6);
        let mut pieces = [
            top(w, split),
            top(split, 0.),
            arc(angle - 90., angle),
            arc(angle, angle + 90.),
            ellipse(0., t),
            ellipse(t, PI),
            cubic(
                [0., w / 6., w / 3., w / 2.],
                [0., h / 2., 0.75 * h, 0.75 * h],
            ),
            cubic(
                [w / 2., w * 2. / 3., w * 5. / 6., w],
                [0.75 * h, 0.75 * h, h / 2., 0.],
            ),
        ];
        for i in (1..pieces.len()).rev() {
            pieces.swap(i, (random() * (i + 1) as f64) as usize);
        }
        let text = format!(
            "0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n4\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{}0\nENDSEC\n0\nEOF\n",
            pieces.concat()
        );
        let o = Outline::parse("dxf", text.as_bytes(), None, &Default::default())?;
        let (edges, report) = o.place(Default::default(), &Default::default())?;
        assert_eq!(edges.len(), 8, "case {case}: {report:?}");
        assert!(report.open_ends.is_empty(), "case {case}: {report:?}");
        assert!(report.notices.is_empty(), "case {case}: {report:?}");
        let boundary =
            profile(edges).map_err(|e| CadError::input(format!("case {case}: {e}, {text}")))?;
        assert_eq!(boundary.regions().len(), 1);
        assert!(boundary.regions()[0].inner.is_empty());
        let solid = kernel
            .extrude(
                &ExtrudeRequest::new(boundary, ExtrudeExtent::blind(1.)?, false),
                &Default::default(),
            )?
            .shape;
        let measured = kernel.shape_stats(solid)?.1;
        kernel.release(solid);
        // Integral of the extra depth 3h*t*(1-t) over the width is w*h/2.
        let exact = w * (2. * r + h / 2.) + PI * r * r * (1. + ratio) / 2.;
        let error = (measured / exact - 1.).abs();
        worst[n - 2] = worst[n - 2].max(error);
        assert!(
            error < 0.5 * 10_f64.powi(-(n as i32)),
            "case {case}: {measured} vs {exact}"
        );
    }
    eprintln!("Maximum relative area error (2 to 6 digits): {worst:?}");
    Ok(())
}
