// SPDX-License-Identifier: MIT
use super::*;
use std::f64::consts::{FRAC_PI_2, PI};

fn svg(body: &str) -> Result<Outline> {
    Outline::parse(
        "svg",
        format!(r#"<svg width="100mm" height="100mm" viewBox="0 0 100 100">{body}</svg>"#)
            .as_bytes(),
        None,
        &Default::default(),
    )
}
fn dxf(data: &str) -> Result<Outline> {
    Outline::parse("DXF",format!("0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n{data}0\nENDSEC\n0\nEOF\n").as_bytes(),None,&Default::default())
}
fn near(a: P, b: P) {
    assert!(len(sub(a, b)) < 1e-9, "{a:?} vs {b:?}");
}

#[test]
fn svg_y_and_exact_cubic_poles_survive_close_and_placement() -> Result<()> {
    let o = svg("<path d='M1,2c0 3 6 3 6 0z'/>")?;
    let G::Bezier { poles } = o.curves[0].geometry else {
        unreachable!()
    };
    near(poles[1], p(1., -5.));
    near(o.bounds[0], p(1., -4.25));
    let pose = Placement {
        anchor: p(1., -2.),
        at: p(3., 4.),
        scale: 2.,
        radians: FRAC_PI_2,
    };
    let (placed, report) = o.place(pose, &Default::default())?;
    assert_eq!(placed[0].id, o.curves[0].id);
    assert!(report.notices.is_empty());
    let G::Bezier { poles } = placed[0].geometry else {
        unreachable!()
    };
    near(poles[0], p(3., 4.));
    near(poles[2], p(9., 16.));
    let sketch = ferritecad_document::Sketch {
        plane: ferritecad_types::ObjectId::new(),
        curves: placed,
        constraints: vec![],
    };
    let eval = ferritecad_eval::profile_from_sketch(
        &sketch,
        ferritecad_types::ObjectId::new(),
        ferritecad_kernel::SketchPlane::new(
            ferritecad_types::Point3::ORIGIN,
            ferritecad_types::Vec3::X,
            ferritecad_types::Vec3::Z,
        )?,
    )?;
    assert_eq!(eval.profile?.regions().len(), 1);
    Ok(())
}

#[test]
fn all_arc_flags_follow_the_selected_quadrants_through_reflections() -> Result<()> {
    // (4,0) to (0,2): possible centres are (0,0) and (4,2).
    for (large, sweep, c, t, quarters) in [
        (0, 1, P::ORIGIN, 0., 1.),
        (1, 0, P::ORIGIN, 0., -3.),
        (0, 0, p(4., 2.), -FRAC_PI_2, -1.),
        (1, 1, p(4., 2.), -FRAC_PI_2, 3.),
    ] {
        let o = svg(&format!(
            "<g transform='translate(9,8) scale(-2,3)'><g transform='rotate(30)'><path d='M4 0A4 2 0 {large}{sweep}0 2'/></g></g>"
        ))?;
        let e = o.curves[0].geometry.ellipse().expect("ellipse");
        let [a, b] = e.span();
        for i in 0..=16 {
            let f = i as f64 / 16.;
            let q = e.point(a + f * (b - a));
            let u = t + f * quarters * FRAC_PI_2;
            let x = c.x + 4. * u.cos();
            let y = c.y + 2. * u.sin();
            near(
                p(q.x, q.y),
                p(9. - 3f64.sqrt() * x + y, -8. - 1.5 * (x + 3f64.sqrt() * y)),
            );
        }
    }
    Ok(())
}

#[test]
fn dxf_inches_and_short_bulge() -> Result<()> {
    let o = dxf("0\nLWPOLYLINE\n90\n2\n10\n1\n20\n0\n42\n0.41421356237309503\n10\n0\n20\n1\n")?;
    let G::Arc {
        radius,
        start_angle,
        end_angle,
        ..
    } = o.curves[0].geometry
    else {
        unreachable!()
    };
    assert!((radius - 25.4).abs() < 1e-10);
    assert!((end_angle - start_angle - FRAC_PI_2).abs() < 1e-10);
    Ok(())
}

#[test]
fn dxf_blocks_base_layer_rotation_and_scale() -> Result<()> {
    let data = "0\nSECTION\n2\nBLOCKS\n0\nBLOCK\n2\nA\n10\n2\n20\n1\n0\nLINE\n8\n0\n10\n2\n20\n1\n11\n5\n21\n1\n0\nENDBLK\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nINSERT\n8\ncut\n2\nA\n10\n7\n20\n8\n41\n2\n50\n90\n0\nENDSEC\n";
    let o = Outline::parse("dxf", data.as_bytes(), Some("cut"), &Default::default())?;
    let G::Line { start, end } = o.curves[0].geometry else {
        unreachable!()
    };
    near(start, p(7., 8.));
    near(end, p(7., 14.));
    assert_eq!(o.report.layers["cut"], 1);
    assert_eq!(o.report.notices.len(), 1);
    Ok(())
}

#[test]
fn polynomial_spline_is_split_at_internal_knots() -> Result<()> {
    let o = dxf(
        "0\nSPLINE\n71\n2\n40\n0\n40\n0\n40\n0\n40\n1\n40\n2\n40\n2\n40\n2\n10\n0\n20\n0\n10\n1\n20\n2\n10\n3\n20\n2\n10\n4\n20\n0\n",
    )?;
    assert_eq!(o.curves.len(), 2);
    let G::Bezier { poles } = o.curves[0].geometry else {
        unreachable!()
    };
    near(poles[3], p(50.8, 50.8));
    near(poles[1], p(25.4 * 2. / 3., 25.4 * 4. / 3.));
    Ok(())
}

#[test]
fn weld_warn_and_skip_without_expanding_entities() -> Result<()> {
    let o = svg(
        "<image href='file:///missing'/><text>word</text><style/><path style='fill:red' d='M0 0L4 4 4 4 0 0M4.00000005 4H0L4 0'/>",
    )?;
    let (edges, report) = o.place(Default::default(), &Default::default())?;
    assert_eq!(edges.len(), 3);
    assert_eq!(report.notices["duplicate lines skipped"], 1);
    assert_eq!(report.notices["zero-length lines skipped"], 1);
    assert_eq!(report.notices["self-intersections or overlaps (pairs)"], 1);
    assert_eq!(report.notices["skipped text"], 1);
    assert_eq!(report.notices["skipped image"], 1);
    assert_eq!(report.notices["styles ignored"], 1);
    assert!(svg("<!DOCTYPE svg><circle r='5'/>").is_err());
    assert!(svg(&"<g>".repeat(65)).is_err());
    Ok(())
}

#[test]
fn all_path_commands_and_nonuniform_viewbox() -> Result<()> {
    let o=Outline::parse("svg",br#"<svg width="1in" height="50.8mm" viewBox="1 1 10 10" preserveAspectRatio="none"><path d="m1 1 1 0h1v1l1 1Q4 4 5 5t2 1C6 6 7 7 8 8s1 1 2 0a2 2 0 0 1 1 1z"/></svg>"#,None,&Default::default())?;
    assert_eq!(o.curves.len(), 10);
    let G::Line { start, end } = o.curves[2].geometry else {
        unreachable!()
    };
    near(start, p(5.08, 0.));
    near(end, p(5.08, -5.08));
    Ok(())
}

#[test]
fn malformed_inputs_are_bounded_and_cancellable() {
    let token = CancelToken::new();
    for i in 0..1000 {
        let (ext, base) = if i % 2 == 0 {
            ("svg", "<svg><path d='M1 0 A1 1 0 1 0 0 1z'/></svg>")
        } else {
            (
                "dxf",
                "0\nSECTION\n2\nENTITIES\n0\nCIRCLE\n10\n3\n20\n1\n40\n2\n0\nENDSEC\n",
            )
        };
        let mut bytes = base.as_bytes().to_vec();
        let k = (i * 17 + 3) % bytes.len();
        bytes.splice(k..k + 1, format!("!{i}\0").bytes());
        if let Ok(o) = Outline::parse(ext, &bytes, None, &token) {
            let _ = o.place(Default::default(), &token);
        }
    }
    assert!(Outline::parse("svg", &vec![b' '; MAX_BYTES + 1], None, &token).is_err());
    token.cancel();
    assert!(matches!(
        Outline::parse("svg", b"", None, &token),
        Err(CadError::Cancelled)
    ));
}

#[test]
fn circular_dxf_arc_crosses_zero() -> Result<()> {
    let o = dxf("0\nARC\n10\n0\n20\n0\n40\n2\n50\n350\n51\n10\n")?;
    let G::Arc {
        start_angle,
        end_angle,
        ..
    } = o.curves[0].geometry
    else {
        unreachable!()
    };
    assert!((end_angle - start_angle - PI / 9.).abs() < 1e-10);
    Ok(())
}

mod joins;

#[test]
fn outline_review_and_cleanup_preserve_unique_lengths_and_true_branches() -> Result<()> {
    let o = svg(r#"<path d="M0 5H12 M12 5H0 M3 5H9 M18 5H8 M12 5V8 M16 6H20"/>"#)?;
    let placed =
        |policy| o.place_reviewed(Default::default(), JOIN_MM, policy, &Default::default());
    let (before, review) = placed(LinePolicy::Review)?;
    assert_eq!(before.len(), 5);
    assert_eq!(review.notices["duplicate lines skipped"], 1);
    assert_eq!(review.repeated, [0, 1, 2].into_iter().collect());
    assert!(review.branches.is_empty());
    let (after, cleaned) = placed(LinePolicy::RemoveOverlaps)?;
    assert!(cleaned.repeated.is_empty());
    assert_eq!(after.len(), 4);
    assert_eq!(after[0], before[0]);
    assert_eq!(after[1].id, before[2].id);
    assert_eq!(after[2..], before[3..]);
    let G::Line { start, end } = after[1].geometry else {
        unreachable!()
    };
    assert_eq!((start.x, end.x), (18., 12.));
    assert_eq!(cleaned.branches, [vec![0, 1, 2]]);
    assert_eq!(placed(LinePolicy::Review)?.0, before);
    Ok(())
}

#[test]
fn outline_cleanup_never_uses_the_gap_setting_to_erase_nearby_lines() -> Result<()> {
    let o = svg(r#"<path d="M0 5H12 M3 5.001H10 M7 2V12"/>"#)?;
    let (curves, report) = o.place_reviewed(
        Default::default(),
        0.02,
        LinePolicy::RemoveOverlaps,
        &Default::default(),
    )?;
    assert_eq!(curves.len(), 3);
    assert!(report.repeated.is_empty());
    Ok(())
}
