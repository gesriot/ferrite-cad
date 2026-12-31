// SPDX-License-Identifier: MIT
use super::*;
use ferritecad_eval::CurveStation;
use std::sync::{Arc, OnceLock};

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub(super) enum Mode {
    Count,
    Pitch,
    Both,
}

#[derive(Debug)]
pub(super) struct Read {
    curve: CurvePattern,
    stations: Arc<OnceLock<std::result::Result<Vec<CurveStation>, String>>>,
}

impl Form {
    pub(super) fn along_fields(&mut self, ui: &mut egui::Ui, source: &Source) {
        self.picker.begin_frame();
        for choice in self.picker.input(ui, crate::edge_selection::Kind::Edge) {
            match choice {
                Ok(edge) => self.use_edge(edge),
                Err(reason) => self.refusal = Some(reason),
            }
        }
        if let Some(Ref::Curve { sketch, .. }) = self.guide {
            ui.label(format!("Path · {}", source.object_name(sketch)));
        } else if let Some(edge) = &self.edge {
            self.picker.row(ui, edge, self.labels.describe(edge));
        }
        ui.small("Pick a curve or a connected edge chain. Shift prefers sketch curves.");
        ui.horizontal_wrapped(|ui| {
            for (mode, label) in [
                (Mode::Count, "Fill by count"),
                (Mode::Both, "Count + pitch"),
                (Mode::Pitch, "Pitch to end"),
            ] {
                ui.selectable_value(&mut self.mode, mode, label);
            }
        });
        let unit = format!(" ({})", self.inputs.length());
        if self.mode != Mode::Pitch {
            self.count.draw(ui, "Count", "");
        }
        if self.mode != Mode::Count {
            self.spacing.draw(ui, "Pitch", &unit);
        }
        self.offset.draw(ui, "Start offset", &unit);
        ui.checkbox(&mut self.reversed, "Reversed");
        ui.checkbox(&mut self.tangent, "Follow tangent");
        if let Some(read) = &self.read
            && let Some(answer) = read.stations.get()
        {
            match answer {
                Err(e) => {
                    ui.label(e);
                }
                Ok(v) => {
                    ui.small(format!(
                        "{} positions. Click a marker to skip or restore a copy.",
                        v.len()
                    ));
                }
            }
        }
        if !self.skipped.is_empty()
            && ui
                .button(format!("Restore {} skipped", self.skipped.len()))
                .clicked()
        {
            self.skipped.clear();
        }
    }
    fn curve(&self) -> Option<CurvePattern> {
        let PatternGeometry::AlongCurve(c) = self.geometry().ok()? else {
            return None;
        };
        Some(*c)
    }
}

impl Editor {
    pub(crate) fn sketch_input(&self) -> Option<(&crate::edge_selection::History, Option<Ref>)> {
        let f = self.form.as_ref()?;
        (f.kind == Kind::Along).then_some((&f.history, f.guide))
    }
    pub(crate) fn sketch_curve(&mut self, r: Ref) {
        if let Some(f) = self.form.as_mut()
            && let Ref::Curve { sketch, .. } = r
            && !f.history.blocked(sketch)
        {
            f.guide = Some(r);
            f.edge = None;
            f.refusal = None;
        }
    }
    pub(crate) fn inspect(&mut self, sessions: &crate::sessions::Sessions, ctx: &egui::Context) {
        let Some(f) = self.form.as_mut().filter(|f| f.kind == Kind::Along) else {
            return;
        };
        let Some(mut curve) = f.curve() else {
            f.read = None;
            return;
        };
        // Markers remain pickable even if every copy has been turned off.
        curve.skipped.clear();
        if f.read.as_ref().is_some_and(|r| r.curve == curve) {
            return;
        }
        let Some((port, snapshot)) = sessions
            .switch_picture()
            .filter(|(_, s)| s.version() == f.version)
        else {
            return;
        };
        let stations = Arc::new(OnceLock::new());
        let reply = Arc::downgrade(&stations);
        f.read = Some(Read {
            curve: curve.clone(),
            stations,
        });
        let id = f.new_feature;
        let ctx = ctx.clone();
        port.inspect(
            snapshot.version(),
            move |model, kernel| {
                model.preview_curve(
                    id,
                    &curve,
                    kernel,
                    &ferritecad_kernel::OperationContext::default(),
                )
            },
            move |result| {
                if let Some(s) = reply.upgrade() {
                    let _ = s.set(result.map_err(|e| e.to_string()));
                    ctx.request_repaint();
                }
            },
        );
    }
    pub(crate) fn markers(&self) -> impl Iterator<Item = (&CurveStation, bool)> {
        self.form
            .iter()
            .filter(|f| f.kind == Kind::Along)
            .flat_map(|f| {
                f.read
                    .as_ref()
                    .and_then(|r| r.stations.get()?.as_ref().ok())
                    .into_iter()
                    .flatten()
                    .skip(1)
                    .map(|p| (p, f.skipped.contains(&p.index)))
            })
    }
    pub(crate) fn toggle(&mut self, i: u16) {
        if let Some(f) = self
            .form
            .as_mut()
            .filter(|f| f.kind == Kind::Along && i > 0)
        {
            match f.skipped.binary_search(&i) {
                Ok(n) => {
                    f.skipped.remove(n);
                }
                Err(n) => f.skipped.insert(n, i),
            }
        }
    }
    pub(crate) fn pitch_arrow(&mut self, ctx: &egui::Context, clip: egui::Rect) {
        if let Some(f) = self
            .form
            .as_mut()
            .filter(|f| f.kind == Kind::Along && f.mode != Mode::Count)
            && let Ok(mm) = crate::quantity::number(&f.spacing.text, f.inputs.length())
            && let Some(k) = crate::planes::factor_arrow(ctx, clip, "Pitch", &f.spacing.text)
        {
            f.spacing.text = crate::quantity::shown(mm * k, f.inputs.length());
        }
    }
}
