// SPDX-License-Identifier: MIT
//! A section belongs to the camera, never to a session or a form.
use super::{LoadedScene, SceneItem, Selection, ViewportInput, commands, workspace};
use ferritecad_kernel::SketchPlane;
use ferritecad_ui::{SectionSource as Source, SectionView};
use ferritecad_viewport::{EdgePickId, SectionPlane, VertexPickId};

/// The rendered geometry, which may be a preview different from the pick scene.
pub(super) type Display<'a> = (
    &'a ferritecad_viewport::RenderSnapshot,
    &'a ferritecad_viewport::Visibility,
);

fn support(frame: SketchPlane) -> SectionPlane {
    let n = frame.normal();
    let p = frame.origin();
    SectionPlane {
        normal: [n.x, n.y, n.z],
        offset: n.x * p.x + n.y * p.y + n.z * p.z,
    }
}

fn resolve(source: Source, loaded: &LoadedScene) -> Option<SectionPlane> {
    match source {
        Source::Datum(id) => loaded
            .datum_planes
            .iter()
            .find(|(p, _)| *p == id)
            .map(|(_, frame)| support(*frame)),
        Source::Face {
            body,
            producer,
            digest,
        } => {
            let scene = &loaded.snapshot;
            let owner = loaded
                .catalogue
                .iter()
                .position(|entry| matches!(entry.item, SceneItem::Body(id) if id == body))?;
            let mut matches = (0..scene.meshes()[owner].face_count())
                .filter_map(|i| scene.face_of(owner, i))
                .filter(|&id| {
                    loaded
                        .faces
                        .of(id, scene)
                        .iter()
                        .any(|name| name.producer == producer && name.digest == digest)
                });
            let face = matches.next()?;
            // A split has no unique successor. Keep the last known plane.
            if matches.next().is_some() {
                return None;
            }
            match Selection::at(
                scene.pick_of(owner)?,
                face,
                EdgePickId::NOTHING,
                VertexPickId::NOTHING,
                scene,
                &loaded.faces,
                &loaded.edges,
                &loaded.vertices,
            ) {
                Selection::Face(f) => f.sketch_plane().map(support),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Rebind once on arrival, using only the accepted version, never a preview.
pub(super) fn follow(input: &mut ViewportInput, loaded: &LoadedScene) {
    if let Some(view) = &mut input.section
        && matches!(view.source, Source::Datum(_) | Source::Face { .. })
    {
        let next = resolve(view.source, loaded);
        view.missing = next.is_none();
        if let Some(base) = next {
            view.base = base;
        }
    }
}

fn selected(pick: commands::bar::Pick<'_>) -> Option<(Source, SectionPlane)> {
    let commands::bar::Pick::Face(body, names, Some(frame), _) = pick else {
        return None;
    };
    let name = names.first()?;
    Some((
        Source::Face {
            body,
            producer: name.producer,
            digest: name.digest,
        },
        support(frame),
    ))
}

// A sloping plane can miss the solid while still crossing its bounding box.
// For axis-aligned sections the bounds already give the exact extrema.
fn span(plane: SectionPlane, display: Option<Display<'_>>) -> Option<[f64; 2]> {
    let (scene, visibility) = display?;
    if plane.normal.iter().filter(|&&n| n != 0.).count() == 1 {
        return Some(plane.range(visibility.bounds(scene)?));
    }
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    for item in scene
        .draws()
        .iter()
        .filter(|d| visibility.shows(d.mesh, scene))
    {
        let local = plane.local(item.transform);
        for v in scene.meshes()[item.mesh]
            .vertices()
            .as_chunks::<{ ferritecad_viewport::VERTEX_FLOATS }>()
            .0
        {
            let d = local.distance([v[0], v[1], v[2]].map(f64::from));
            lo = lo.min(d);
            hi = hi.max(d);
        }
    }
    (lo <= hi).then_some([lo, hi])
}

pub(super) fn controls(
    ui: &mut egui::Ui,
    tab: Option<u64>,
    state: &mut Option<SectionView>,
    scene: &workspace::Scene<'_>,
    display: Option<Display<'_>>,
    toggle: bool,
    imported: Option<SectionPlane>,
) {
    let mut centre = toggle;
    let axes = [
        (Source::XY, "XY", [0., 0., 1.]),
        (Source::XZ, "XZ", [0., 1., 0.]),
        (Source::YZ, "YZ", [1., 0., 0.]),
    ];
    if toggle {
        if state.is_some() {
            *state = None;
            return;
        }
        let base = SectionPlane {
            normal: axes[0].2,
            offset: 0.,
        };
        *state = Some(SectionView {
            source: Source::XY,
            base,
            offset_mm: 0.,
            flipped: false,
            missing: false,
        });
    }
    let Some(view) = state else { return };
    let units = scene
        .edit_source
        .map(|s| s.sketch_units)
        .unwrap_or_default()
        .length_unit();
    let scale = units.per_base_unit();
    let mut close = false;
    let lang = ferritecad_ui::Language::from_ui(ui);
    let datum_prefix = ferritecad_ui::Text::new("Datum", "Опорная").get(lang);
    ui.push_id(("section", tab), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.strong(crate::language::tr!(lang, "Section"));
            let datum = |id| {
                scene.edit_source.filter(|_| !view.missing).map_or_else(
                    || datum_prefix.to_owned(),
                    |s| format!("{datum_prefix} · {}", s.object_name(id)),
                )
            };
            let name = match view.source {
                Source::XY => "XY".to_owned(),
                Source::XZ => "XZ".to_owned(),
                Source::YZ => "YZ".to_owned(),
                Source::Datum(id) => datum(id),
                Source::Face { .. } => crate::language::tr!(lang, "Face").to_owned(),
                Source::FixedFace => crate::language::tr!(lang, "STEP face").to_owned(),
            };
            let mut next = None;
            egui::ComboBox::from_id_salt("plane")
                .width(108.)
                .truncate()
                .selected_text(name)
                .show_ui(ui, |ui| {
                    for (source, label, normal) in axes {
                        if ui.selectable_label(view.source == source, label).clicked() {
                            let base = SectionPlane { normal, offset: 0. };
                            centre = true;
                            next = Some((source, base));
                        }
                    }
                    let face =
                        selected(scene.pick).or_else(|| imported.map(|p| (Source::FixedFace, p)));
                    if ui
                        .add_enabled(
                            face.is_some(),
                            egui::Button::new(crate::language::tr!(lang, "Selected face")),
                        )
                        .on_disabled_hover_text(crate::language::tr!(
                            lang,
                            "Select a planar face first"
                        ))
                        .clicked()
                    {
                        next = face;
                    }
                    if let Some(s) = scene.edit_source {
                        for &(id, frame) in &s.datum_planes {
                            if ui
                                .selectable_label(
                                    view.source == Source::Datum(id),
                                    format!("{datum_prefix} · {}", s.object_name(id)),
                                )
                                .clicked()
                            {
                                next = Some((Source::Datum(id), support(frame)));
                            }
                        }
                    }
                });
            if let Some((source, base)) = next {
                *view = SectionView {
                    source,
                    base,
                    offset_mm: 0.,
                    flipped: false,
                    missing: false,
                };
            }
            let extent = span(view.base, display);
            let [lo, hi] = extent.unwrap_or([-1., 1.]);
            let pad = (hi - lo).max(0.001) * 0.07;
            if ui
                .selectable_label(view.flipped, crate::language::tr!(lang, "Flip"))
                .clicked()
            {
                view.flipped = !view.flipped;
            }
            if ui.button(crate::language::tr!(lang, "Centre")).clicked() || centre {
                view.offset_mm = (lo + hi) * 0.5;
            }
            close = ui.button(crate::language::tr!(lang, "Off")).clicked();
            ui.label(crate::language::tr!(lang, "Offset"))
                .on_hover_text(crate::language::tr!(
                    lang,
                    "Numbers only. A view offset does not store a formula."
                ));
            let mut value = ((view.offset_mm / scale) * 1e6).round() / 1e6;
            view.offset_mm = value * scale;
            let focused = ui.ctx().text_edit_focused();
            let response = ui.add(
                egui::Slider::new(&mut value, (lo - pad) / scale..=(hi + pad) / scale)
                    .clamping(egui::SliderClamping::Never)
                    .smart_aim(false)
                    .custom_parser(|s| crate::quantity::number(s, units).ok().map(|n| n / scale))
                    .max_decimals(6)
                    .custom_formatter(|number, _| {
                        format!("{number:.6}")
                            .trim_end_matches('0')
                            .trim_end_matches('.')
                            .to_owned()
                    })
                    .suffix(format!(" {}", units.symbol())),
            );
            if focused && !ui.ctx().text_edit_focused() {
                // Committing a view offset must not also edit the selected
                // feature or submit the open operation below the toolbar.
                ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            }
            if response.changed() && (value * scale).is_finite() {
                view.offset_mm = value * scale;
            }
            if view.missing {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    ferritecad_ui::Text::new(
                        "Plane lost – using last position",
                        "Плоскость потеряна – прежнее положение",
                    )
                    .get(lang),
                );
            }
            if extent.is_some() {
                let (near, far) = if view.flipped {
                    (view.offset_mm - hi, view.offset_mm - lo)
                } else {
                    (lo - view.offset_mm, hi - view.offset_mm)
                };
                if near >= 0. {
                    ui.label(crate::language::tr!(lang, "All cut away – try Centre"));
                } else if far <= 0. {
                    ui.label(crate::language::tr!(lang, "Whole model visible"));
                }
            } else {
                ui.label(crate::language::tr!(lang, "No visible bodies"));
            }
        })
    });
    if close {
        *state = None;
    }
}

type Point = [f64; 3];

/// Retain the visible polygon of a form highlight, before perspective division.
pub(super) fn clip_triangle(
    plane: Option<SectionPlane>,
    p: [Point; 3],
    out: &mut [Point; 4],
) -> usize {
    let Some(plane) = plane else {
        out[..3].copy_from_slice(&p);
        return 3;
    };
    let mut count = 0;
    for [a, b] in [[p[2], p[0]], [p[0], p[1]], [p[1], p[2]]] {
        let inside = plane.distance(b) <= 0.;
        if (plane.distance(a) <= 0.) != inside
            && let Some(pair) = plane.segment(a, b)
        {
            out[count] = pair[usize::from(!inside)];
            count += 1;
        }
        if inside {
            out[count] = b;
            count += 1;
        }
    }
    count
}
