// SPDX-License-Identifier: MIT
//! Keep one pair of sketch identities for the tree, lists and projected strokes.
use super::{Accepted, Editor, Kind, ObjectId, ObjectPayload, Source};
use egui::{Color32, Pos2, Stroke, pos2, vec2};
use ferritecad_viewport::{Camera, PixelRect, SketchDrawing};

const SECTION: Color32 = Color32::from_rgb(45, 205, 255);
const PATH: Color32 = Color32::from_rgb(255, 170, 46);

#[derive(Debug)]
struct Choice {
    id: ObjectId,
    name: String,
    drawing: SketchDrawing,
    failure: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Role {
    Section,
    Path,
}

#[derive(Debug)]
pub(super) struct Chooser {
    choices: Vec<Choice>,
    active: Role,
    fit: bool,
    tree: Option<ObjectId>,
    hovered: Option<ObjectId>,
    lang: ferritecad_ui::Language,
    refusal: Option<(ObjectId, String)>,
}

impl Chooser {
    pub(super) fn new(
        source: &Source,
        accepted: &Accepted,
        kind: Kind,
        lang: ferritecad_ui::Language,
    ) -> Option<Self> {
        if kind != Kind::Sweep {
            return None;
        }
        let choices = source
            .objects
            .iter()
            .filter(|o| matches!(o.payload, ObjectPayload::Sketch(_)))
            .filter_map(|o| {
                let drawing =
                    ferritecad_scene::sketch_drawing(accepted.presentation(source, o.id)?).ok()?;
                Some(Choice {
                    id: o.id,
                    name: source.object_name(o.id).to_owned(),
                    drawing,
                    failure: super::available(source, o, lang).err(),
                })
            })
            .collect();
        Some(Self {
            choices,
            active: Role::Path,
            fit: true,
            tree: None,
            hovered: None,
            lang,
            refusal: None,
        })
    }

    fn choose(&mut self, section: &mut ObjectId, path: &mut Option<ObjectId>, id: ObjectId) {
        let Some(choice) = self.choices.iter().find(|c| c.id == id) else {
            return;
        };
        let other = match self.active {
            Role::Section => *path,
            Role::Path => Some(*section),
        };
        if other == Some(id) {
            self.refusal = Some((
                id,
                crate::language::tr!(
                    self.lang,
                    "Use different sketches for the section and path."
                )
                .into(),
            ));
            return;
        }
        self.refusal = None;
        match self.active {
            Role::Section if choice.failure.is_some() => {
                self.refusal = choice.failure.as_ref().map(|message| (id, message.clone()));
            }
            Role::Section => {
                *section = id;
                if path.is_none() {
                    self.active = Role::Path;
                }
            }
            Role::Path => *path = Some(id),
        }
    }

    pub(super) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        section: &mut ObjectId,
        path: &mut Option<ObjectId>,
        reverse: &mut bool,
    ) {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        self.lang = lang;
        self.hovered = None;
        for (role, id_salt, label, color, current) in [
            (
                Role::Section,
                "Section",
                tr!(lang, "Section"),
                ui.visuals().hyperlink_color,
                Some(*section),
            ),
            (
                Role::Path,
                "Path",
                tr!(lang, "Path"),
                ui.visuals().warn_fg_color,
                *path,
            ),
        ] {
            let selected = self.choices.iter().find(|c| Some(c.id) == current).map_or(
                if current.is_some() {
                    tr!(lang, "Unavailable sketch")
                } else {
                    tr!(lang, "Choose a sketch")
                },
                |c| c.name.as_str(),
            );
            let mut pick = None;
            let row = ui.horizontal(|ui| {
                if ui
                    .selectable_value(
                        &mut self.active,
                        role,
                        egui::RichText::new(label).color(color),
                    )
                    .clicked()
                {
                    self.refusal = None;
                }
                egui::ComboBox::from_id_salt(id_salt)
                    .width(ui.available_width())
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        for c in &self.choices {
                            let r = ui.selectable_label(Some(c.id) == current, &c.name);
                            if r.clicked() {
                                crate::references::drawing(ui, c.id, &r);
                            }
                            if r.hovered() {
                                self.hovered = Some(c.id);
                            }
                            if r.clicked() {
                                pick = Some(c.id);
                            }
                        }
                    });
            });
            if row.response.contains_pointer() && self.hovered.is_none() {
                self.hovered = current;
            }
            if let Some(id) = pick {
                self.active = role;
                self.choose(section, path, id);
            }
        }
        ui.small(tr!(
            lang,
            "Select Section or Path, then click a sketch in the tree or view."
        ));
        if let Some((id, reason)) = &self.refusal {
            ui.colored_label(ui.visuals().warn_fg_color, reason);
            crate::references::problem(ui, *id);
        }
        ui.checkbox(reverse, tr!(lang, "Reverse"));
    }

    // Project the same solved strokes for both painting and hit testing.
    fn nearest(&self, camera: &Camera, at: Pos2, scale: f32) -> Option<ObjectId> {
        let mut best = (6. * scale).powi(2);
        let mut hit = None;
        for c in &self.choices {
            for run in c.drawing.strokes() {
                for segment in run.points().windows(2) {
                    let (Some(a), Some(b)) =
                        (project(camera, segment[0]), project(camera, segment[1]))
                    else {
                        continue;
                    };
                    let v = b - a;
                    let t = ((at - a).dot(v) / v.length_sq().max(f32::EPSILON)).clamp(0., 1.);
                    let distance = at.distance_sq(a + v * t);
                    if distance <= best {
                        best = distance;
                        hit = Some(c.id);
                    }
                }
            }
        }
        hit
    }
}

fn project(camera: &Camera, point: [f32; 3]) -> Option<Pos2> {
    let [x, y] = camera.project_point(point.map(f64::from))?;
    Some(pos2(x as f32, y as f32))
}

impl Editor {
    // A document with only sketches has no solid bounds. Frame the drawings
    // once so the preview, overlay and pointer all use the same camera.
    pub(crate) fn fit_inputs(
        &mut self,
        input: &mut ferritecad_ui::ViewportInput,
    ) -> ferritecad_types::Result<()> {
        if let Some(route) = self.form.as_mut().and_then(|f| f.route.as_mut())
            && std::mem::take(&mut route.fit)
        {
            input.frame_extent(self.sketch_bounds())?;
        }
        Ok(())
    }

    pub(crate) fn sketch_bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let route = self.form.as_ref()?.route.as_ref()?;
        let points = route
            .choices
            .iter()
            .flat_map(|c| c.drawing.strokes())
            .flat_map(|s| s.points());
        crate::references::drawing_bounds(points)
    }

    pub(crate) fn choosing_path(&self) -> bool {
        self.form.as_ref().is_some_and(|f| f.route.is_some())
    }

    pub(crate) fn choose_sketch(&mut self, id: ObjectId) {
        if let Some(form) = &mut self.form
            && let Some(route) = &mut form.route
        {
            route.choose(&mut form.draft.sketch, &mut form.draft.path, id);
        } else {
            self.add_section(id);
        }
    }

    pub(crate) fn hover_sketch(&mut self, id: Option<ObjectId>) {
        if let Some(route) = self.form.as_mut().and_then(|f| f.route.as_mut()) {
            route.tree = id;
        }
    }

    pub(crate) fn pick(&mut self, camera: &Camera, at: Pos2, scale: f32) {
        if let Some(route) = self.form.as_ref().and_then(|f| f.route.as_ref())
            && let Some(id) = route.nearest(camera, at, scale)
        {
            self.choose_sketch(id);
        }
    }

    pub(crate) fn paint(&self, ctx: &egui::Context, camera: &Camera, region: PixelRect) {
        let Some(form) = &self.form else { return };
        let Some(route) = &form.route else { return };
        let scale = ctx.pixels_per_point();
        let origin = pos2(region.x() as f32, region.y() as f32) / scale;
        let clip = egui::Rect::from_min_size(
            origin,
            vec2(region.width() as f32, region.height() as f32) / scale,
        );
        let painter = ctx
            .layer_painter(egui::LayerId::background())
            .with_clip_rect(clip);
        let hot = route.hovered.or(route.tree).or_else(|| {
            let at = ctx.pointer_hover_pos().filter(|p| clip.contains(*p))?;
            route.nearest(camera, ((at - origin) * scale).to_pos2(), scale)
        });
        for pass in 0..3 {
            for c in &route.choices {
                let selected = if c.id == form.draft.sketch {
                    Some(SECTION)
                } else if Some(c.id) == form.draft.path {
                    Some(PATH)
                } else {
                    None
                };
                let (layer, stroke) = if hot == Some(c.id) {
                    (2, Stroke::new(3., Color32::WHITE))
                } else if let Some(color) = selected {
                    (1, Stroke::new(2.5, color))
                } else {
                    (0, Stroke::new(1., Color32::from_gray(145)))
                };
                if layer != pass {
                    continue;
                }
                for run in c.drawing.strokes() {
                    let points = run
                        .points()
                        .iter()
                        .filter_map(|&p| project(camera, p))
                        .map(|p| origin + p.to_vec2() / scale)
                        .collect();
                    painter.add(egui::Shape::line(points, stroke));
                }
            }
        }
    }
}
