// SPDX-License-Identifier: MIT
//! A window view is independent of the current pixel rectangle and the document.
use super::{Camera, Projection, cross, normalise, sub, usable_eye};

impl Camera {
    /// Preserve the clipping interval too, including a freshly framed fit.
    pub fn window_view(&self) -> String {
        let [x, y, z] = self.eye;
        let [a, b, c] = self.target;
        let [u, v, w] = self.up;
        let mode = match self.projection {
            Projection::Perspective => "p",
            Projection::Orthographic => "o",
        };
        format!(
            "{mode} {x} {y} {z} {a} {b} {c} {u} {v} {w} {} {} {} {}",
            self.radius, self.half_height, self.near, self.far
        )
    }

    /// Reject a damaged pose as a unit. The layout supplies the current size.
    pub fn from_window_view(line: &str) -> Option<Self> {
        let mut fields = line.split_ascii_whitespace();
        let projection = match fields.next()? {
            "p" => Projection::Perspective,
            "o" => Projection::Orthographic,
            _ => return None,
        };
        let mut number = || fields.next()?.parse::<f32>().ok().filter(|v| v.is_finite());
        let camera = Self {
            projection,
            eye: [number()?, number()?, number()?],
            target: [number()?, number()?, number()?],
            up: [number()?, number()?, number()?],
            radius: number()?,
            half_height: number()?,
            near: number()?,
            far: number()?,
            ..Self::default()
        };
        if fields.next().is_some()
            || !usable_eye(camera.eye, camera.target)
            || camera.radius <= 0.
            || camera.half_height <= 0.
            || camera.near <= 0.
            || camera.far <= camera.near
            || !camera.distance().is_finite()
            || normalise(cross(sub(camera.eye, camera.target), camera.up)).is_none()
            || !camera.view_projection().iter().all(|v| v.is_finite())
        {
            return None;
        }
        Some(camera)
    }
}

impl Camera {
    /// Move on the viewing sphere, transporting the screen basis with the eye.
    /// Apply the remaining roll about the new sight line. A half turn needs a
    /// chosen axis because the two viewing directions are then collinear.
    pub fn turn_towards(&self, view: super::StandardView, fraction: f32) -> Self {
        use super::dot;
        let mut next = *self;
        if fraction >= 1. {
            next.look_from(view);
            return next;
        }
        let start = self.direction();
        let (end, vertical) = view.direction_and_up();
        let axis = normalise(cross(start, end)).unwrap_or_else(|| self.up());
        let angle = dot(start, end).clamp(-1., 1.).acos();
        let rotate = |v, t: f32| {
            let (sin, cos) = (angle * t).sin_cos();
            let tangent = cross(axis, v);
            let parallel = dot(axis, v) * (1. - cos);
            std::array::from_fn(|i| v[i] * cos + tangent[i] * sin + axis[i] * parallel)
        };
        let (right, up) = self.screen_axes();
        let roll = dot(rotate(right, 1.), vertical).atan2(dot(rotate(up, 1.), vertical));
        next.look_along(rotate(start, fraction), rotate(up, fraction));
        next.roll(roll * fraction);
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::StandardView::*;

    #[test]
    fn first_view_turn_keeps_distance_even_between_opposite_views() {
        for (start, end) in [
            (Top, Bottom),
            (Right, Left),
            (Isometric, Top),
            (Bottom, Front),
            (Back, Isometric),
        ] {
            let mut camera = Camera::new();
            camera.resize(880, 640);
            camera.frame(([-2.; 3], [8.; 3])).expect("bounds");
            camera.look_from(start);
            let mut previous = camera;
            for step in 1..=20 {
                let turned = camera.turn_towards(end, step as f32 / 20.);
                assert_eq!(turned.target(), camera.target());
                assert!((turned.distance() - camera.distance()).abs() < 1e-4);
                assert!(super::super::dot(previous.direction(), turned.direction()) > 0.95);
                assert!(super::super::dot(previous.up(), turned.up()) > 0.90);
                previous = turned;
            }
            camera.look_from(end);
            assert_eq!(camera, previous);
        }
    }

    #[test]
    fn first_view_invalid_window_values_are_ignored() {
        let c = Camera::new();
        assert_eq!(Camera::from_window_view(&c.window_view()), Some(c));
        for line in [
            "p 0 -1 0 0 0 0 0 0 NaN 1 1 0.1 100",
            "o 0 -1 0 0 0 0 0 1 0 1 1 0.1 100",
            "o 0 -1 0 0 0 0 0 0 1 1 -1 0.1 100",
            "o 0 -1 0 0 0 0 0 0 1 1 1 2 1",
        ] {
            assert!(Camera::from_window_view(line).is_none());
        }
    }
}
