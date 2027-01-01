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
        use crate::language::{phrases, text, tr};
        let lang = ferritecad_ui::Language::from_ui(ui);
        self.picker.begin_frame();
        for choice in self.picker.input(ui, crate::edge_selection::Kind::Edge) {
            match choice {
                Ok(edge) => self.use_edge(edge),
                Err(reason) => self.refusal = Some(reason),
            }
        }
        if let Some(Ref::Curve { sketch, .. }) = self.guide {
            ui.label(format!(
                "{} · {}",
                tr!(lang, "Path"),
                source.object_name(sketch)
            ));
        } else if let Some(edge) = &self.edge {
            self.picker.row(ui, edge, self.labels.describe(edge));
        }
        ui.small(tr!(
            lang,
            "Pick a curve or a connected edge chain. Shift prefers sketch curves."
        ));
        ui.horizontal_wrapped(|ui| {
            for (mode, label) in [
                (Mode::Count, text!("Fill by count")),
                (Mode::Both, text!("Count + pitch")),
                (Mode::Pitch, text!("Pitch to end")),
            ] {
                ui.selectable_value(&mut self.mode, mode, label.get(lang));
            }
        });
        let unit = format!(" ({})", self.inputs.length());
        if self.mode != Mode::Pitch {
            self.count.draw(ui, tr!(lang, "Count"), "");
        }
        if self.mode != Mode::Count {
            self.spacing.draw(ui, tr!(lang, "Pitch"), &unit);
        }
        self.offset.draw(ui, tr!(lang, "Start offset"), &unit);
        ui.checkbox(&mut self.reversed, tr!(lang, "Reversed"));
        ui.checkbox(&mut self.tangent, tr!(lang, "Follow tangent"));
        if let Some(read) = &self.read
            && let Some(answer) = read.stations.get()
        {
            match answer {
                Err(e) => {
                    ui.label(e);
                }
                Ok(v) => {
                    let count = phrases::positions_count(lang, v.len());
                    ui.small(match lang {
                        ferritecad_ui::Language::English => {
                            format!("{count}. Click a marker to skip or restore a copy.")
                        }
                        ferritecad_ui::Language::Russian => {
                            format!(
                                "{count}. Нажмите на маркер, чтобы пропустить или вернуть копию."
                            )
                        }
                    });
                }
            }
        }
        if !self.skipped.is_empty() {
            let skipped = phrases::skipped_positions(lang, self.skipped.len());
            let label = match lang {
                ferritecad_ui::Language::English => format!("Restore {skipped}"),
                ferritecad_ui::Language::Russian => {
                    format!("Вернуть пропущенные ({})", self.skipped.len())
                }
            };
            if ui.button(label).clicked() {
                self.skipped.clear();
            }
        }
    }
    fn curve(&self) -> Option<CurvePattern> {
        let PatternGeometry::AlongCurve(c) =
            self.geometry(ferritecad_ui::Language::English).ok()?
        else {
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
        let lang = ferritecad_ui::Language::of(ctx);
        if let Some(f) = self
            .form
            .as_mut()
            .filter(|f| f.kind == Kind::Along && f.mode != Mode::Count)
            && let Ok(mm) = crate::quantity::number(&f.spacing.text, f.inputs.length())
            && let Some(k) = crate::planes::factor_arrow(
                ctx,
                clip,
                crate::language::tr!(lang, "Pitch"),
                &f.spacing.text,
            )
        {
            f.spacing.text = crate::quantity::shown(mm * k, f.inputs.length());
        }
    }
}
