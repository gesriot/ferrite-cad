// SPDX-License-Identifier: MIT
//! CPU phases of the interface, on either side of the window's model pass.
use super::*;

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
    let (definitions, chosen_row) = scene.view(&words.identities, snapshot);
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
    let repeated: Vec<Vec<ferritecad_ui::RedundantExplanation<'_>>> =
        solve_words.iter().map(SolveWords::repeated).collect();
    let solves = solved_sketches(&solve_words, &repeated);
    let described = inspected(
        &scene.selection,
        &scene.catalogue,
        &words.identities,
        &face_names,
        &edge_names,
        &vertex_names,
        snapshot,
    );

    frame(workspace::Scene {
        document: scene.document.as_deref(),
        edit_source: scene.edit_source.as_ref(),
        definitions: &definitions,
        chosen_row,
        offers: &offers,
        described,
        solves: &solves,
    })
}

/// The viewport state used by layout to place the model and the sketch overlay.
pub(super) struct Viewport<'a> {
    pub size: (u32, u32),
    pub input: &'a mut ViewportInput,
    pub ready: &'a mut bool,
    pub visibility: &'a Visibility,
    pub snapshot: &'a RenderSnapshot,
}

pub(super) fn layout(
    egui: &egui::Context,
    raw_input: egui::RawInput,
    mut view: workspace::View<'_>,
    viewport: Viewport<'_>,
) -> (egui::FullOutput, workspace::Answers, Result<()>) {
    let Viewport {
        size: surface_size,
        input,
        ready: viewport_ready,
        visibility,
        snapshot,
    } = viewport;
    let mut answers = workspace::Answers::default();
    let mut placement = Ok(());
    let output = egui.run_ui(raw_input, |ui| {
        // The panels return what was asked for and apply nothing. What a
        // request means to the camera is the reducer's, and having one
        // place for that is what stops a button and a keystroke drifting
        // apart.
        answers = workspace::compose(ui, &mut view);
        let region =
            workspace::region_of(answers.central, ui.ctx().pixels_per_point(), surface_size);
        placement =
            workspace::place_view(input, region, visibility.bounds(snapshot), viewport_ready);
        if placement.is_ok() {
            view.sections
                .sketch
                .viewport
                .paint(ui.ctx(), input.camera(), region);
        }
    });

    (output, answers, placement)
}

#[cfg(test)]
pub(crate) mod tests;
