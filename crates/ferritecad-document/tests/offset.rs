// SPDX-License-Identifier: MIT
#![allow(clippy::panic)]
#[path = "../../ferritecad-fixtures/tests/support/curve_edits.rs"]
mod support;
use ferritecad_document::{OffsetChain, OffsetSide::*, SketchCurve, SketchGeometry as G};
use std::f64::consts::{FRAC_PI_2, PI};
use support::*;

const EPS: f64 = 1e-7;
fn chain(curves: &[SketchCurve]) -> OffsetChain {
    OffsetChain::connected(curves, curves[0].id, EPS).expect("one chain")
}

#[test]
fn unordered_rectangle_uses_the_inside_even_if_the_pick_is_backwards() {
    for v in variants(&rectangle()) {
        let c = chain(&v);
        assert_eq!(c.side_at(point(5., 4.)), Some(Inward));
        assert_eq!(c.side_at(point(15., 4.)), Some(Outward));
        for (side, d) in [(Inward, 2.), (Outward, -2.)] {
            let copy = c.preview(2., side).expect("four mitres");
            assert_eq!(copy.len(), 4);
            for (i, g) in copy.iter().enumerate() {
                let G::Line { start, end } = g else {
                    panic!("line")
                };
                assert!([d, 10. - d].contains(&start.x) && [d, 8. - d].contains(&start.y));
                let G::Line { start: next, .. } = copy[(i + 1) % 4] else {
                    panic!("line")
                };
                assert_eq!(*end, next);
            }
        }
        for d in [0., -1., 4., 5., f64::INFINITY, f64::NAN] {
            assert!(c.preview(d, Inward).is_err());
        }
    }
}

#[test]
fn an_open_corner_follows_the_picked_line_and_excludes_guides() {
    let mut v = vec![
        line([10., 0.], [10., 8.]),
        line([10., 0.], [0., 0.]),
        line([10., 0.], [10., -1.]),
    ];
    v[2].construction = true;
    let c = chain(&v);
    assert_eq!(c.side_at(point(5., 1.)), Some(Left));
    assert_eq!(c.side_at(point(11., 4.)), Some(Right));
    assert_eq!(
        c.preview(2., Left).expect("inside"),
        vec![
            line([0., 2.], [8., 2.]).geometry,
            line([8., 2.], [8., 8.]).geometry
        ]
    );
    assert_eq!(
        c.preview(2., Right).expect("outside"),
        vec![
            line([0., -2.], [12., -2.]).geometry,
            line([12., -2.], [12., 8.]).geometry
        ]
    );
    v[2].construction = false;
    assert!(OffsetChain::connected(&v, v[0].id, EPS).is_err());
}

#[test]
fn a_slot_keeps_its_tangent_joins_in_both_directions() {
    let v = vec![
        curve(G::Arc {
            center: point(40., 0.),
            radius: 10.,
            start_angle: -FRAC_PI_2,
            end_angle: FRAC_PI_2,
        }),
        line([40., 10.], [0., 10.]),
        curve(G::Arc {
            center: point(0., 0.),
            radius: 10.,
            start_angle: FRAC_PI_2,
            end_angle: 3. * FRAC_PI_2,
        }),
        line([0., -10.], [40., -10.]),
    ];
    for v in variants(&v) {
        let c = chain(&v);
        assert_eq!(c.side_at(point(48., 0.)), Some(Inward));
        let copy = c.preview(3., Inward).expect("slot");
        for g in copy {
            match g {
                G::Arc {
                    radius,
                    start_angle,
                    end_angle,
                    ..
                } => {
                    assert_eq!(radius, 7.);
                    assert!(((end_angle - start_angle).abs() - PI).abs() < EPS);
                }
                G::Line { start, end } => {
                    assert!((start.y.abs() - 7.).abs() < EPS && start.y == end.y);
                    assert!(((end.x - start.x).abs() - 40.).abs() < EPS);
                }
                _ => panic!("unexpected piece"),
            }
        }
    }
}

#[test]
fn two_arcs_can_share_both_ends() {
    let v = [0., PI].map(|start_angle| {
        curve(G::Arc {
            center: point(0., 0.),
            radius: 10.,
            start_angle,
            end_angle: start_angle + PI,
        })
    });
    assert_eq!(chain(&v).preview(2., Inward).expect("ring").len(), 2);
}

#[test]
fn an_offset_must_meet_at_corners_and_nowhere_else() {
    let corner = chain(&[
        line([-5., 0.], [0., 0.]),
        curve(G::Arc {
            center: point(2., 0.),
            radius: 2.,
            start_angle: PI,
            end_angle: 1.5 * PI,
        }),
    ]);
    let copy = corner.preview(0.5, Right).expect("meet below");
    let G::Line { end, .. } = copy[0] else {
        panic!("line")
    };
    assert!((end.x - (2. - 6f64.sqrt())).abs() < EPS && end.y == -0.5);
    assert!(
        corner
            .preview(1.5, Left)
            .expect_err("gap")
            .to_string()
            .contains("corner")
    );
    let spiral = chain(&[
        line([0., 0.], [12., 0.]),
        line([12., 0.], [12., 12.]),
        line([12., 12.], [4., 12.]),
        line([4., 12.], [4., 1.]),
    ]);
    assert!(spiral.preview(0.5, Left).is_ok());
    for d in [1., 2.] {
        assert!(
            spiral
                .preview(d, Left)
                .expect_err("overlap")
                .to_string()
                .contains("intersect")
        );
    }
}

#[test]
fn a_circle_stays_whole_and_concentric() {
    let center = point(2., 3.);
    let c = chain(&[curve(G::Circle {
        center,
        radius: 10.,
    })]);
    for (side, radius) in [(Inward, 6.), (Outward, 14.)] {
        assert_eq!(
            c.preview(4., side).expect("circle"),
            vec![G::Circle { center, radius }]
        );
    }
    assert!(c.preview(10., Inward).is_err());
}
