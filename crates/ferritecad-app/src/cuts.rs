// SPDX-License-Identifier: MIT
//! Draft fields over stored geometry; the shared transaction judges Apply.
use crate::feature_facts::{CircularCut, CutChoice, CutExtent, CutParameterChoice};
use crate::operation::{Action, Panel, message};
use crate::sketch_facts::Source as ExtrudeEditSource;
use ferritecad_document::DocumentVersion;
use ferritecad_jobs::EditRequest;
#[cfg(test)]
use ferritecad_types::CadError;
use ferritecad_types::{ObjectId, Result, StableEntityId};
use std::path::{Path, PathBuf};

/// What the form holds, as text, before any of it is a number.
///
/// Text rather than parsed values for the reason every numeric form here keeps
/// text: a half-typed "-" is not a number and must not become one, and it must
/// not enter the history either.
#[derive(Debug, Clone, Default, PartialEq)]
struct Numbers {
    center_x: String,
    center_y: String,
    radius: String,
    depth: String,
    /// The explicit end. Part of the same applied state as the numbers, so one
    /// Apply and one Undo cover it; the depth text is kept while it is unused.
    through_all: bool,
}

#[derive(Debug, Clone)]
enum Subject {
    Add {
        choice: Box<CutChoice>,
        sketch: ObjectId,
        circle: StableEntityId,
        feature: ObjectId,
    },
    /// Boxed: a saved cut carries every identity it keeps, and an enum sized
    /// for it would make the ordinary add draft carry the difference.
    Edit(Box<CutParameterChoice>),
}

impl Subject {
    fn changes(
        &self,
        cut: CircularCut,
        end: ferritecad_document::EndCondition,
        lang: ferritecad_ui::Language,
    ) -> Result<Vec<ferritecad_document::EditChange>> {
        match self {
            Self::Add {
                choice,
                sketch,
                circle,
                feature,
            } => cut.additions_for(
                choice.target.as_ref().expect("form has target"),
                end,
                *sketch,
                *circle,
                *feature,
                lang,
            ),
            Self::Edit(c) => cut.edit(c.saved.as_ref().expect("form has saved cut"), end),
        }
    }
}

#[derive(Debug, Clone)]
struct Draft {
    closed_cut: Option<String>,
    inputs: crate::quantity::Inputs,
    names: ferritecad_document::ObjectLabels,
    body_label: String,
    edit_label: Option<String>,
    source: PathBuf,
    version: DocumentVersion,
    subject: Subject,
    typed: Numbers,
}

#[derive(Debug, Default)]
pub(crate) struct Editor {
    draft: Option<Draft>,
    pending_apply: Option<EditRequest>,
    /// §30I: the new Cut the Add form asked to add to the open document.
    pending_add: Option<EditRequest>,
    can_begin_edit: bool,
    can_apply: bool,
    /// Whether the window's `can_add_cut` allows the Add form's own Add now.
    can_add: bool,
    outcome: crate::sessions::Outcome<String>,
}

pub(crate) fn edit_note(ui: &mut egui::Ui, source: &ExtrudeEditSource, id: ObjectId) {
    let lang = ferritecad_ui::Language::from_ui(ui);
    if let Some(reason) = source
        .cut_features
        .iter()
        .find(|cut| cut.feature == id)
        .and_then(|cut| cut.refusal.as_ref())
    {
        ui.label(reason.as_str(lang));
    }
}

impl Editor {
    pub(crate) fn active(&self) -> bool {
        self.draft.is_some()
    }
    pub(crate) fn dismiss(&mut self) {
        let availability = (self.can_begin_edit, self.can_apply);
        let add = self.can_add;
        *self = Self::default();
        self.set_session(availability.0, availability.1);
        self.can_add = add;
    }

    pub(crate) fn editing_saved(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|d| matches!(d.subject, Subject::Edit(_)))
    }
    pub(crate) fn set_session(&mut self, can_begin: bool, can_apply: bool) {
        self.can_begin_edit = can_begin;
        self.can_apply = can_apply;
    }
    pub(crate) fn session(&self) -> (bool, bool) {
        (self.can_begin_edit, self.can_apply)
    }
    pub(crate) fn set_outcome(&mut self, outcome: crate::sessions::Outcome<&str>) {
        self.outcome = outcome.saved();
    }
    pub(crate) fn take_apply_request(&mut self) -> Option<EditRequest> {
        self.pending_apply.take()
    }
    /// §30I: the Add form is open (not the edit of a saved Cut).
    pub(crate) fn adding(&self) -> bool {
        self.draft
            .as_ref()
            .is_some_and(|d| matches!(d.subject, Subject::Add { .. }))
    }
    /// What the window's `can_add_cut` says, each frame.
    pub(crate) fn set_add(&mut self, can_add: bool) {
        self.can_add = can_add;
    }
    pub(crate) fn add_session(&self) -> bool {
        self.can_add
    }
    /// §30I: the new Cut the user asked to add to the open document.
    pub(crate) fn take_add_request(&mut self) -> Option<EditRequest> {
        self.pending_add.take()
    }

    pub(crate) fn begin(
        &mut self,
        path: &Path,
        source: &ExtrudeEditSource,
        body: ObjectId,
    ) -> bool {
        let Some(choice) = source
            .cut_bodies
            .iter()
            .find(|c| c.body == body && c.refusal.is_none())
        else {
            return false;
        };
        self.open(
            path,
            source,
            body,
            Subject::Add {
                choice: Box::new(choice.clone()),
                sketch: ObjectId::new(),
                circle: StableEntityId::new(),
                feature: ObjectId::new(),
            },
            Numbers::default(),
        )
    }

    /// Begin changing the numbers of one saved cut.
    ///
    /// The form opens on what the document stores, so the first thing it shows
    /// is the cut as it is rather than an empty box beside the word "Depth".
    pub(crate) fn begin_edit(
        &mut self,
        path: &Path,
        source: &ExtrudeEditSource,
        feature: ObjectId,
    ) -> bool {
        let Some(choice) = source
            .cut_features
            .iter()
            .find(|c| c.feature == feature && c.refusal.is_none())
        else {
            return false;
        };
        let Some(saved) = &choice.saved else {
            return false;
        };
        let unit = source.sketch_units.length_unit();
        let typed = Numbers {
            center_x: crate::quantity::shown(saved.center_mm[0], unit),
            center_y: crate::quantity::shown(saved.center_mm[1], unit),
            radius: crate::quantity::shown(saved.radius_mm, unit),
            depth: match &saved.cut.end_condition {
                ferritecad_document::EndCondition::Blind { distance } => {
                    crate::quantity::text(distance, unit)
                }
                _ => String::new(),
            },
            through_all: saved.extent == CutExtent::ThroughAll,
        };
        self.open(
            path,
            source,
            saved.body,
            Subject::Edit(Box::new(choice.clone())),
            typed,
        )
    }

    fn open(
        &mut self,
        path: &Path,
        source: &ExtrudeEditSource,
        body: ObjectId,
        subject: Subject,
        typed: Numbers,
    ) -> bool {
        if self.active() || source.refusal.is_some() {
            return false;
        }
        self.draft = Some(Draft {
            closed_cut: match &subject {
                Subject::Edit(choice) if source.closed_cuts.contains(&choice.feature) => {
                    Some(source.object_name(choice.feature).to_owned())
                }
                _ => None,
            },
            inputs: source.inputs(),
            names: source.model_tree.labels.clone(),
            source: path.to_path_buf(),
            version: source.version,
            body_label: source.object_name(body).to_owned(),
            edit_label: match &subject {
                Subject::Edit(choice) => Some(source.object_name(choice.feature).to_owned()),
                Subject::Add { .. } => None,
            },
            subject,
            typed,
        });
        true
    }

    pub(crate) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        running: bool,
        preview: &mut crate::sketch::Preview,
    ) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        let Some(shown) = draft.subject.shown() else {
            return;
        };
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        let editing = shown.editing.is_some();
        let title = if editing {
            tr!(lang, "Edit circular cut")
        } else {
            tr!(lang, "Add circular cut")
        };
        let unit = draft.inputs.length();
        let panel = Panel::fields(ui, title, running, |ui| {
            ui.label(crate::language::phrases::body_target(
                lang,
                &draft.body_label,
            ));
            ui.small(match lang {
                ferritecad_ui::Language::English => format!(
                    "Part {}, {} tall",
                    part_outline(&shown.boundary, lang),
                    draft.inputs.units.length(shown.height_mm)
                ),
                ferritecad_ui::Language::Russian => format!(
                    "Деталь: {}, высота {}",
                    part_outline(&shown.boundary, lang),
                    draft.inputs.units.length(shown.height_mm)
                ),
            });
            ui.small(tr!(lang, "Centre and radius take numbers only."));
            for (salt, label, field) in [
                (
                    "cut-center-x",
                    format!("{} ({unit}):", tr!(lang, "Centre X")),
                    &mut draft.typed.center_x,
                ),
                (
                    "cut-center-y",
                    format!("{} ({unit}):", tr!(lang, "Centre Y")),
                    &mut draft.typed.center_y,
                ),
                (
                    "cut-radius",
                    format!("{} ({unit}):", tr!(lang, "Radius")),
                    &mut draft.typed.radius,
                ),
            ] {
                ui.horizontal(|ui| {
                    ui.label(&label);
                    ui.add(ferritecad_ui::number(
                        egui::TextEdit::singleline(field)
                            .id_salt(salt)
                            .desired_width(86.),
                    ));
                });
            }
            ui.horizontal(|ui| {
                ui.label(format!("{}:", tr!(lang, "End")));
                ui.radio_value(
                    &mut draft.typed.through_all,
                    false,
                    tr!(lang, "Blind depth"),
                );
                ui.radio_value(&mut draft.typed.through_all, true, tr!(lang, "Through all"));
            });
            ui.horizontal(|ui| {
                ui.label(format!("{} ({unit}):", tr!(lang, "Depth")));
                ui.add_enabled(
                    !draft.typed.through_all,
                    egui::TextEdit::singleline(&mut draft.typed.depth)
                        .id_salt("cut-depth")
                        .desired_width(86.),
                );
            });
            if draft.typed.through_all {
                ui.small(tr!(
                    lang,
                    "Through all has no depth: its length follows the target along the sketch normal at every rebuild."
                ));
            }

            ui.collapsing(tr!(lang, "Cut details"), |ui| {
                ui.label(tr!(
                    lang,
                    "The tool starts on the base XY plane and cuts along its normal (+Z)."
                ));
                crate::references::link(
                    ui,
                    draft.names.get(shown.plane),
                    ferritecad_document::DatumReference::Plane {
                        object: shown.plane,
                    },
                    false,
                );
                ui.small(match lang {
                    ferritecad_ui::Language::English => {
                        format!("Modifies {}", draft.names.get(shown.modifies))
                    }
                    ferritecad_ui::Language::Russian => {
                        format!("Изменяет: {}", draft.names.get(shown.modifies))
                    }
                });
                ui.collapsing(tr!(lang, "Identifiers"), |ui| {
                    ui.monospace(shown.plane.to_string());
                    ui.monospace(shown.modifies.to_string());
                    if let Some(editing) = &shown.editing {
                        ui.monospace(editing.feature.to_string());
                        ui.monospace(editing.tool_sketch.to_string());
                        ui.monospace(editing.tool_curve.to_string());
                    }
                });
                match &shown.editing {
                    None => {
                        ui.label(tr!(
                            lang,
                            "A Blind depth equal to the part's height cuts through it; less leaves a pocket opening on the base side. Through all stays through whatever height the part is later given."
                        ));
                    }
                    Some(editing) => {
                        ui.label(draft.edit_label.as_deref().expect("saved cut"));
                        if let Some(name) = &draft.closed_cut {
                            ui.colored_label(
                                ui.visuals().warn_fg_color,
                                crate::language::phrases::closed_cut_warning(lang, name),
                            );
                        }
                        let floor = if editing.leaves_a_floor {
                            tr!(lang, "a pocket with a floor")
                        } else {
                            tr!(lang, "a hole through the part")
                        };
                        let x = crate::quantity::shown(editing.center_mm[0], unit);
                        let y = crate::quantity::shown(editing.center_mm[1], unit);
                        let r = crate::quantity::shown(editing.radius_mm, unit);
                        let extent = describe(editing.extent, draft.inputs.units, lang);
                        ui.small(match lang {
                            ferritecad_ui::Language::English => {
                                format!("Saved: circle ({x}, {y}) r{r} {extent} – {floor}")
                            }
                            ferritecad_ui::Language::Russian => {
                                format!("Сохранено: окружность ({x}, {y}) r{r}, {extent} – {floor}")
                            }
                        });
                    }
                }
            });
        });
        let old = match &draft.subject {
            Subject::Edit(c) => c.saved.as_ref(),
            _ => None,
        };
        let parsed = numbers(&draft.typed, &draft.inputs, old);
        let differs = old.is_none_or(|prior| {
            parsed.as_ref().is_ok_and(|(cut, end)| {
                cut.center_mm != prior.center_mm
                    || cut.radius_mm != prior.radius_mm
                    || *end != prior.cut.end_condition
            })
        });
        let valid = parsed.and_then(|(cut, end)| draft.subject.changes(cut, end, lang));
        let allowed = if editing {
            self.can_apply
        } else {
            self.can_add
        };
        let action = panel.finish(
            ui,
            preview,
            draft.version,
            &valid,
            allowed && differs && valid.is_ok(),
            |ui| {
                if let Err(error) = &valid {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        crate::language::messages::diagnostic(
                            ferritecad_ui::Language::from_ui(ui),
                            &draft.inputs.units.error(error),
                        )
                        .as_ref(),
                    );
                } else if !differs {
                    ui.small(tr!(
                        lang,
                        "These are the stored numbers and end: there is nothing to apply."
                    ));
                }
                message(ui, None, Some(&self.outcome));
            },
        );
        match action {
            Action::Apply => {
                let request = EditRequest {
                    source: draft.source.clone(),
                    expected: draft.version,
                    changes: valid.expect("validated fields"),
                    destination: PathBuf::new(),
                };
                if editing {
                    self.pending_apply = Some(request);
                } else {
                    self.pending_add = Some(request);
                }
            }
            Action::Cancel => self.dismiss(),
            Action::None => {}
        }
    }
}

/// The part as the catalogue read it. A rectangle is named by its size; any
/// other outline by its Lines and area, with the box around it named as
/// bounds and never as the part.
pub(crate) fn part_outline(boundary: &[[f64; 2]], lang: ferritecad_ui::Language) -> String {
    match lang {
        ferritecad_ui::Language::English => format!("stored outline of {} Lines", boundary.len()),
        ferritecad_ui::Language::Russian => {
            let n = boundary.len();
            let word = match ferritecad_ui::plural_ru(n as u64) {
                ferritecad_ui::PluralRu::One => "отрезка",
                ferritecad_ui::PluralRu::Few | ferritecad_ui::PluralRu::Many => "отрезков",
            };
            format!("сохранённый контур из {n} {word}")
        }
    }
}

/// What the open form says about the part, whichever operation it is for.
///
/// Read out of the catalogue the accepted reading produced, never assumed and
/// never recomputed here.
#[derive(Debug, Clone)]
struct Shown {
    plane: ObjectId,
    boundary: Vec<[f64; 2]>,
    height_mm: f64,
    /// The feature whose result the operation changes.
    modifies: ObjectId,
    editing: Option<Editing>,
}

/// The saved cut a form is changing, and what it is today.
#[derive(Debug, Clone)]
struct Editing {
    feature: ObjectId,
    tool_sketch: ObjectId,
    tool_curve: StableEntityId,
    center_mm: [f64; 2],
    radius_mm: f64,
    extent: CutExtent,
    leaves_a_floor: bool,
}

impl Subject {
    fn shown(&self) -> Option<Shown> {
        match self {
            Self::Add { choice, .. } => {
                let target = choice.target.as_ref()?;
                Some(Shown {
                    plane: target.plane,
                    boundary: target.boundary.clone(),
                    height_mm: target.height_mm,
                    modifies: target.shown_feature,
                    editing: None,
                })
            }
            Self::Edit(choice) => {
                let saved = choice.saved.as_ref()?;
                Some(Shown {
                    plane: saved.plane,
                    boundary: saved.boundary.clone(),
                    height_mm: saved.height_mm,
                    modifies: saved.previous_feature,
                    editing: Some(Editing {
                        feature: saved.feature,
                        tool_sketch: saved.tool_sketch,
                        tool_curve: saved.tool_curve,
                        center_mm: saved.center_mm,
                        radius_mm: saved.radius_mm,
                        extent: saved.extent,
                        leaves_a_floor: saved
                            .extent
                            .blind_depth_mm()
                            .is_some_and(|d| d < saved.height_mm),
                    }),
                })
            }
        }
    }
}

/// How a form names one Cut's end: a depth, or through all.
fn describe(
    extent: CutExtent,
    units: ferritecad_document::SketchUnits,
    lang: ferritecad_ui::Language,
) -> String {
    match (lang, extent) {
        (ferritecad_ui::Language::English, CutExtent::Blind { depth_mm }) => {
            format!("cut {} deep", units.length(depth_mm))
        }
        (ferritecad_ui::Language::English, CutExtent::ThroughAll) => "cut through all".to_owned(),
        (ferritecad_ui::Language::Russian, CutExtent::Blind { depth_mm }) => {
            format!("вырез глубиной {}", units.length(depth_mm))
        }
        (ferritecad_ui::Language::Russian, CutExtent::ThroughAll) => "сквозной вырез".to_owned(),
    }
}

/// The boxes and the end as one request, or the first reason they are not one.
///
/// Parsed here and judged nowhere else: what a number that parses may be is the
/// document's rule, asked through `validate_cut`. The depth box is not read at
/// all for Through all, so text left in it can neither refuse nor leak in.
fn numbers(
    typed: &Numbers,
    inputs: &crate::quantity::Inputs,
    saved: Option<&crate::feature_facts::SavedCut>,
) -> Result<(CircularCut, ferritecad_document::EndCondition)> {
    use ferritecad_document::EndCondition;
    let unit = inputs.length();
    let read = |text: &str, old: Option<f64>| {
        if let Some(v) = old
            && crate::quantity::shown(v, unit) == text
        {
            return Ok(v);
        }
        crate::quantity::number(text, unit)
    };
    let end = if typed.through_all {
        EndCondition::ThroughAll
    } else {
        let old = match saved.map(|s| &s.cut.end_condition) {
            Some(EndCondition::Blind { distance }) => Some(distance),
            _ => None,
        };
        EndCondition::Blind {
            distance: inputs.value(&typed.depth, unit, old)?,
        }
    };
    Ok((
        CircularCut {
            center_mm: [
                read(&typed.center_x, saved.map(|s| s.center_mm[0]))?,
                read(&typed.center_y, saved.map(|s| s.center_mm[1]))?,
            ],
            radius_mm: read(&typed.radius, saved.map(|s| s.radius_mm))?,
            #[cfg(test)]
            extent: if let EndCondition::Blind { distance } = &end {
                CutExtent::Blind {
                    depth_mm: distance.value(),
                }
            } else {
                CutExtent::ThroughAll
            },
        },
        end,
    ))
}
#[cfg(test)]
#[allow(clippy::panic)]
pub(crate) mod tests {
    pub(crate) mod add_session;
    pub(crate) mod session_apply;
    use super::*;
    use ferritecad_document::Document;
    use ferritecad_kernel::OperationContext;

    /// One frame, with its texture delta cleared.
    ///
    /// Always through here: `epaint` refuses a second delta that is never
    /// consumed, so a helper that ran the context directly would fail inside
    /// the library rather than in the test it belongs to.
    fn run(
        ctx: &egui::Context,
        e: &mut Editor,
        events: Vec<egui::Event>,
        running: bool,
    ) -> egui::FullOutput {
        let mut o = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(988., 768.),
                )),
                events,
                ..Default::default()
            },
            |ui| e.draw(ui, running, &mut Default::default()),
        );
        o.textures_delta.clear();
        o
    }
    pub(crate) fn frame(ctx: &egui::Context, e: &mut Editor, running: bool) -> egui::FullOutput {
        run(ctx, e, Vec::new(), running)
    }
    fn click_at(ctx: &egui::Context, e: &mut Editor, at: egui::Pos2) {
        run(ctx, e, vec![egui::Event::PointerMoved(at)], false);
        for pressed in [true, false] {
            run(
                ctx,
                e,
                vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                }],
                false,
            );
        }
    }
    pub(crate) fn click(ctx: &egui::Context, e: &mut Editor, label: &str) {
        let out = frame(ctx, e, false);
        let at = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text().starts_with(label) => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("not painted: {label}"));
        click_at(ctx, e, at);
    }
    fn painted(out: &egui::FullOutput, label: &str) -> bool {
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.text().contains(label)))
    }
    pub(crate) fn enter_field(ctx: &egui::Context, e: &mut Editor, label: &str, value: &str) {
        let out = frame(ctx, e, false);
        let at = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                egui::Shape::Text(t) if t.galley.text() == label => {
                    let r = t.visual_bounding_rect();
                    Some(egui::pos2(r.right() + 40., r.center().y))
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("input label: {label}"));
        click_at(ctx, e, at);
        run(
            ctx,
            e,
            vec![
                egui::Event::Key {
                    key: egui::Key::A,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::COMMAND,
                },
                egui::Event::Key {
                    key: egui::Key::Backspace,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Default::default(),
                },
                egui::Event::Text(value.into()),
            ],
            false,
        );
    }

    fn fill(ctx: &egui::Context, e: &mut Editor, x: &str, y: &str, r: &str, depth: &str) {
        enter_field(ctx, e, "Centre X (mm):", x);
        enter_field(ctx, e, "Centre Y (mm):", y);
        enter_field(ctx, e, "Radius (mm):", r);
        enter_field(ctx, e, "Depth (mm):", depth);
    }
}
