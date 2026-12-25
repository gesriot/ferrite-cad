// SPDX-License-Identifier: MIT
//! A view half-space. Points on its negative side remain visible.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SectionPlane {
    pub normal: [f64; 3],
    pub offset: f64,
}

impl SectionPlane {
    pub fn distance(self, point: [f64; 3]) -> f64 {
        self.normal
            .into_iter()
            .zip(point)
            .map(|(n, x)| n * x)
            .sum::<f64>()
            - self.offset
    }

    pub fn flipped(self) -> Self {
        Self {
            normal: self.normal.map(|n| -n),
            offset: -self.offset,
        }
    }

    /// Pull the world equation back to one placement, including reflections.
    pub fn local(self, transform: [f32; 16]) -> Self {
        let column = |i: usize| std::array::from_fn(|j| f64::from(transform[4 * i + j]));
        Self {
            normal: std::array::from_fn(|i| Self { offset: 0., ..self }.distance(column(i))),
            offset: -self.distance(column(3)),
        }
    }

    pub fn range(self, (lo, hi): ([f32; 3], [f32; 3])) -> [f64; 2] {
        [false, true].map(|max| {
            self.distance(std::array::from_fn(|i| {
                f64::from(if (self.normal[i] >= 0.) == max {
                    hi[i]
                } else {
                    lo[i]
                })
            }))
        })
    }

    pub fn segment(self, mut a: [f64; 3], mut b: [f64; 3]) -> Option<[[f64; 3]; 2]> {
        let (da, db) = (self.distance(a), self.distance(b));
        if da > 0. && db > 0. {
            return None;
        }
        if (da > 0.) != (db > 0.) {
            let p = std::array::from_fn(|i| a[i] + (b[i] - a[i]) * (da / (da - db)));
            if da > 0. {
                a = p;
            } else {
                b = p;
            }
        }
        Some([a, b])
    }
}
