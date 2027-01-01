// SPDX-License-Identifier: MIT
//! Keep a disposable edit in the draft. Only Finish submits a document request.
use super::{Draft, Tool, prediction};
use ferritecad_document::{EditChange, Point2, Sketch, SketchGeometry};
use ferritecad_types::{ObjectId, StableEntityId, Tolerance};
use std::sync::Arc;

impl Draft {
    pub(super) fn stored_drawing(
        &self,
        drawing: &Sketch,
        solve: impl FnMut(&Sketch) -> Result<Option<Sketch>, String>,
    ) -> Result<Sketch, String> {
        let base = self.state.cut.as_deref().or(self.original.as_ref());
        prediction::checked_seed(base, drawing, self.lang, solve).map(|(seed, _)| seed)
    }

    pub(super) fn edit_at(
        &mut self,
        curve: StableEntityId,
        at: Point2,
        click: bool,
    ) -> Result<Option<SketchGeometry>, String> {
        let sketch = self.sketch;
        let eps = Tolerance::default().linear();
        if self
            .state
            .curves
            .iter()
            .any(|c| c.id == curve && matches!(c.geometry, SketchGeometry::Spline { .. }))
        {
            return Err(crate::language::phrases::curve_tool_cannot_use_spline(
                self.lang,
                self.tool.label(self.lang),
            ));
        }
        let (point, end) = self
            .state
            .curves
            .iter()
            .find(|c| c.id == curve)
            .and_then(|c| c.geometry.curve_pick(at, eps))
            .ok_or_else(|| {
                crate::language::tr!(self.lang, "Choose a nondegenerate line, circle or arc.")
            })?;
        let edit = match self.tool {
            Tool::Trim => EditChange::TrimCurve {
                sketch,
                curve,
                point,
            },
            Tool::Extend => EditChange::ExtendCurve {
                sketch,
                curve,
                end: end.ok_or_else(|| {
                    crate::language::tr!(self.lang, "Choose the start or end of a line or arc.")
                })?,
            },
            _ => unreachable!("only Trim and Extend edit a curve at the pointer"),
        };
        if !click {
            return edit
                .curve_highlight(&self.state.curves, &self.state.constraints, eps)
                .map(Some)
                .map_err(|e| e.to_string());
        }
        self.apply_curve(edit)?;
        Ok(None)
    }

    pub(super) fn apply_curve(&mut self, edit: EditChange) -> Result<(), String> {
        self.apply_with_length(edit, None)
    }
    pub(super) fn apply_with_length(
        &mut self,
        edit: EditChange,
        expression: Option<ferritecad_document::Expression>,
    ) -> Result<(), String> {
        if self.defer(self.state.curves.len(), self.state.constraints.len() + 1) {
            self.edit_later(move |copy| {
                if let Err(message) = copy.apply_with_length(edit, expression) {
                    copy.message = message;
                }
            });
            return Ok(());
        }
        let sketch = self.sketch;
        let eps = Tolerance::default().linear();
        let drawing = Sketch {
            plane: self.planes[self.plane].id,
            curves: self.state.curves.clone(),
            constraints: self.state.constraints.clone(),
        };
        let units = self.units;
        // Prediction also serves Finish, whose errors are plain text.
        // Keep the solver diagnosis for an interactive refusal.
        let mut refusal = None;
        let seed = self.stored_drawing(&drawing, |s| {
            self.solve(s)
                .map(|result| result.map(|(answer, _)| answer))
                .map_err(|error| {
                    let message = units.error(&error);
                    refusal = Some((error, message.clone()));
                    message
                })
        });
        if let Some((error, message)) = refusal {
            self.refused_with_message(error, message);
        }
        let seed = seed?;
        // The last solve performed by edit_curve is the checked result. Keep
        // its drawing and report, and the stored seed separately for Finish.
        let mut last = None;
        let (edited, report) = edit
            .edit_curve(
                &seed,
                &self.name,
                units,
                eps,
                ferritecad_eval::solver_available(),
                |s| {
                    last = if let Some(cancel) = &self.worker_cancel {
                        ferritecad_eval::solve_sketch_cancellable(
                            s,
                            sketch,
                            Default::default(),
                            units,
                            cancel,
                        )?
                    } else {
                        ferritecad_eval::solve_sketch_with_units(s, sketch, units)?
                    };
                    Ok(last
                        .as_ref()
                        .map(|(solved, report)| (solved.clone(), report.degrees_of_freedom())))
                },
            )
            .map_err(|error| {
                self.refused(error);
                self.message.clone()
            })?;
        let (curves, solve) = match last {
            Some((shown, report)) => (shown.curves, Some(report)),
            None => (edited.curves.clone(), None),
        };
        let mut next = super::draft::State {
            curves,
            constraints: edited.constraints.clone(),
            report: solve,
            lengths: self.state.lengths.clone(),
            cut: Some(Arc::new(edited)),
            ..Default::default()
        };
        let parameter = |v: f64| {
            expression.unwrap_or_else(|| {
                ferritecad_document::Expression::new(format!("{v} mm"), v)
                    .expect("validated distance")
            })
        };
        if let EditChange::OffsetCurves {
            keep_distance: Some(name),
            distance,
            ..
        } = edit
        {
            next.lengths
                .insert(name, (ObjectId::new(), parameter(distance)));
        } else if let EditChange::FilletCorner {
            parameter: Some(name),
            radius,
            ..
        } = edit
            && ferritecad_eval::solver_available()
        {
            next.lengths
                .entry(name)
                .or_insert_with(|| (ObjectId::new(), parameter(radius)));
        }
        next.diameters.extend(
            self.state
                .diameters
                .iter()
                .filter(|id| next.constraints.iter().any(|c| c.id == **id)),
        );
        self.accept(next, false);
        if !report.removed_constraints.is_empty() {
            let names = report
                .removed_constraints
                .into_iter()
                .map(|r| r.label)
                .collect::<Vec<_>>()
                .join(", ");
            self.message = crate::language::phrases::removed_constraints(self.lang, &names);
        }
        Ok(())
    }
}

// A cut can change the kind of a curve (circle to arc), insert a piece in
// the middle, and transfer references on a surviving rule. Additions append,
// so keep the unchanged prefix in each list and replace the suffix in order.
// Identities, parameter expressions and untouched stored coordinates survive.
pub(super) fn changes(sketch: ObjectId, original: &Sketch, saved: &Sketch) -> Vec<EditChange> {
    let rules = original
        .constraints
        .iter()
        .zip(&saved.constraints)
        .take_while(|(a, b)| a == b)
        .count();
    let curves = original
        .curves
        .iter()
        .zip(&saved.curves)
        .take_while(|(a, b)| {
            a.id == b.id
                && std::mem::discriminant(&a.geometry) == std::mem::discriminant(&b.geometry)
        })
        .count();
    let mut out = Vec::new();
    for c in &original.constraints[rules..] {
        out.push(EditChange::RemoveConstraint {
            sketch,
            constraint: c.id,
        });
    }
    for c in &original.curves[curves..] {
        out.push(EditChange::RemoveCurve {
            sketch,
            curve: c.id,
        });
    }
    for c in &saved.curves[curves..] {
        out.push(EditChange::AddCurve {
            sketch,
            curve: c.clone(),
        });
    }
    for (prior, c) in original.curves.iter().zip(&saved.curves[..curves]) {
        out.extend(super::projections::change(sketch, prior, c));
        if c.projection.is_none() && prior.geometry != c.geometry {
            out.push(EditChange::SetCurveGeometry {
                sketch,
                curve: c.id,
                geometry: c.geometry.clone(),
            });
        }
        if prior.construction != c.construction {
            out.push(EditChange::SetConstruction {
                sketch,
                curve: c.id,
                construction: c.construction,
            });
        }
    }
    for c in &saved.constraints[rules..] {
        out.push(EditChange::AddConstraint {
            sketch,
            constraint: c.clone(),
        });
    }
    out
}
