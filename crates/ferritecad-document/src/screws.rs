// SPDX-License-Identifier: MIT
//! Metric screw designations. All catalogue dimensions are in millimetres.
use crate::{Expression, HoleHead};
use ferritecad_types::{CadError, Result};
use serde::{Deserialize, Serialize};

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    Close,
    Normal,
    Loose,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Recess {
    #[default]
    Simple,
    Counterbore,
    Countersink,
}

#[derive(Debug, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Screw {
    Clearance { size: f64, fit: Fit },
    Tapped { size: f64, pitch: f64 },
}

#[derive(Debug)]
pub struct MetricSize {
    pub size: f64,
    pub clearance: [f64; 3],
    pub counterbore: Option<(f64, f64)>,
    pub countersink: Option<f64>,
    /// (Pitch, tap drill), coarse first.
    pub taps: &'static [(f64, f64)],
}
const fn row(
    size: f64,
    clearance: [f64; 3],
    counterbore: Option<(f64, f64)>,
    countersink: Option<f64>,
    taps: &'static [(f64, f64)],
) -> MetricSize {
    MetricSize {
        size,
        clearance,
        counterbore,
        countersink,
        taps,
    }
}

// ISO 273 fine / medium / coarse, pockets for ISO 4762, ISO 10642
// theoretical head diameter and tap drill recommendations. See docs/holes.md.
#[rustfmt::skip]
pub const METRIC: &[MetricSize] = &[
    row(1.6,[1.7,1.8,2.0],Some((3.5,1.8)),None,&[(0.35,1.25),(0.2,1.4)]),
    row(1.8,[2.0,2.1,2.2],None,None,&[(0.35,1.45),(0.2,1.6)]),
    row(2.,[2.2,2.4,2.6],Some((4.4,2.2)),Some(4.7),&[(0.4,1.6),(0.25,1.75)]),
    row(2.5,[2.7,2.9,3.1],Some((5.5,3.)),Some(5.88),&[(0.45,2.05),(0.35,2.15)]),
    row(3.,[3.2,3.4,3.6],Some((6.5,3.5)),Some(6.72),&[(0.5,2.5),(0.35,2.65)]),
    row(3.5,[3.7,3.9,4.2],None,None,&[(0.6,2.9),(0.35,3.15)]),
    row(4.,[4.3,4.5,4.8],Some((8.,4.8)),Some(8.96),&[(0.7,3.3),(0.5,3.5)]),
    row(4.5,[4.8,5.,5.3],None,None,&[(0.75,3.7),(0.5,4.)]),
    row(5.,[5.3,5.5,5.8],Some((10.,5.8)),Some(11.2),&[(0.8,4.2),(0.5,4.5)]),
    row(6.,[6.4,6.6,7.],Some((11.,6.8)),Some(13.44),&[(1.,5.),(0.75,5.2),(0.5,5.5)]),
    row(7.,[7.4,7.6,8.],None,None,&[(1.,6.),(0.75,6.25),(0.5,6.5)]),
    row(8.,[8.4,9.,10.],Some((15.,8.8)),Some(17.92),&[(1.25,6.8),(1.,7.),(0.75,7.2),(0.5,7.5)]),
    row(10.,[10.5,11.,12.],Some((18.,10.8)),Some(22.4),&[(1.5,8.5),(1.25,8.8),(1.,9.),(0.75,9.25),(0.5,9.5)]),
    row(12.,[13.,13.5,14.5],Some((20.,12.8)),Some(26.88),&[(1.75,10.2),(1.5,10.5),(1.25,10.75),(1.,11.),(0.75,11.25),(0.5,11.5)]),
    row(14.,[15.,15.5,16.5],Some((24.,14.8)),Some(30.8),&[(2.,12.),(1.5,12.5),(1.25,12.75),(1.,13.),(0.75,13.25),(0.5,13.5)]),
    row(16.,[17.,17.5,18.5],Some((26.,16.8)),Some(33.6),&[(2.,14.),(1.5,14.5),(1.,15.),(0.75,15.25),(0.5,15.5)]),
    row(18.,[19.,20.,21.],Some((30.,19.)),None,&[(2.5,15.5),(2.,16.),(1.5,16.5),(1.,17.),(0.75,17.25),(0.5,17.5)]),
    row(20.,[21.,22.,24.],Some((33.,21.)),Some(40.32),&[(2.5,17.5),(2.,18.),(1.5,18.5),(1.,19.),(0.75,19.25),(0.5,19.5)]),
    row(22.,[23.,24.,26.],Some((36.,23.)),None,&[(2.5,19.5),(2.,20.),(1.5,20.5),(1.,21.),(0.75,21.25),(0.5,21.5)]),
    row(24.,[25.,26.,28.],Some((40.,25.)),None,&[(3.,21.),(2.,22.),(1.5,22.5),(1.,23.),(0.75,23.25)]),
];

impl MetricSize {
    pub fn get(size: f64) -> Result<&'static Self> {
        METRIC
            .iter()
            .find(|r| r.size == size)
            .ok_or_else(|| CadError::input(format!("Unknown metric size M{size}")))
    }
    pub fn tap_drill(&self, pitch: f64) -> Result<f64> {
        self.taps
            .iter()
            .find(|t| t.0 == pitch)
            .map(|t| t.1)
            .ok_or_else(|| CadError::input(format!("Unknown pitch for M{} × {pitch}", self.size)))
    }
}
impl Screw {
    pub fn size(self) -> f64 {
        match self {
            Self::Tapped { size, .. } | Self::Clearance { size, .. } => size,
        }
    }
    pub fn dimensions(self, recess: Recess) -> Result<(Expression, HoleHead)> {
        let r = MetricSize::get(self.size())?;
        let mm = Expression::constant;
        let bore = match self {
            Self::Clearance { fit, .. } => {
                r.clearance[match fit {
                    Fit::Close => 0,
                    Fit::Normal => 1,
                    Fit::Loose => 2,
                }]
            }
            Self::Tapped { pitch, .. } => r.tap_drill(pitch)?,
        };
        let head = match recess {
            Recess::Simple => HoleHead::Simple,
            Recess::Counterbore => {
                let (d, h) = r.counterbore.ok_or_else(|| {
                    CadError::input(format!(
                        "No ISO 4762 pocket for M{}. Choose Simple or Custom.",
                        r.size
                    ))
                })?;
                HoleHead::Counterbore {
                    diameter: mm(d)?,
                    depth: mm(h)?,
                }
            }
            Recess::Countersink => {
                let d = r.countersink.ok_or_else(|| {
                    CadError::input(format!(
                        "No ISO 10642 pocket for M{}. Choose Simple or Custom.",
                        r.size
                    ))
                })?;
                HoleHead::Countersink {
                    diameter: mm(d)?,
                    angle: mm(std::f64::consts::FRAC_PI_2)?,
                }
            }
        };
        Ok((mm(bore)?, head))
    }
}
impl std::fmt::Display for Screw {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Clearance { size, fit } => write!(
                f,
                "Clearance for M{size}, {}",
                match fit {
                    Fit::Close => "close",
                    Fit::Normal => "normal",
                    Fit::Loose => "loose",
                }
            ),
            Self::Tapped { size, pitch } => write!(f, "Tapped M{size} × {pitch}"),
        }
    }
}

#[test]
fn metric_dimensions_in_hundredths() -> Result<()> {
    // Independent check rows: nominal, three fits, pocket width/depth, sink,
    // then (pitch, drill) pairs, all in hundredths of a millimetre.
    #[rustfmt::skip]
    let expected:&[&[i32]]=&[
        &[160,170,180,200,350,180,0,35,125,20,140],
        &[180,200,210,220,0,0,0,35,145,20,160],
        &[200,220,240,260,440,220,470,40,160,25,175],
        &[250,270,290,310,550,300,588,45,205,35,215],
        &[300,320,340,360,650,350,672,50,250,35,265],
        &[350,370,390,420,0,0,0,60,290,35,315],
        &[400,430,450,480,800,480,896,70,330,50,350],
        &[450,480,500,530,0,0,0,75,370,50,400],
        &[500,530,550,580,1000,580,1120,80,420,50,450],
        &[600,640,660,700,1100,680,1344,100,500,75,520,50,550],
        &[700,740,760,800,0,0,0,100,600,75,625,50,650],
        &[800,840,900,1000,1500,880,1792,125,680,100,700,75,720,50,750],
        &[1000,1050,1100,1200,1800,1080,2240,150,850,125,880,100,900,75,925,50,950],
        &[1200,1300,1350,1450,2000,1280,2688,175,1020,150,1050,125,1075,100,1100,75,1125,50,1150],
        &[1400,1500,1550,1650,2400,1480,3080,200,1200,150,1250,125,1275,100,1300,75,1325,50,1350],
        &[1600,1700,1750,1850,2600,1680,3360,200,1400,150,1450,100,1500,75,1525,50,1550],
        &[1800,1900,2000,2100,3000,1900,0,250,1550,200,1600,150,1650,100,1700,75,1725,50,1750],
        &[2000,2100,2200,2400,3300,2100,4032,250,1750,200,1800,150,1850,100,1900,75,1925,50,1950],
        &[2200,2300,2400,2600,3600,2300,0,250,1950,200,2000,150,2050,100,2100,75,2125,50,2150],
        &[2400,2500,2600,2800,4000,2500,0,300,2100,200,2200,150,2250,100,2300,75,2325],
    ];
    assert_eq!(expected.len(), METRIC.len());
    for (r, values) in METRIC.iter().zip(expected) {
        let size = r.size;
        let mm = |i: usize| f64::from(values[i]) / 100.;
        assert_eq!(size, mm(0));
        for (i, fit) in [Fit::Close, Fit::Normal, Fit::Loose]
            .into_iter()
            .enumerate()
        {
            let screw = Screw::Clearance { size, fit };
            assert_eq!(screw.dimensions(Recess::Simple)?.0.value(), mm(i + 1));
            for (head, expected) in [
                (
                    Recess::Counterbore,
                    HoleHead::Counterbore {
                        diameter: Expression::constant(mm(4))?,
                        depth: Expression::constant(mm(5))?,
                    },
                ),
                (
                    Recess::Countersink,
                    HoleHead::Countersink {
                        diameter: Expression::constant(mm(6))?,
                        angle: Expression::constant(90_f64.to_radians())?,
                    },
                ),
            ] {
                if mm(if head == Recess::Counterbore { 4 } else { 6 }) == 0. {
                    assert!(screw.dimensions(head).is_err());
                } else {
                    assert_eq!(screw.dimensions(head)?.1, expected);
                }
            }
        }
        assert_eq!(r.taps.len() * 2 + 7, values.len());
        for (i, &(pitch, _)) in r.taps.iter().enumerate() {
            assert_eq!(pitch, mm(7 + i * 2));
            assert_eq!(
                Screw::Tapped { size, pitch }
                    .dimensions(Recess::Simple)?
                    .0
                    .value(),
                mm(8 + i * 2),
                "M{size} pitch {pitch}"
            );
        }
    }
    Ok(())
}
