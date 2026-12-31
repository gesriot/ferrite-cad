// SPDX-License-Identifier: MIT
//! The three positive world axes in the current camera, in logical points.

use egui::{Align2, Color32, FontId, Rect, Stroke, Vec2, pos2, vec2};
use ferritecad_ui::{ViewportEvent, ViewportInput};
use ferritecad_viewport::{Camera, PixelRect, StandardView};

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

/// Keep the same clearance for sketch labels as for the world axes. A viewport
/// where the axes would take more than a quarter of the picture has none.
pub(crate) fn indicator_bounds(clip: Rect) -> Option<Rect> {
    let fits =
        clip.width().min(clip.height()) >= 2. * MARGIN && clip.area() >= 4. * (2. * MARGIN).powi(2);
    fits.then(|| {
        Rect::from_center_size(
            clip.left_bottom() + vec2(MARGIN, -MARGIN),
            Vec2::splat(2. * (MARGIN - 7.)),
        )
    })
}

#[derive(Clone, Copy)]
struct Turn {
    start: Camera,
    last: Camera,
    view: StandardView,
    time: f64,
    tab: u64,
}

fn turn(ctx: &egui::Context, input: &mut ViewportInput, tab: u64, clicked: Option<usize>) {
    use StandardView::{Back, Bottom, Front, Isometric, Left, Right, Top};
    let id = egui::Id::new("axis turn");
    let now = ctx.input(|i| i.time);
    let camera = *input.camera();
    let mut pending = ctx
        .data_mut(|d| {
            let t = d.get_temp::<Turn>(id);
            d.remove::<Turn>(id);
            t
        })
        .filter(|t| t.tab == tab && t.last == camera);
    if let Some(axis) = clicked {
        let mut destination = camera;
        if let Some(t) = pending {
            destination.look_from(t.view);
        }
        let d = destination.direction();
        let view = match axis {
            0 if d[0] > 0.99999 => Left,
            0 => Right,
            1 if d[1] > 0.99999 => Front,
            1 => Back,
            2 if d[2] > 0.99999 => Bottom,
            2 => Top,
            _ => Isometric,
        };
        if ctx.global_style().animation_time <= 0. || super::motion::reduce_motion() {
            input.handle(ViewportEvent::Look(view), false);
            return;
        }
        pending = Some(Turn {
            start: camera,
            last: camera,
            time: now,
            view,
            tab,
        });
    }
    if let Some(mut t) = pending {
        let f = ((now - t.time) / 0.18).clamp(0., 1.) as f32;
        t.last = t.start.turn_towards(t.view, f * f * (3. - 2. * f));
        input.restore_camera(t.last);
        if f < 1. {
            ctx.data_mut(|d| d.insert_temp(id, t));
            ctx.request_repaint();
        }
    }
}

fn label_positions(tips: [egui::Pos2; 3], centre: egui::Pos2) -> [egui::Pos2; 3] {
    // An end-on axis has no projected length. Give its button the nearest
    // free spot on the ring so the isometric button remains reachable.
    let mut labels = tips;
    for i in 0..3 {
        if tips[i].distance(centre) < 21. {
            let at = (0..12)
                .map(|j| centre + Vec2::angled(j as f32 * std::f32::consts::TAU / 12.) * ARM)
                .filter(|p| {
                    labels
                        .iter()
                        .enumerate()
                        .all(|(j, q)| i == j || q.distance(*p) >= 21.)
                })
                .min_by(|p, q| p.distance(tips[i]).total_cmp(&q.distance(tips[i])));
            if let Some(at) = at {
                labels[i] = at
            }
        }
    }
    labels
}

pub(super) fn controls(
    ui: &mut egui::Ui,
    input: &mut ViewportInput,
    region: PixelRect,
    tab: u64,
    grid: bool,
    unit: ferritecad_types::Unit,
) {
    let clip = super::clip(ui.ctx(), region);
    let Some(bounds) = indicator_bounds(clip) else {
        return;
    };
    let centre = bounds.center();
    let tips = arms(directions(input.camera())).map(|d| centre + d);
    let lang = ferritecad_ui::Language::from_ui(ui);
    let mut clicked = None;
    for (i, (at, (id, name))) in label_positions(tips, centre)
        .into_iter()
        .chain([centre])
        .zip([
            ("View along X", crate::language::tr!(lang, "View along X")),
            ("View along Y", crate::language::tr!(lang, "View along Y")),
            ("View along Z", crate::language::tr!(lang, "View along Z")),
            (
                "Isometric view",
                crate::language::tr!(lang, "Isometric view"),
            ),
        ])
        .enumerate()
    {
        let rect = Rect::from_center_size(at, Vec2::splat(20.));
        let button = super::control(ui, rect, id, name);
        if button.clicked() {
            clicked = Some(i);
        }
        if button.hovered() || button.has_focus() {
            ui.painter()
                .circle_stroke(at, 11., Stroke::new(1.5, Color32::WHITE));
        }
        button.on_hover_text(name);
    }
    turn(ui.ctx(), input, tab, clicked);
    paint(ui.ctx(), input.camera(), region);
    if grid
        && input.camera().direction()[2].abs() > 0.06
        && let Some((_, step)) = ferritecad_viewport::window_grid(input.camera(), unit)
    {
        let at = clip.right_bottom() - vec2(12., 10.);
        let painter = ui.painter().with_clip_rect(clip);
        let text = painter.layout_no_wrap(
            crate::language::phrases::grid_step(lang, step, unit),
            FontId::proportional(12.),
            ui.visuals().text_color(),
        );
        let rect = Rect::from_min_size(at - text.size(), text.size());
        painter.rect_filled(rect.expand(4.), 3., ui.visuals().panel_fill);
        painter.galley(rect.min, text, ui.visuals().text_color());
    }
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
    painter.circle_filled(
        centre,
        MARGIN - 7.,
        Color32::from_rgba_unmultiplied(15, 23, 35, 213),
    );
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
    painter.circle(centre, 7., ink, Stroke::new(1.5, Color32::WHITE));
    let tips = label_positions(tips, centre);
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
    fn axes_never_take_more_than_a_quarter_of_the_picture() {
        for (size, shown) in [
            ((1100., 700.), true),
            ((230., 330.), true),
            ((220., 140.), false),
            ((900., 100.), false),
        ] {
            let clip = Rect::from_min_size(pos2(170., 90.), size.into());
            let bounds = indicator_bounds(clip);
            assert_eq!(bounds.is_some(), shown, "{size:?}");
            assert!(bounds.is_none_or(|b| clip.contains_rect(b) && b.area() * 4. <= clip.area()));
        }
    }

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
