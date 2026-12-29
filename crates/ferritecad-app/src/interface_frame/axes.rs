// SPDX-License-Identifier: MIT
//! The three positive world axes in the current camera, in logical points.

use egui::{Align2, Color32, FontId, Rect, Stroke, Vec2, pos2, vec2};
use ferritecad_viewport::{Camera, PixelRect};

const ARM: f32 = 38.;
const LABEL: f32 = 9.;
const MARGIN: f32 = ARM + LABEL + 14.;

fn directions(camera: &Camera) -> [Vec2; 3] {
    let (right, up) = camera.screen_axes();
    // Screen Y grows downwards. Taking the components of each world unit
    // vector keeps the indicator independent of translation and magnification.
    std::array::from_fn(|i| vec2(right[i], -up[i]))
}

// Looking along a diagonal can project two axes onto the same ray. Slide
// their letters apart along that ray, keeping the actual directions.
fn arms(directions: [Vec2; 3]) -> [Vec2; 3] {
    let mut arms = directions.map(|d| d * ARM);
    let gap = 2. * LABEL + 2.;
    for (i, j) in [(0, 1), (0, 2), (1, 2)] {
        if (arms[i] - arms[j]).length() < gap {
            let (short, long) = if arms[i].length_sq() < arms[j].length_sq() {
                (i, j)
            } else {
                (j, i)
            };
            arms[short] = arms[short].normalized() * (ARM - gap);
            arms[long] = arms[long].normalized() * ARM;
        }
    }
    arms
}

/// Keep the same clearance for sketch labels as for the world axes.
pub(crate) fn indicator_bounds(clip: Rect) -> Option<Rect> {
    (clip.width().min(clip.height()) >= 2. * MARGIN).then(|| {
        Rect::from_center_size(
            clip.left_bottom() + vec2(MARGIN, -MARGIN),
            Vec2::splat(2. * (MARGIN - 7.)),
        )
    })
}

pub(super) fn paint(ctx: &egui::Context, camera: &Camera, region: PixelRect) {
    let scale = ctx.pixels_per_point();
    let clip = Rect::from_min_size(
        pos2(region.x() as f32, region.y() as f32) / scale,
        vec2(region.width() as f32, region.height() as f32) / scale,
    );
    let Some(bounds) = indicator_bounds(clip) else {
        return;
    };
    // Paint only. No area or widget may claim input from the model underneath.
    let painter = ctx
        .layer_painter(egui::LayerId::background())
        .with_clip_rect(clip);
    let centre = bounds.center();
    let ink = Color32::from_rgb(18, 22, 28);
    painter.circle_filled(centre, MARGIN - 7., Color32::from_black_alpha(145));
    painter.circle_stroke(
        centre,
        MARGIN - 7.,
        Stroke::new(1., Color32::from_white_alpha(48)),
    );
    let colours = [
        Color32::from_rgb(255, 114, 107),
        Color32::from_rgb(123, 221, 135),
        Color32::from_rgb(107, 179, 255),
    ];
    let tips = arms(directions(camera)).map(|d| centre + d);
    for (tip, colour) in tips.into_iter().zip(colours) {
        painter.line_segment([centre, tip], Stroke::new(2., colour));
    }
    painter.circle_filled(centre, 2.5, Color32::WHITE);
    for ((tip, colour), letter) in tips.into_iter().zip(colours).zip(["X", "Y", "Z"]) {
        painter.circle(tip, LABEL, colour, Stroke::new(1., ink));
        painter.text(
            tip,
            Align2::CENTER_CENTER,
            letter,
            FontId::proportional(13.),
            ink,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferritecad_viewport::{Projection, StandardView};

    #[test]
    fn diagonal_views_leave_all_three_letters_readable() {
        let mut camera = Camera::new();
        for i in 0..36 {
            for j in 0..36 {
                camera.look_from(StandardView::Front);
                camera.orbit(i as f32 * 0.175, j as f32 * 0.175);
                let [x, y, z] = arms(directions(&camera));
                for delta in [x - y, x - z, y - z] {
                    assert!(delta.length() > 2. * LABEL);
                }
            }
        }
    }

    #[test]
    fn painted_axes_track_the_current_projection_without_claiming_the_pointer() {
        use StandardView::{Back, Bottom, Front, Isometric, Left, Right, Top};
        let ctx = egui::Context::default();
        let mut camera = Camera::new();
        for projection in [Projection::Perspective, Projection::Orthographic] {
            for scale in [1., 2., 1.5] {
                let px = |v: f32| (v * scale) as u32;
                let region = PixelRect::new(px(100.), px(40.), px(470.), px(320.));
                camera.resize(region.width(), region.height());
                camera.set_projection(projection);
                for view in [Front, Back, Left, Right, Top, Bottom, Isometric] {
                    camera.look_from(view);
                    check_frame(&ctx, &camera, region, scale);
                }
                camera.orbit(0.43, -0.26);
                camera.roll(0.52);
                camera.pan(0.12, -0.06);
                check_frame(&ctx, &camera, region, scale);
            }
        }
    }

    fn check_frame(ctx: &egui::Context, camera: &Camera, region: PixelRect, scale: f32) {
        let origin = pos2(100. + MARGIN, 360. - MARGIN);
        let mut raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800., 480.))),
            events: vec![egui::Event::PointerMoved(origin)],
            ..Default::default()
        };
        raw.viewports
            .get_mut(&egui::ViewportId::ROOT)
            .expect("root")
            .native_pixels_per_point = Some(scale);
        let mut output = ctx.run_ui(raw, |ui| paint(ui.ctx(), camera, region));
        output.textures_delta.clear();
        assert!(!ctx.egui_wants_pointer_input());
        let lines = output
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::LineSegment { points, .. } = shape.shape {
                    assert_eq!(
                        shape.clip_rect,
                        Rect::from_min_max(pos2(100., 40.), pos2(570., 360.))
                    );
                    Some(points)
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        assert_eq!(lines.len(), 3);
        let matrix = camera.view_projection();
        for (axis, [from, to]) in lines.into_iter().enumerate() {
            assert_eq!(from, origin);
            // Project a world step from the target. Perspective division only
            // changes its length, and the screen has a downward Y axis.
            let expected = vec2(matrix[axis * 4] * camera.aspect(), -matrix[axis * 4 + 1]);
            let delta = to - from;
            if expected.length() < 1e-5 {
                assert!(delta.length() < 1e-4);
            } else {
                assert!((expected.normalized() - delta.normalized()).length() < 1e-4);
            }
        }
    }
}
