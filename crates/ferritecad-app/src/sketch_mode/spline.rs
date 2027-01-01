// SPDX-License-Identifier: MIT
//! The in-progress stroke is temporary. Only a completed curve owns IDs.
use super::{Draft, Pending, Selection, Tool};
use ferritecad_document::{
    CubicSpline, Point2, SketchCurve, SketchGeometry as G, SketchPointRef,
    SketchPointSelector as At, SplinePoint,
};
use ferritecad_types::{Result, StableEntityId, Tolerance};

fn point(at: Point2) -> SplinePoint {
    SplinePoint {
        id: StableEntityId::new(),
        at,
    }
}

pub(super) fn stroke(positions: &[Point2], closed: bool) -> Vec<Point2> {
    CubicSpline::interpolate(positions, closed, Tolerance::DEFAULT_LINEAR)
        .map(|s| s.polyline())
        .unwrap_or_default()
}

pub(super) fn validate(points: &[SplinePoint], closed: bool) -> Result<()> {
    let positions: Vec<_> = points.iter().map(|p| p.at).collect();
    ferritecad_eval::spline_geometry(&positions, closed).map(drop)
}

pub(super) fn check(
    curves: &[SketchCurve],
    constraints: &[ferritecad_document::SketchConstraint],
) -> Result<()> {
    for c in curves {
        if let G::Spline { closed, .. } = &c.geometry {
            let fit = c.fit_spline(curves, constraints, Tolerance::DEFAULT_LINEAR)?;
            ferritecad_eval::fitted_spline_geometry(&fit, *closed)?;
        }
    }
    Ok(())
}

impl Draft {
    pub(super) fn spline_click(&mut self, at: Point2) {
        self.clear_message();
        let Some(Pending::Spline(points)) = &mut self.pending else {
            self.pending = Some(Pending::Spline(vec![at]));
            return;
        };
        if points.len() >= 3 && points.first() == Some(&at) {
            self.end_spline(true);
        } else if points
            .last()
            .is_some_and(|p| (at.x - p.x).hypot(at.y - p.y) <= Tolerance::DEFAULT_LINEAR)
        {
            self.message = crate::language::tr!(
                self.lang,
                "Pick a different point. Neighbouring spline points must be distinct."
            )
            .into();
        } else {
            points.push(at);
        }
    }

    pub(super) fn back_point(&mut self) {
        if let Some(Pending::Spline(points)) = &mut self.pending {
            points.pop();
            if points.is_empty() {
                self.pending = None;
            }
            self.clear_message();
        }
    }

    pub(super) fn end_spline(&mut self, closed: bool) {
        let Some(Pending::Spline(positions)) = &self.pending else {
            return;
        };
        if let Err(error) = ferritecad_eval::spline_geometry(positions, closed) {
            self.refused(error);
            return;
        }
        let points = positions.iter().copied().map(point).collect();
        self.pending = None;
        self.state.selected.clear();
        self.add(G::Spline { points, closed });
        self.tool = Tool::Select;
    }

    pub(super) fn spline_panel(&mut self, ui: &mut egui::Ui, enabled: bool) {
        use crate::language::{phrases, tr};
        let lang = ferritecad_ui::Language::from_ui(ui);
        let count = match &self.pending {
            Some(Pending::Spline(p)) => p.len(),
            _ => 0,
        };
        ui.label(phrases::spline_points_hint(lang, count));
        let key = |key| {
            enabled
                && !ui.ctx().egui_wants_keyboard_input()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key))
        };
        let end = key(egui::Key::Enter);
        let back = key(egui::Key::Backspace);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(count >= 2, egui::Button::new(tr!(lang, "End spline")))
                .on_disabled_hover_text(tr!(lang, "Pick at least two points."))
                .clicked()
                || end
            {
                self.end_spline(false);
            }
            if ui
                .add_enabled(count >= 3, egui::Button::new(tr!(lang, "Close spline")))
                .on_disabled_hover_text(tr!(lang, "Pick at least three points."))
                .clicked()
            {
                self.end_spline(true);
            }
            if ui
                .add_enabled(
                    count > 0,
                    egui::Button::new(ferritecad_ui::Text::new("Back", "Назад").get(lang)),
                )
                .on_hover_text(tr!(lang, "Remove the last point (Backspace)"))
                .clicked()
                || back
            {
                self.back_point();
            }
        });
    }

    pub(super) fn selected_spline(&self) -> bool {
        self.state.selected.iter().any(|s| {
            matches!(
                s,
                Selection::Point(SketchPointRef {
                    at: At::SplinePoint(_),
                    ..
                })
            ) || self
                .state
                .curves
                .iter()
                .any(|c| s.whole() == Some(c.id) && matches!(c.geometry, G::Spline { .. }))
        })
    }

    pub(super) fn selected_spline_point(&self) -> Option<(usize, usize, SketchPointRef)> {
        let [Selection::Point(reference)] = self.state.selected.as_slice() else {
            return None;
        };
        let At::SplinePoint(id) = reference.at else {
            return None;
        };
        let i = self
            .state
            .curves
            .iter()
            .position(|c| c.id == reference.curve)?;
        let G::Spline { points, .. } = &self.state.curves[i].geometry else {
            return None;
        };
        Some((i, points.iter().position(|p| p.id == id)?, *reference))
    }

    pub(super) fn spline_insert_text(&self) -> Option<ferritecad_ui::Text> {
        let (i, j, _) = self.selected_spline_point()?;
        let G::Spline { points, closed } = &self.state.curves[i].geometry else {
            return None;
        };
        Some(if !closed && j + 1 == points.len() {
            crate::language::text!("Insert before")
        } else {
            crate::language::text!("Insert after")
        })
    }

    pub(super) fn spline_insert_label(&self) -> Option<&'static str> {
        self.spline_insert_text().map(|t| t.en)
    }

    pub(super) fn edit_spline_point(&mut self, insert: bool) {
        let Some((i, j, reference)) = self.selected_spline_point() else {
            return;
        };
        let mut next = self.state.clone();
        let G::Spline { points, .. } = &mut next.curves[i].geometry else {
            return;
        };
        if insert {
            let fit = match self.state.curves[i].fit_spline(
                &self.state.curves,
                &self.state.constraints,
                Tolerance::DEFAULT_LINEAR,
            ) {
                Ok(s) => s,
                Err(error) => {
                    self.refused(error);
                    return;
                }
            };
            let span = j.min(fit.spans.len() - 1);
            let [a, b, c, d] = fit.spans[span];
            let inserted = point(Point2 {
                x: (a.x + 3. * (b.x + c.x) + d.x) / 8.,
                y: (a.y + 3. * (b.y + c.y) + d.y) / 8.,
            });
            points.insert(span + 1, inserted);
            next.selected = vec![Selection::Point(SketchPointRef::new(
                reference.curve,
                At::SplinePoint(inserted.id),
            ))];
        } else {
            if let Some(rule) = next
                .constraints
                .iter()
                .find(|c| c.rule.points().contains(&reference))
            {
                self.message = crate::language::phrases::remove_before_deleting_point(
                    self.lang,
                    &crate::language::messages::sketch(
                        self.lang,
                        self.labels().constraint(rule.id),
                    ),
                );
                return;
            }
            points.remove(j);
            next.selected.clear();
        }
        let solve = !next.constraints.is_empty();
        self.accept(next, solve);
    }
}
