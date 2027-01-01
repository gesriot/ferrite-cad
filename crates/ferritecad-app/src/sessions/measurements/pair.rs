// SPDX-License-Identifier: MIT
//! The tab keeps one first pick and at most one cancellable query.
//! Changing the pair or revision drops its receiver before checking for a reply.
use super::super::owner::{Query, Reading};
use super::*;
use ferritecad_document::SketchUnits;
use ferritecad_jobs::Snapshot;
use ferritecad_kernel::{CancelToken, Relation, SubShapeKind as Kind};
use ferritecad_scene::ElementRef;
use ferritecad_ui::Dimension;
use ferritecad_viewport::SectionPlane;

#[derive(Debug)]
struct Pending {
    rx: mpsc::Receiver<ferritecad_types::Result<Reading>>,
    cancel: CancelToken,
}

impl Drop for Pending {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

#[derive(Debug, Default)]
pub(super) struct Tool {
    first: Option<ElementRef>,
    second: Option<ElementRef>,
    version: Option<DocumentVersion>,
    pending: Option<Pending>,
    result: Option<ferritecad_types::Result<Reading>>,
    notice: Option<String>,
}

pub(super) enum View {
    Pending,
    Trial(DocumentVersion),
    Accepted,
}

impl Tool {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(super) fn body(&mut self, target: MeasureTarget) {
        self.first = Some(ElementRef::Native(target));
    }

    fn pick(&mut self, next: Option<ElementRef>, shift: bool) -> bool {
        let pair = shift && self.first.is_some() && next.is_some();
        let first = self.first;
        self.reset();
        self.first = if pair { first } else { next };
        if pair {
            self.second = next;
        }
        pair
    }

    fn query(&self) -> Option<Query> {
        let first = self.first?;
        match (first, self.second) {
            (_, Some(second)) => Some(Query::Pair([first, second])),
            (
                ElementRef::Step {
                    part: Some((Kind::Face, _)),
                    ..
                },
                None,
            ) => Some(Query::Plane(first)),
            _ => None,
        }
    }

    fn request(
        &mut self,
        port: &Port,
        snapshot: Arc<Snapshot>,
        version: DocumentVersion,
        query: Query,
        ctx: &egui::Context,
    ) {
        if self.version != Some(version) {
            self.pending = None;
            self.result = None;
            self.version = Some(version);
        }
        if self.result.is_some() {
            return;
        }
        if self.pending.is_none() {
            let (tx, rx) = mpsc::channel();
            let cancel = CancelToken::new();
            self.pending = Some(Pending {
                rx,
                cancel: cancel.clone(),
            });
            let wake = ctx.clone();
            port.inspect_placed(snapshot, version, query, cancel, move |reply| {
                if tx.send(reply).is_ok() {
                    wake.request_repaint();
                }
            });
        }
        if let Some(p) = &self.pending
            && let Ok(reply) = p.rx.try_recv()
        {
            self.pending = None;
            self.result = Some(reply);
        }
    }

    pub(super) fn show(
        &mut self,
        port: &Port,
        snapshot: Arc<Snapshot>,
        view: View,
        units: SketchUnits,
        nav: &mut ModelNavigation,
        ctx: &egui::Context,
    ) -> bool {
        if std::mem::take(&mut nav.clear_measurement) {
            self.reset()
        }
        if let Some(message) = &self.notice {
            nav.measurement_status = Some(message.as_str().into());
            return true;
        }
        let Some(query) = self.query() else {
            return false;
        };
        let lang = ferritecad_ui::Language::of(ctx);
        let measuring = ferritecad_ui::Text::new("Measuring…", "Измерение…").get(lang);
        let trial = match view {
            View::Pending => {
                // The last image can outlive its candidate during debounce.
                self.pending = None;
                self.result = None;
                self.version = None;
                if self.second.is_some() {
                    nav.measurement_status = Some(measuring.into());
                    return true;
                }
                return false;
            }
            View::Trial(v) => Some(v),
            View::Accepted => None,
        };
        let version = trial.unwrap_or(snapshot.version());
        self.request(port, snapshot, version, query, ctx);
        if let Query::Plane(_) = query {
            if let Some(Ok(Reading::Plane(plane))) = &self.result {
                let n = plane.normal();
                let p = plane.point();
                nav.step_plane = Some(SectionPlane {
                    normal: [n.x, n.y, n.z],
                    offset: n.x * p.x + n.y * p.y + n.z * p.z,
                });
            }
            return false;
        }
        match &self.result {
            None => nav.measurement_status = Some(measuring.into()),
            Some(Ok(Reading::Pair(m))) => nav.dimension = Some(dimension(m, units, lang)),
            Some(Err(e)) => {
                let text = match e {
                    CadError::Input { .. } if trial.is_none() => ferritecad_ui::Text::new(
                        "Measurement cleared. An element is no longer available.",
                        "Измерение сброшено. Элемент больше недоступен.",
                    )
                    .get(lang)
                    .to_owned(),
                    CadError::Input { .. } => ferritecad_ui::Text::new(
                        "An element is unavailable in the preview.",
                        "Элемент недоступен в предпросмотре.",
                    )
                    .get(lang)
                    .to_owned(),
                    _ => match lang {
                        ferritecad_ui::Language::English => format!("Cannot measure: {e}"),
                        ferritecad_ui::Language::Russian => format!(
                            "Не удалось измерить: {}",
                            crate::language::messages::error(lang, e)
                        ),
                    },
                };
                nav.measurement_status = Some(text.as_str().into());
                if trial.is_none() {
                    self.reset();
                    self.notice = Some(text);
                }
            }
            Some(Ok(Reading::Plane(_))) => unreachable!("pair request"),
        }
        true
    }
}

fn dimension(
    m: &ferritecad_kernel::Between,
    units: SketchUnits,
    lang: ferritecad_ui::Language,
) -> Dimension {
    let unit = units.length_unit();
    let places = (7. + unit.per_base_unit().log10()).ceil() as usize;
    let length = |mm: f64| {
        let text = trimmed(format!("{:.places$}", mm / unit.per_base_unit()));
        if text == "-0" { "0".to_owned() } else { text }
    };
    let distance = |mm| format!("{} {}", length(mm), unit.symbol());
    let mut angle = None;
    let primary = m.relation.map(|relation| match relation {
        Relation::ParallelPlanes(x) => (crate::language::tr!(lang, "Planes"), distance(x)),
        Relation::ParallelLines(x) => (crate::language::tr!(lang, "Lines"), distance(x)),
        Relation::AxisPlane(x) => (crate::language::tr!(lang, "Axis to plane"), distance(x)),
        Relation::AxisLine(x) => (crate::language::tr!(lang, "Axis to line"), distance(x)),
        Relation::Axes(x) => (crate::language::tr!(lang, "Axes"), distance(x)),
        Relation::Angle { radians, rays } => {
            angle = Some((rays, radians));
            // Sketch labels can abbreviate values with an ellipsis. Keep the
            // entire copyable number within 1e-9 radians in either unit.
            let value = if units.angle_unit() == ferritecad_types::Unit::Degree {
                format!("{}°", trimmed(format!("{:.8}", radians.to_degrees())))
            } else {
                format!(
                    "{} {}",
                    trimmed(format!("{radians:.10}")),
                    ferritecad_types::Unit::Radian
                )
            };
            (crate::language::tr!(lang, "Angle"), value)
        }
    });
    let [x, y, z] = m.delta().map(length);
    Dimension {
        primary,
        minimum: distance(m.distance),
        delta: format!("ΔX {x}   ΔY {y}   ΔZ {z} {}", unit.symbol()),
        points: m.points,
        angle,
    }
}

impl Sessions {
    pub(crate) fn measure_pick(
        &mut self,
        target: Option<ElementRef>,
        shift: bool,
        nav: &mut ModelNavigation,
    ) -> bool {
        let Some(owner) = &mut self.owner else {
            return false;
        };
        let tool = &mut owner.measurements.pair;
        if std::mem::take(&mut nav.clear_measurement) {
            tool.reset();
        }
        tool.pick(target, shift)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferritecad_kernel::Between;

    #[test]
    fn a_hole_centre_reading_keeps_the_wall_clearance() {
        for (relation, label) in [
            (Relation::AxisPlane(10.), "Axis to plane"),
            (Relation::AxisLine(10.), "Axis to line"),
        ] {
            let m = Between {
                distance: 7.,
                points: [[0.; 3], [7., 0., 0.]],
                relation: Some(relation),
            };
            let result = dimension(&m, SketchUnits::default(), ferritecad_ui::Language::English);
            assert_eq!(result.primary, Some((label, "10 mm".into())));
            assert_eq!(result.minimum, "7 mm");
            assert!(result.angle.is_none());
        }
    }

    #[test]
    fn measured_angles_are_numbers_even_when_the_supports_round_differently() {
        let degrees = |radians| {
            let m = Between {
                distance: 0.,
                points: [[0.; 3]; 2],
                relation: Some(Relation::Angle {
                    radians,
                    rays: [[0.; 3]; 2],
                }),
            };
            dimension(&m, SketchUnits::default(), ferritecad_ui::Language::English)
                .primary
                .expect("angle")
                .1
        };
        assert_eq!(degrees(30_f64.to_radians().next_up()), "30°");
        assert_eq!(degrees(30.123456789_f64.to_radians()), "30.12345679°");
    }

    #[test]
    fn an_unread_reply_cannot_cross_versions_or_a_new_pair() -> ferritecad_types::Result<()> {
        if !ferritecad_fixtures::native_dependencies(&[(ferritecad_occt::is_available(), "OCCT")]) {
            return Ok(());
        }
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("plate.fcad");
        ferritecad_fixtures::write_plate(&file)?;
        let (_, opened) = crate::sessions::open_for_view(dir.path(), &file, &Default::default())?;
        let port = &opened.owner.as_ref().expect("owner").port;
        let snapshot = opened.current();
        let mut old = snapshot.version();
        old.content = ferritecad_types::ContentHash::of_bytes(b"old");
        let pick = || {
            ElementRef::Native(MeasureTarget {
                body: ferritecad_types::ObjectId::new(),
                entity: None,
            })
        };
        let mut tool = Tool::default();
        tool.pick(Some(pick()), false);
        tool.pick(Some(pick()), true);
        let (tx, rx) = mpsc::channel();
        let cancel = CancelToken::new();
        tool.version = Some(old);
        tool.pending = Some(Pending {
            rx,
            cancel: cancel.clone(),
        });
        tx.send(Ok(Reading::Pair(Between {
            points: [[0.; 3]; 2],
            distance: 99.,
            relation: None,
        })))
        .expect("late answer");
        let ctx = egui::Context::default();
        tool.request(
            port,
            snapshot.clone(),
            snapshot.version(),
            tool.query().expect("pair"),
            &ctx,
        );
        assert!(
            !matches!(tool.result, Some(Ok(_))),
            "stale measurement reached Details"
        );
        assert!(cancel.is_cancelled());
        tool.pick(Some(pick()), true);
        assert!(tool.result.is_none() && tool.pending.is_none());
        Ok(())
    }
}
