// SPDX-License-Identifier: MIT
//! Twenty point drawings. The accent marks the input, moving part or cut.
use egui::{Color32, Painter, Pos2, Stroke, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Icon {
    New,
    Open,
    Save,
    SaveAs,
    Undo,
    Redo,
    Step,
    Fbx,
    Stl,
    Sketch,
    Edit,
    Plane,
    Extrude,
    Revolve,
    Hole,
    Sweep,
    Loft,
    Helix,
    Block,
    Cylinder,
    Sphere,
    Cone,
    Torus,
    Fillet,
    Chamfer,
    Shell,
    Draft,
    Cut,
    Pattern,
    Mirror,
    Combine,
    Move,
    Copy,
    Split,
    Parameters,
    Measure,
    Section,
    Mass,
    Size,
    Frame,
    Fit,
    Iso,
    Front,
    Back,
    Left,
    Right,
    Top,
    Bottom,
    Projection,
    Hide,
    Isolate,
    Show,
    Restore,
    Select,
    Project,
    Line,
    Circle,
    Point,
    Rectangle,
    Slot,
    Polygon,
    Arc,
    CenterArc,
    Spline,
    Trim,
    Extend,
    Offset,
    Coincident,
    Horizontal,
    Vertical,
    Parallel,
    Perpendicular,
    Equal,
    Collinear,
    Fix,
    Tangent,
    Symmetric,
    Midpoint,
    PointOnCurve,
    Distance,
    Radius,
    Diameter,
    Angle,
    Delete,
    Insert,
    Construction,
    Icons,
    Look,
    Finish,
    Cancel,
    Stop,
}

impl Icon {
    pub fn paint(self, painter: &Painter, center: Pos2, side: f32, ink: Color32, accent: Color32) {
        use Icon::*;
        let scale = side / 20.;
        let at = |x: u8, y: u8| center + vec2(f32::from(x) - 10., f32::from(y) - 10.) * scale;
        let pen = |color| Stroke::new(1.45 * scale, color);
        let path = |color, points: &[(u8, u8)]| {
            painter.line(points.iter().map(|&(x, y)| at(x, y)).collect(), pen(color));
        };
        let line = |points: &[(u8, u8)]| path(ink, points);
        let mark = |points: &[(u8, u8)]| path(accent, points);
        let ring = |x, y, r: f32| {
            painter.circle_stroke(at(x, y), r * scale, pen(accent));
        };
        let cube = || {
            line(&[
                (2, 6),
                (10, 2),
                (18, 6),
                (18, 14),
                (10, 18),
                (2, 14),
                (2, 6),
                (10, 10),
                (18, 6),
            ]);
            line(&[(10, 10), (10, 18)]);
        };
        let eye = || {
            line(&[
                (1, 10),
                (5, 6),
                (10, 5),
                (15, 6),
                (19, 10),
                (15, 14),
                (10, 15),
                (5, 14),
                (1, 10),
            ]);
            ring(10, 10, 2.5);
        };
        let arrow = |right| {
            let x = |n| if right { 20 - n } else { n };
            line(&[
                (x(3), 7),
                (x(12), 7),
                (x(16), 9),
                (x(17), 12),
                (x(16), 15),
                (x(13), 17),
            ]);
            mark(&[(x(7), 3), (x(3), 7), (x(7), 11)]);
        };
        let oval = |y, r, h, color| {
            painter.add(egui::epaint::EllipseShape::stroke(
                at(10, y),
                vec2(r, h) * scale,
                pen(color),
            ));
        };
        match self {
            Block => {
                cube();
                mark(&[(2, 6), (10, 2), (18, 6), (10, 10), (2, 6)]);
            }
            Cylinder => {
                oval(5, 7., 3., accent);
                line(&[
                    (3, 5),
                    (3, 15),
                    (5, 17),
                    (10, 18),
                    (15, 17),
                    (17, 15),
                    (17, 5),
                ]);
            }
            Sphere => {
                painter.circle_stroke(center, 8. * scale, pen(ink));
                oval(10, 8., 3., accent);
            }
            Cone => {
                line(&[(3, 15), (10, 2), (17, 15)]);
                oval(15, 7., 3., accent);
            }
            Torus => {
                oval(10, 9., 6., ink);
                oval(10, 4., 2., accent);
            }
            New => {
                line(&[
                    (12, 2),
                    (4, 2),
                    (4, 18),
                    (16, 18),
                    (16, 6),
                    (12, 2),
                    (12, 6),
                    (16, 6),
                ]);
                mark(&[(7, 11), (13, 11)]);
                mark(&[(10, 8), (10, 14)]);
            }
            Open => {
                line(&[(2, 16), (2, 4), (8, 4), (10, 6), (16, 6), (16, 9)]);
                mark(&[(2, 16), (5, 9), (19, 9), (16, 16), (2, 16)]);
            }
            Save | SaveAs => {
                line(&[(3, 18), (3, 2), (14, 2), (17, 5), (17, 12)]);
                line(&[(7, 2), (7, 7), (13, 7), (13, 2)]);
                if self == Save {
                    mark(&[(3, 18), (17, 18), (17, 12)]);
                    line(&[(7, 18), (7, 11), (13, 11), (13, 18)]);
                } else {
                    mark(&[(8, 15), (18, 15)]);
                    mark(&[(13, 10), (13, 19)]);
                }
            }
            Undo | Redo => arrow(self == Redo),
            Step | Fbx | Stl => {
                line(&[(3, 6), (3, 18), (17, 18), (17, 12)]);
                mark(&[(10, 9), (17, 2)]);
                mark(&[(11, 2), (17, 2), (17, 8)]);
                match self {
                    Step => line(&[(5, 14), (5, 11), (8, 11), (8, 8)]),
                    Fbx => line(&[(5, 8), (5, 14), (11, 14)]),
                    _ => line(&[(5, 15), (8, 10), (11, 15), (5, 15)]),
                }
            }
            Sketch | Edit => {
                if self == Sketch {
                    line(&[(9, 3), (2, 3), (2, 18), (17, 18), (17, 12)]);
                } else {
                    ring(6, 7, 4.);
                    line(&[(2, 16), (9, 16)]);
                }
                mark(&[(7, 13), (8, 9), (15, 2), (18, 5), (11, 12), (7, 13)]);
                line(&[(13, 4), (16, 7)]);
            }
            Plane => {
                line(&[(2, 16), (6, 7), (18, 7), (14, 16), (2, 16)]);
                mark(&[(10, 13), (10, 2)]);
                mark(&[(7, 5), (10, 2), (13, 5)]);
            }
            Extrude => {
                line(&[
                    (2, 9),
                    (10, 13),
                    (18, 9),
                    (18, 14),
                    (10, 18),
                    (2, 14),
                    (2, 9),
                    (6, 7),
                ]);
                line(&[(10, 13), (10, 18)]);
                line(&[(14, 7), (18, 9)]);
                mark(&[(10, 10), (10, 1)]);
                mark(&[(7, 4), (10, 1), (13, 4)]);
            }
            Revolve => {
                line(&[(9, 1), (9, 19)]);
                line(&[(10, 4), (15, 6), (15, 13), (10, 15)]);
                mark(&[(5, 7), (2, 9), (2, 12), (6, 14), (13, 14), (18, 11)]);
                mark(&[(14, 10), (18, 11), (17, 15)]);
            }
            Hole => {
                line(&[(2, 4), (18, 4), (18, 13), (15, 16), (2, 16), (2, 4)]);
                ring(10, 9, 3.);
                line(&[(3, 13), (6, 13)]);
                line(&[(14, 13), (18, 13)]);
            }
            Sweep => {
                line(&[(2, 17), (2, 11), (4, 6), (8, 3), (16, 3)]);
                line(&[(8, 17), (8, 12), (11, 9), (16, 9)]);
                ring(5, 16, 3.);
                mark(&[(16, 3), (18, 6), (16, 9)]);
            }
            Loft => {
                line(&[(6, 4), (2, 16), (18, 16), (14, 4)]);
                mark(&[(6, 4), (10, 2), (14, 4), (10, 6), (6, 4)]);
                line(&[(2, 16), (10, 12), (18, 16)]);
            }
            Helix => {
                mark(&[
                    (4, 18),
                    (15, 14),
                    (17, 12),
                    (14, 10),
                    (6, 10),
                    (3, 8),
                    (5, 6),
                    (16, 2),
                ]);
                line(&[
                    (4, 2),
                    (15, 6),
                    (17, 8),
                    (15, 10),
                    (5, 10),
                    (3, 12),
                    (5, 14),
                    (16, 18),
                ]);
            }
            Fillet | Chamfer => {
                line(&[(3, 10), (3, 17), (17, 17), (17, 3), (10, 3)]);
                if self == Fillet {
                    mark(&[(3, 10), (4, 7), (7, 4), (10, 3)]);
                } else {
                    mark(&[(3, 10), (10, 3)]);
                }
            }
            Shell => {
                cube();
                mark(&[(6, 6), (10, 4), (14, 6), (10, 8), (6, 6)]);
            }
            Draft => {
                line(&[(2, 17), (6, 4), (14, 4), (18, 17), (2, 17)]);
                mark(&[(10, 14), (10, 2)]);
                mark(&[(7, 5), (10, 2), (13, 5)]);
            }
            Cut => {
                line(&[
                    (3, 4),
                    (7, 4),
                    (7, 10),
                    (13, 10),
                    (13, 4),
                    (17, 4),
                    (17, 17),
                    (3, 17),
                    (3, 4),
                ]);
                mark(&[(10, 1), (10, 7)]);
            }
            Pattern => {
                for (x, y) in [(2, 2), (12, 2), (2, 12), (12, 12)] {
                    path(
                        if x + y == 4 { accent } else { ink },
                        &[(x, y), (x + 6, y), (x + 6, y + 6), (x, y + 6), (x, y)],
                    );
                }
            }
            Mirror => {
                line(&[(7, 4), (2, 16), (7, 16), (7, 4)]);
                mark(&[(13, 4), (18, 16), (13, 16), (13, 4)]);
                line(&[(10, 1), (10, 19)]);
            }
            Combine => {
                line(&[(7, 13), (2, 13), (2, 2), (13, 2), (13, 7)]);
                mark(&[(7, 7), (18, 7), (18, 18), (7, 18), (7, 7)]);
            }
            Move => {
                line(&[(1, 10), (19, 10)]);
                mark(&[(10, 1), (10, 19)]);
                line(&[(4, 7), (1, 10), (4, 13)]);
                line(&[(16, 7), (19, 10), (16, 13)]);
                mark(&[(7, 4), (10, 1), (13, 4)]);
                mark(&[(7, 16), (10, 19), (13, 16)]);
            }
            Copy => {
                line(&[(6, 14), (2, 14), (2, 2), (14, 2), (14, 6)]);
                mark(&[(6, 6), (18, 6), (18, 18), (6, 18), (6, 6)]);
            }
            Split => {
                line(&[(9, 4), (2, 4), (2, 16), (6, 16)]);
                line(&[(14, 4), (18, 4), (18, 16), (11, 16)]);
                mark(&[(12, 1), (8, 19)]);
            }
            Parameters => {
                for (x, y) in [(6, 4), (14, 10), (9, 16)] {
                    line(&[(2, y), (x - 2, y)]);
                    line(&[(x + 2, y), (18, y)]);
                    ring(x, y, 2.);
                }
            }
            Measure => {
                line(&[(2, 14), (14, 2), (18, 6), (6, 18), (2, 14)]);
                for n in [5, 8, 11] {
                    mark(&[(n, 16 - n), (n + 2, 18 - n)]);
                }
            }
            Section => {
                cube();
                mark(&[(1, 12), (10, 7), (19, 12), (10, 16), (1, 12)]);
            }
            Mass => {
                ring(10, 5, 3.);
                line(&[(2, 17), (5, 8), (15, 8), (18, 17), (2, 17)]);
            }
            Size => {
                line(&[(2, 5), (2, 16), (18, 16), (18, 5)]);
                mark(&[(2, 7), (18, 7)]);
                mark(&[(6, 4), (2, 7), (6, 10)]);
                mark(&[(14, 4), (18, 7), (14, 10)]);
            }
            Frame | Fit => {
                line(&[(2, 7), (2, 2), (7, 2)]);
                line(&[(13, 2), (18, 2), (18, 7)]);
                line(&[(2, 13), (2, 18), (7, 18)]);
                line(&[(13, 18), (18, 18), (18, 13)]);
                if self == Frame {
                    ring(10, 10, 4.);
                } else {
                    mark(&[(6, 6), (14, 6), (14, 14), (6, 14), (6, 6)]);
                }
            }
            Iso => {
                cube();
                mark(&[(2, 6), (10, 10), (18, 6)]);
            }
            Front | Back | Left | Right | Top | Bottom => {
                line(&[
                    (2, 6),
                    (14, 6),
                    (14, 18),
                    (2, 18),
                    (2, 6),
                    (6, 2),
                    (18, 2),
                    (18, 14),
                    (14, 18),
                ]);
                line(&[(14, 6), (18, 2)]);
                match self {
                    Front => mark(&[(4, 8), (12, 8), (12, 16), (4, 16), (4, 8)]),
                    Back => mark(&[(6, 2), (6, 14), (18, 14)]),
                    Left => mark(&[(2, 18), (2, 6), (6, 2), (6, 14), (2, 18)]),
                    Right => mark(&[(14, 18), (14, 6), (18, 2), (18, 14), (14, 18)]),
                    Top => mark(&[(2, 6), (6, 2), (18, 2), (14, 6), (2, 6)]),
                    _ => mark(&[(2, 18), (6, 14), (18, 14), (14, 18), (2, 18)]),
                }
            }
            Projection => {
                line(&[(3, 3), (3, 17), (17, 13), (17, 7), (3, 3)]);
                mark(&[(10, 2), (10, 18)]);
            }
            Hide => {
                eye();
                mark(&[(3, 2), (17, 18)]);
            }
            Isolate => {
                ring(10, 10, 5.);
                line(&[(1, 10), (3, 10)]);
                line(&[(17, 10), (19, 10)]);
                line(&[(10, 1), (10, 3)]);
                line(&[(10, 17), (10, 19)]);
            }
            Show => eye(),
            Select => {
                line(&[
                    (3, 2),
                    (17, 10),
                    (11, 11),
                    (15, 17),
                    (12, 18),
                    (8, 12),
                    (4, 16),
                    (3, 2),
                ]);
            }
            Project => {
                line(&[(2, 16), (6, 10), (18, 10), (14, 16), (2, 16)]);
                mark(&[(10, 2), (10, 13)]);
                mark(&[(7, 10), (10, 13), (13, 10)]);
            }
            Line => {
                line(&[(5, 15), (15, 5)]);
                ring(4, 16, 2.);
                ring(16, 4, 2.);
            }
            Circle => {
                ring(10, 10, 8.);
                line(&[(9, 10), (11, 10)]);
            }
            Point => {
                ring(10, 10, 2.);
                line(&[(2, 10), (6, 10)]);
                line(&[(14, 10), (18, 10)]);
                line(&[(10, 2), (10, 6)]);
                line(&[(10, 14), (10, 18)]);
            }
            Rectangle => {
                line(&[(3, 5), (17, 5), (17, 15), (3, 15), (3, 5)]);
                ring(3, 5, 1.5);
                ring(17, 15, 1.5);
            }
            Slot => {
                line(&[
                    (6, 5),
                    (14, 5),
                    (17, 7),
                    (18, 10),
                    (17, 13),
                    (14, 15),
                    (6, 15),
                    (3, 13),
                    (2, 10),
                    (3, 7),
                    (6, 5),
                ]);
                mark(&[(6, 10), (14, 10)]);
            }
            Polygon => {
                line(&[
                    (2, 10),
                    (6, 3),
                    (14, 3),
                    (18, 10),
                    (14, 17),
                    (6, 17),
                    (2, 10),
                ]);
                mark(&[(10, 10), (14, 3)]);
            }
            Arc | CenterArc => {
                line(&[(3, 15), (3, 10), (5, 6), (9, 4), (12, 4), (15, 6), (17, 10)]);
                ring(3, 15, 1.5);
                ring(17, 10, 1.5);
                if self == Arc {
                    ring(9, 4, 1.5);
                } else {
                    mark(&[(3, 15), (10, 11), (17, 10)]);
                }
            }
            Spline => {
                line(&[
                    (2, 15),
                    (4, 9),
                    (6, 6),
                    (9, 7),
                    (11, 13),
                    (14, 14),
                    (16, 11),
                    (18, 5),
                ]);
                ring(6, 6, 1.7);
                ring(14, 14, 1.7);
            }
            Trim => {
                line(&[(6, 17), (6, 3)]);
                line(&[(14, 17), (14, 3)]);
                line(&[(2, 10), (6, 10)]);
                line(&[(14, 10), (18, 10)]);
                mark(&[(8, 8), (12, 12)]);
                mark(&[(8, 12), (12, 8)]);
            }
            Extend => {
                line(&[(17, 2), (17, 18)]);
                line(&[(2, 14), (9, 10)]);
                mark(&[(10, 9), (17, 5)]);
                mark(&[(12, 5), (17, 5), (15, 10)]);
            }
            Offset => {
                line(&[(2, 14), (7, 4), (17, 4)]);
                mark(&[(6, 17), (10, 9), (18, 9)]);
            }
            Coincident => {
                ring(10, 10, 7.);
                ring(10, 10, 2.);
            }
            Horizontal => {
                line(&[(3, 10), (17, 10)]);
                ring(3, 10, 1.5);
                ring(17, 10, 1.5);
            }
            Vertical => {
                line(&[(10, 3), (10, 17)]);
                ring(10, 3, 1.5);
                ring(10, 17, 1.5);
            }
            Parallel => {
                line(&[(3, 17), (10, 3)]);
                mark(&[(10, 17), (17, 3)]);
            }
            Perpendicular => {
                line(&[(2, 16), (18, 16)]);
                mark(&[(10, 16), (10, 3)]);
                line(&[(10, 12), (14, 12), (14, 16)]);
            }
            Equal => {
                line(&[(3, 7), (17, 7)]);
                mark(&[(3, 13), (17, 13)]);
            }
            Collinear => {
                line(&[(2, 18), (8, 12)]);
                mark(&[(12, 8), (18, 2)]);
                ring(10, 10, 1.);
            }
            Fix => {
                line(&[(4, 9), (16, 9), (16, 17), (4, 17), (4, 9)]);
                mark(&[(6, 9), (6, 5), (8, 3), (12, 3), (14, 5), (14, 9)]);
                line(&[(10, 12), (10, 14)]);
            }
            Tangent => {
                ring(10, 8, 6.);
                line(&[(2, 14), (18, 14)]);
            }
            Symmetric => {
                line(&[(10, 2), (10, 18)]);
                ring(4, 10, 2.);
                ring(16, 10, 2.);
            }
            Midpoint => {
                line(&[(2, 15), (18, 15)]);
                mark(&[(5, 15), (10, 6), (15, 15)]);
                ring(10, 15, 1.5);
            }
            PointOnCurve => {
                line(&[(2, 16), (18, 4)]);
                ring(10, 10, 3.);
            }
            Distance => {
                line(&[(2, 4), (2, 16)]);
                line(&[(18, 4), (18, 16)]);
                mark(&[(2, 10), (18, 10)]);
                mark(&[(6, 7), (2, 10), (6, 13)]);
                mark(&[(14, 7), (18, 10), (14, 13)]);
            }
            Radius | Diameter => {
                ring(10, 10, 7.);
                line(&[
                    (
                        if self == Radius { 10 } else { 3 },
                        if self == Radius { 10 } else { 17 },
                    ),
                    (17, 3),
                ]);
                line(&[(11, 5), (15, 5), (15, 9)]);
            }
            Angle => {
                line(&[(14, 3), (2, 16), (18, 16)]);
                mark(&[(8, 10), (10, 11), (11, 13), (11, 16)]);
            }
            Delete => {
                line(&[(5, 6), (6, 18), (14, 18), (15, 6)]);
                mark(&[(3, 5), (17, 5)]);
                mark(&[(8, 5), (8, 2), (12, 2), (12, 5)]);
            }
            Insert => {
                line(&[(2, 14), (10, 9), (18, 14)]);
                mark(&[(10, 2), (10, 8)]);
                mark(&[(7, 5), (13, 5)]);
            }
            Construction => {
                for n in [2, 8, 14] {
                    line(&[(n, 20 - n), (n + 3, 17 - n)]);
                }
                mark(&[(3, 4), (8, 4)]);
            }
            Icons => {
                line(&[(3, 14), (10, 3), (17, 14), (3, 14)]);
                ring(10, 14, 3.);
            }
            Look => {
                eye();
                line(&[(3, 18), (17, 18)]);
            }
            Finish => mark(&[(2, 10), (8, 16), (18, 4)]),
            Cancel => {
                line(&[(4, 4), (16, 16)]);
                line(&[(4, 16), (16, 4)]);
            }
            Stop => mark(&[(4, 4), (16, 4), (16, 16), (4, 16), (4, 4)]),
            Restore => {
                arrow(false);
                ring(7, 14, 2.);
            }
        }
    }
}
