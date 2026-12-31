// SPDX-License-Identifier: MIT
use super::*;
use std::sync::{Arc, OnceLock};

#[derive(Debug)]
pub(super) struct Resize {
    pub(super) center: ScaleCenter,
    pub(super) uniform: bool,
    shrinkage: bool,
    pub(super) input: Option<ObjectId>,
    dimensions: Option<Arc<OnceLock<[f64; 3]>>>,
}
impl Default for Resize {
    fn default() -> Self {
        Self {
            center: ScaleCenter::Body,
            uniform: true,
            shrinkage: false,
            input: None,
            dimensions: None,
        }
    }
}

impl Editor {
    pub(crate) fn scale(
        &mut self,
        path: &Path,
        source: &Source,
        body: ObjectId,
        lang: ferritecad_ui::Language,
    ) -> bool {
        if !self.begin(path, source, body, None, lang) {
            return false;
        }
        let f = self.form.as_mut().expect("opened");
        f.method = Method::Scale;
        f.resize.input = source.objects.iter().find_map(|o| match &o.payload {
            ObjectPayload::Body(b) if o.id == body => b.shown_feature(),
            _ => None,
        });
        f.xyz = std::array::from_fn(|_| "1".into());
        f.name = crate::object_names::next(&source.objects, "Scale", lang);
        true
    }
    pub(super) fn read_dimensions(
        &mut self,
        sessions: &crate::sessions::Sessions,
        ctx: &egui::Context,
    ) {
        let Some(f) = self
            .form
            .as_mut()
            .filter(|f| f.method == Method::Scale && f.resize.dimensions.is_none())
        else {
            return;
        };
        let Some(id) = f.resize.input else { return };
        let Some((port, snapshot)) = sessions
            .switch_picture()
            .filter(|(_, s)| s.version() == f.version)
        else {
            return;
        };
        let slot = Arc::new(OnceLock::new());
        let reply = Arc::downgrade(&slot);
        f.resize.dimensions = Some(slot);
        let ctx = ctx.clone();
        port.inspect(
            snapshot.version(),
            move |model, kernel| {
                let shape = model
                    .shape(id)
                    .ok_or_else(|| CadError::input("Select a built body."))?;
                match kernel.measure(shape, None)? {
                    ferritecad_kernel::Measurement::Body { dimensions, .. } => Ok(dimensions),
                    _ => Err(CadError::input("Select a solid.")),
                }
            },
            move |result| {
                if let (Some(slot), Ok(dims)) = (reply.upgrade(), result) {
                    let _ = slot.set(dims);
                    ctx.request_repaint();
                }
            },
        );
    }
}
impl Form {
    pub(super) fn scale_motion(&self) -> Result<Motion> {
        let field = |i: usize| {
            let s = &self.xyz[if self.resize.uniform { 0 } else { i }];
            if self.resize.shrinkage || s.trim().ends_with('%') {
                ferritecad_document::scale_factor(s, self.resize.shrinkage)
            } else {
                let saved = match &self.saved {
                    Some((_, Motion::Scale { factors, .. })) => Some(&factors[i]),
                    _ => None,
                };
                let factor = self.inputs.value(s, Unit::Unitless, saved)?;
                if factor.value() <= 0. {
                    return Err(CadError::input(crate::language::tr!(
                        self.lang,
                        "Enter a positive scale factor."
                    )));
                }
                Ok(factor)
            }
        };
        Ok(Motion::Scale {
            center: self.resize.center,
            factors: [field(0)?, field(1)?, field(2)?],
        })
    }
    pub(super) fn scale_fields(&mut self, ui: &mut egui::Ui) {
        use crate::language::tr;
        let lang = ferritecad_ui::Language::from_ui(ui);
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.resize.uniform, true, tr!(lang, "Uniform"));
            ui.selectable_value(&mut self.resize.uniform, false, tr!(lang, "Per axis"));
        });
        if ui
            .checkbox(
                &mut self.resize.shrinkage,
                tr!(lang, "Compensate for shrinkage"),
            )
            .changed()
        {
            self.xyz = std::array::from_fn(|_| {
                if self.resize.shrinkage {
                    "0 %".into()
                } else {
                    "1".into()
                }
            });
        }
        ui.small(if self.resize.shrinkage {
            tr!(lang, "Enter the loss, e.g. 1.5 %.")
        } else {
            tr!(lang, "Enter a factor or final size, e.g. 1.1 or 110 %.")
        });
        let n = if self.resize.uniform { 1 } else { 3 };
        for (label, s) in ["X", "Y", "Z"].into_iter().zip(&mut self.xyz).take(n) {
            ui.horizontal(|ui| {
                ui.label(if n == 1 {
                    if self.resize.shrinkage {
                        tr!(lang, "Loss")
                    } else {
                        tr!(lang, "Factor")
                    }
                } else {
                    label
                });
                ui.add(ferritecad_ui::number(egui::TextEdit::singleline(s)));
            });
        }
        ui.label(tr!(lang, "Scale about"));
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(
                &mut self.resize.center,
                ScaleCenter::Body,
                tr!(lang, "Body centre"),
            );
            ui.selectable_value(
                &mut self.resize.center,
                ScaleCenter::Origin,
                tr!(lang, "Origin"),
            );
        });
        let title = match self.resize.center {
            ScaleCenter::Point { point } => self.label(point),
            ScaleCenter::Coordinates { xyz } => format!("({}, {}, {})", xyz.x, xyz.y, xyz.z),
            _ => tr!(lang, "Pick a point or vertex…").into(),
        };
        egui::ComboBox::from_id_salt("centre")
            .selected_text(title)
            .show_ui(ui, |ui| {
                for &object in &self.points {
                    if !self.history.blocked(object) {
                        ui.selectable_value(
                            &mut self.resize.center,
                            ScaleCenter::Point {
                                point: Ref::DatumPoint { object },
                            },
                            self.names.get(object),
                        );
                    }
                }
            });
        if let Ok(Motion::Scale { factors, .. }) = self.scale_motion() {
            let k = factors.map(|e| e.value());
            if k[0] != k[1] || k[1] != k[2] {
                ui.label(tr!(lang, "Unequal factors can turn circles into ellipses."));
            }
            if let Some(d) = self.resize.dimensions.as_ref().and_then(|s| s.get()) {
                let unit = self.units.length_unit();
                let show = |v: [f64; 3]| {
                    v.map(|x| {
                        format!("{:.3}", x / unit.per_base_unit())
                            .trim_end_matches('0')
                            .trim_end_matches('.')
                            .to_owned()
                    })
                    .join(" × ")
                };
                ui.label(format!("{}  {} {unit}", tr!(lang, "Before"), show(*d)));
                ui.label(format!(
                    "{}     {} {unit}",
                    tr!(lang, "After"),
                    show(std::array::from_fn(|i| d[i] * k[i]))
                ));
            }
        }
    }
}
impl Editor {
    pub(crate) fn scale_arrow(&mut self, ctx: &egui::Context, clip: egui::Rect) {
        let lang = ferritecad_ui::Language::of(ctx);
        if let Some(f) = self
            .form
            .as_mut()
            .filter(|f| f.method == Method::Scale && f.resize.uniform)
            && let Ok(n) = f.xyz[0].trim().trim_end_matches('%').trim().parse::<f64>()
            && let Some(k) = crate::planes::factor_arrow(
                ctx,
                clip,
                crate::language::tr!(lang, "Scale"),
                &f.xyz[0],
            )
        {
            let pct = f.xyz[0].trim().ends_with('%');
            let unit = if pct { 100. } else { 1. };
            let next = if f.resize.shrinkage {
                (unit - (unit - n) / k).clamp(0., unit * 0.9999)
            } else {
                n * k
            };
            f.xyz[0] = format!("{next:.6}{}", if pct { " %" } else { "" });
        }
    }
}
