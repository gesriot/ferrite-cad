// SPDX-License-Identifier: MIT
//! CPU phases of the interface, on either side of the window's model pass.
use super::*;

mod axes;
mod motion;
mod origin;

#[derive(Clone, Copy)]
enum Hit {
    Button(egui::Rect),
    Plane(egui::Pos2, egui::Vec2, egui::Vec2),
}

impl Hit {
    fn contains(self, point: egui::Pos2) -> bool {
        match self {
            Self::Button(rect) => rect.contains(point),
            Self::Plane(origin, a, b) => {
                let v = point - origin;
                let det = a.x * b.y - a.y * b.x;
                (0.0..=1.).contains(&((v.x * b.y - v.y * b.x) / det))
                    && (0.0..=1.).contains(&((a.x * v.y - a.y * v.x) / det))
            }
        }
    }
}

fn overlay_id() -> egui::Id {
    egui::Id::new("viewport controls")
}

fn overlay(ctx: &egui::Context, hit: Hit) {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<Hit>>(overlay_id())
            .push(hit)
    });
}

pub(super) fn over_control(ctx: &egui::Context, point: egui::Pos2) -> bool {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Vec<Hit>>(overlay_id())
            .iter()
            .any(|hit| hit.contains(point))
    })
}

fn control(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    id: &'static str,
    label: &'static str,
) -> egui::Response {
    overlay(ui.ctx(), Hit::Button(rect));
    #[cfg(test)]
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui::Id::new(("view control", id)), rect));
    let button = ui.interact(rect, ui.id().with(id), egui::Sense::click());
    button.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    button
}

pub(super) fn arrow_hit(ctx: &egui::Context, rect: egui::Rect) {
    overlay(ctx, Hit::Button(rect));
}

pub(super) fn clip(ctx: &egui::Context, region: ferritecad_viewport::PixelRect) -> egui::Rect {
    let scale = ctx.pixels_per_point();
    egui::Rect::from_min_size(
        egui::pos2(region.x() as f32, region.y() as f32) / scale,
        egui::vec2(region.width() as f32, region.height() as f32) / scale,
    )
}

pub(crate) use axes::indicator_bounds;

/// Keep the owned words and the rows borrowing them alive throughout the frame.
pub(super) fn prepare<P, R>(
    scene: &LiveScene<P>,
    snapshot: &RenderSnapshot,
    frame: impl FnOnce(workspace::Scene<'_>) -> R,
) -> R {
    // What each definition is, and what the document calls the chosen
    // face if one is chosen, in the words a panel is allowed to use. Owned
    // because `Selected` borrows them and they must outlive the frame.
    let words = words_of(&scene.selection, &scene.catalogue, snapshot);
    let face_names: Vec<ferritecad_ui::TopologyName<'_>> =
        words.faces.iter().map(topology_name).collect();
    let edge_names: Vec<ferritecad_ui::TopologyName<'_>> =
        words.edges.iter().map(topology_name).collect();
    let vertex_names: Vec<ferritecad_ui::TopologyName<'_>> =
        words.vertices.iter().map(topology_name).collect();
    // One answer for both sides of the choice: the row a list marks and
    // the facts an inspector shows come from the same resolution.
    let (mut definitions, chosen_row) = scene.view(&words.identities, snapshot);
    if let Some(source) = &scene.edit_source {
        for (row, entry) in definitions.iter_mut().zip(&scene.catalogue) {
            if let (Selected::Body { name, .. }, SceneItem::Body(id)) = (row, &entry.item) {
                *name = Some(source.object_name(*id));
            }
        }
    }
    // What each row can offer about whether it is drawn, and which rows
    // are not being drawn: one answer, read from the same visibility the
    // renderer reads, so a row marked hidden and a definition missing from
    // the picture cannot be two different sets.
    let offers = rows_visibility(&scene.visibility, snapshot);
    // What the solve of each constrained sketch of this document found
    // out, in the words a panel may use. Built from what the load carried
    // and from nothing else: no solver is asked, and the document is not
    // opened again.
    let solve_words = solve_words_of(&scene.sketch_solves);
    let solves = solved_sketches(&solve_words);
    let described = inspect(
        &scene.selection,
        chosen_row.and_then(|i| definitions.get(i).copied()),
        &face_names,
        &edge_names,
        &vertex_names,
    );

    let mut pick = commands::bar::Pick::read(&scene.selection, &scene.catalogue, snapshot);
    if matches!(pick, commands::bar::Pick::Other)
        && let Some(asm) = scene.edit_source.as_ref().and_then(|s| s.assembly.as_ref())
        && let Some(definition) = scene.selection.owning_definition(snapshot)
        && let Some(component) = snapshot
            .draws()
            .iter()
            .enumerate()
            .find_map(|(index, draw)| {
                if draw.mesh != definition {
                    return None;
                }
                let id = scene.faces.occurrence(index, snapshot)?;
                asm.component(asm.instance(id)?.component)
            })
    {
        pick = commands::bar::Pick::Linked(&component.source);
    }
    frame(workspace::Scene {
        document: scene.document.as_deref(),
        sketches: Some(&scene.sketches),
        pick,
        edit_source: scene.edit_source.as_ref(),
        definitions: &definitions,
        chosen_row,
        offers: &offers,
        selection_names: match &scene.selection {
            Selection::Face(s) => s.meanings(),
            Selection::Edge(s) => s.meanings(),
            Selection::Vertex(s) => s.meanings(),
            _ => &[],
        },
        described,
        solves: &solves,
    })
}

/// The viewport state used by layout to place the model and the sketch overlay.
pub(super) struct Viewport<'a> {
    pub drawing: Option<&'a mut exports::drawing::Form>,
    pub size: (u32, u32),
    pub hovered: Hovered,
    pub input: &'a mut ViewportInput,
    pub ready: &'a mut bool,
    pub visibility: &'a Visibility,
    pub snapshot: &'a RenderSnapshot,
    pub preview: Option<crate::section::Display<'a>>,
}

pub(super) fn layout(
    egui: &egui::Context,
    raw_input: egui::RawInput,
    mut view: workspace::View<'_>,
    viewport: Viewport<'_>,
) -> (egui::FullOutput, workspace::Answers, Result<()>) {
    let Viewport {
        mut drawing,
        size: surface_size,
        hovered,
        input,
        ready: viewport_ready,
        visibility,
        snapshot,
        preview,
    } = viewport;
    let mut answers = workspace::Answers::default();
    let mut placement = Ok(());
    let output = egui.run_ui(raw_input, |ui| {
        // The panels return what was asked for and apply nothing. What a
        // request means to the camera is the reducer's, and having one
        // place for that is what stops a button and a keystroke drifting
        // apart.
        ui.ctx()
            .data_mut(|d| d.get_temp_mut_or_default::<Vec<Hit>>(overlay_id()).clear());
        references::clear(ui.ctx());
        let bounds = visibility.bounds(snapshot);
        let start = view.start_page();
        answers = workspace::compose_view(
            ui,
            &mut view,
            &mut input.section,
            Some(preview.unwrap_or((snapshot, visibility))),
            drawing.as_deref_mut(),
        );
        if view.sections.sketch.sheet.active && answers.central == egui::Rect::NOTHING {
            // The previous model rectangle must not accept picks through the sheet.
            input.set_region(ferritecad_viewport::PixelRect::new(0, 0, 0, 0));
            return;
        }
        if let Err(reason) = view
            .sections
            .sketch
            .step
            .offer(egui, view.scene.edit_source)
        {
            answers.chosen.tool_refusal = Some(reason);
        }
        let region =
            workspace::region_of(answers.central, ui.ctx().pixels_per_point(), surface_size);
        placement = workspace::place_view(input, region, bounds, viewport_ready);
        if placement.is_ok() && !region.is_empty() && snapshot.bounds().is_none() {
            placement = view.sections.sketch.sweeps.fit_inputs(input);
            if placement.is_ok() {
                placement = view.sections.sketch.pipe.fit(input);
            }
        }
        if placement.is_ok() && !start {
            placement =
                references::focus(ui.ctx(), &view.scene, input, region, snapshot, visibility);
        }
        if placement.is_ok() && !start {
            if !view.sections.sketch.viewport.active()
                && let Some((_, nav)) = &view.sections.model
            {
                view.sections.sketch.paint_planes(
                    ui.ctx(),
                    input.camera(),
                    region,
                    bounds,
                    &view.scene,
                    nav,
                );
            }
            if !view.sections.sketch.viewport.active()
                && !view.sections.creating
                && !view.sections.sketch.preview.whole
                && !view.sections.sketch.sweeps.choosing_path()
                && (preview.is_none() || view.sections.sketch.picker().is_some())
            {
                view.sections.sketch.other.show(
                    ui.ctx(),
                    input.camera(),
                    region,
                    snapshot,
                    visibility,
                    input.section.map(|v| v.plane()),
                );
            }
            view.sections.sketch.assembly.arrows(ui, &view.scene, input);
            let sketch = &view.sections.sketch;
            answers.ghost = sketch
                .split
                .ghost(&sketch.preview.feedback, answers.preview.as_ref());
            view.sections.sketch.combine.paint(
                ui.ctx(),
                input.camera(),
                region,
                snapshot,
                visibility,
                input.section.map(|view| view.plane()),
            );
            view.sections.sketch.chains.paint(
                ui.ctx(),
                input.camera(),
                region,
                snapshot,
                visibility,
                input.section.map(|v| v.plane()),
            );
            let fillet = view.sections.sketch.fillets.active();
            if let Some(picker) = view.sections.sketch.picker() {
                if fillet && let Some((shown, mask)) = preview {
                    picker.paint_rounds(
                        ui.ctx(),
                        input.camera(),
                        region,
                        shown,
                        mask,
                        input.section.map(|v| v.plane()),
                    );
                } else {
                    picker.paint(
                        ui.ctx(),
                        input.camera(),
                        region,
                        snapshot,
                        visibility,
                        input.section.map(|view| view.plane()),
                    );
                }
            }
            if !view.sections.sketch.preview.whole {
                view.sections
                    .sketch
                    .pipe
                    .paint(ui.ctx(), input.camera(), region);
            }
            answers.translation = view.sections.sketch.paint_sizes(
                ui.ctx(),
                crate::size_handles::View {
                    camera: input.camera(),
                    region,
                    scene: &view.scene,
                    input: (snapshot, visibility),
                    preview,
                    request: answers.preview.as_ref(),
                },
            );
            view.sections
                .sketch
                .sweeps
                .paint(ui.ctx(), input.camera(), region);
            if !view.sections.sketch.viewport.active()
                && let Some((_, nav)) = &view.sections.model
                && let Some(m) = &nav.dimension
            {
                crate::dimension::paint(ui.ctx(), input.camera(), region, m);
            }
            view.sections.sketch.paint_target(
                ui.ctx(),
                input.camera(),
                region,
                &view.scene,
                hovered,
            );
            if view.sections.sketch.viewport.active()
                || drawing.is_some()
                || view.sections.closing_form
                || view.sections.model_confirmation.is_some()
            {
                axes::paint(ui.ctx(), input.camera(), region);
            } else {
                axes::controls(
                    ui,
                    input,
                    region,
                    view.sections.forms_scope,
                    snapshot.bounds().is_some(),
                    theme::unit(view.scene.edit_source),
                );
                origin::show(ui, &mut view, input.camera(), clip(ui.ctx(), region));
            }
            view.sections
                .sketch
                .viewport
                .paint(ui.ctx(), input.camera(), region);
        }
    });

    (output, answers, placement)
}

/// Paint the interface over the submitted model pass, then retire its textures.
pub(super) fn paint(
    egui_renderer: &mut egui_wgpu::Renderer,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    view: &wgpu::TextureView,
    descriptor: &egui_wgpu::ScreenDescriptor,
    primitives: &[egui::ClippedPrimitive],
    textures: &mut egui::TexturesDelta,
) {
    upload_textures(textures, |id, delta| {
        egui_renderer.update_texture(device, queue, id, delta);
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("ferritecad interface"),
    });
    egui_renderer.update_buffers(device, queue, &mut encoder, primitives, descriptor);
    {
        let mut pass = encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("ferritecad interface pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    // Load, never clear: the model is already in there.
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            })
            .forget_lifetime();
        egui_renderer.render(&mut pass, primitives, descriptor);
    }
    queue.submit(Some(encoder.finish()));

    free_textures(textures, |id| egui_renderer.free_texture(id));
}

/// What the read-only inspector shows about what is chosen.
///
/// One resolution for both halves of the interface: the row a list marks and
/// the facts shown beside it come from the same selection, so they cannot
/// describe different things. A chosen face, edge or vertex is described as
/// that exact kind; a definition is described as the definition it is.
pub(super) fn inspect<'a>(
    selection: &Selection,
    row: Option<Selected<'a>>,
    faces: &'a [ferritecad_ui::TopologyName<'a>],
    edges: &'a [ferritecad_ui::TopologyName<'a>],
    vertices: &'a [ferritecad_ui::TopologyName<'a>],
) -> Option<Selected<'a>> {
    let described = row?;
    match (selection, described) {
        (Selection::Face(_), Selected::Body { name, object }) => Some(Selected::Face {
            name,
            object,
            names: faces,
        }),
        // An edge, on the same terms and for the same reason: only a native
        // body has durable edge names, so an edge of an imported definition is
        // never chosen as an edge and never reaches here.
        (Selection::Edge(_), Selected::Body { name, object }) => Some(Selected::Edge {
            name,
            object,
            names: edges,
        }),
        // A corner, on the same terms and for the same reason: only a native
        // body has durable corner names, so a corner of an imported definition
        // is never chosen as a corner and never reaches here.
        (Selection::Vertex(_), Selected::Body { name, object }) => Some(Selected::Vertex {
            name,
            object,
            names: vertices,
        }),
        // An imported definition has no durable face names, so a face of one
        // is never chosen as a face and never reaches here.
        (_, described) => Some(described),
    }
}

#[cfg(test)]
pub(crate) mod tests;
