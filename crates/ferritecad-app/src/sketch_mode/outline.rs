// SPDX-License-Identifier: MIT
//! A file is a disposable preview until a single draft step accepts it.
use super::{Editor, Point2 as P, SketchCurve, Tool};
use ferritecad_document::SketchGeometry as G;
use ferritecad_eval::ProfileMark;
use ferritecad_jobs::outline::{JOIN_MM, LinePolicy, Outline, Placement, Report};
use ferritecad_kernel::CancelToken;
use ferritecad_types::{CadError, Result};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Debug)]
struct Work<T> {
    cancel: CancelToken,
    result: Receiver<Result<T>>,
}
impl<T> Drop for Work<T> {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}
impl<T: Send + 'static> Work<T> {
    fn start(job: impl FnOnce(&CancelToken) -> Result<T> + Send + 'static) -> Result<Self> {
        let (send, result) = mpsc::channel();
        let cancel = CancelToken::new();
        let token = cancel.clone();
        std::thread::Builder::new()
            .name("outline import".into())
            .spawn(move || {
                let _ = send.send(job(&token));
            })?;
        Ok(Self { cancel, result })
    }
    fn poll(&self) -> Option<Result<T>> {
        match self.result.try_recv() {
            Ok(r) => Some(r),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err(CadError::input("Outline reader stopped.")))
            }
        }
    }
}

#[derive(Debug)]
struct Checked {
    policy: LinePolicy,
    names: Vec<String>,
    scale: f64,
    strokes: Vec<Vec<P>>,
    report: Report,
}
impl Checked {
    fn build(
        drawing: &Outline,
        scale: f64,
        gap: f64,
        policy: LinePolicy,
        cancel: &CancelToken,
    ) -> Result<Self> {
        let pose = Placement {
            scale,
            ..Default::default()
        };
        let (curves, mut report) = drawing.place_reviewed(pose, gap, policy, cancel)?;
        let names = if report.branches.is_empty() && report.repeated.is_empty() {
            Vec::new()
        } else {
            let labels =
                ferritecad_document::SketchLabels::from_parts(&curves, &[], Default::default());
            curves
                .iter()
                .map(|c| labels.curve(c.id).to_owned())
                .collect()
        };
        // Cache in drawing coordinates. Moving or rotating the pointer
        // does not change any distances or require another join search.
        let unscale = |q: &mut P| {
            q.x /= scale;
            q.y /= scale;
        };
        report.open_ends.iter_mut().for_each(unscale);
        let mut strokes = Vec::with_capacity(curves.len());
        let steps = (300_000 / curves.len()).clamp(12, 128);
        for c in &curves {
            cancel.check()?;
            let mut path = stroke(&c.geometry, steps);
            path.iter_mut().for_each(unscale);
            strokes.push(path);
        }
        Ok(Self {
            names,
            policy,
            scale,
            strokes,
            report,
        })
    }
}

#[derive(Debug)]
struct Preview {
    policy: LinePolicy,
    branch: usize,
    drawing: Arc<Outline>,
    checked: Checked,
    checking: Option<Work<Checked>>,
    gap: Option<f64>,
    inspect: Option<usize>,
    pose: Placement,
    centre: bool,
    rotate: bool,
}
impl Preview {
    fn read(path: PathBuf, cancel: &CancelToken) -> Result<Self> {
        let drawing = Arc::new(Outline::read(&path, None, cancel)?);
        let checked = Checked::build(
            &drawing,
            1.,
            drawing.default_join_mm(1.),
            LinePolicy::Review,
            cancel,
        )?;
        let mut preview = Self {
            policy: LinePolicy::Review,
            branch: 0,
            drawing,
            checked,
            checking: None,
            gap: None,
            inspect: None,
            pose: Default::default(),
            centre: true,
            rotate: false,
        };
        preview.anchor();
        Ok(preview)
    }
    fn join_mm(&self) -> f64 {
        self.gap
            .unwrap_or_else(|| self.drawing.default_join_mm(self.pose.scale))
    }
    fn current(&self) -> bool {
        self.policy == self.checked.policy
            && self.checked.scale == self.pose.scale
            && self.checked.report.join_mm == self.join_mm()
    }
    fn refresh(&mut self) -> Result<()> {
        if let Some(work) = &self.checking {
            let Some(result) = work.poll() else {
                return Ok(());
            };
            self.checking = None;
            self.checked = result?;
            self.branch = 0;
        }
        if !self.current() {
            let drawing = Arc::clone(&self.drawing);
            let scale = self.pose.scale;
            let gap = self.join_mm();
            let policy = self.policy;
            self.checking = Some(Work::start(move |cancel| {
                Checked::build(&drawing, scale, gap, policy, cancel)
            })?);
        }
        Ok(())
    }
    fn report(&mut self, ui: &mut egui::Ui, zoom: &mut Option<ProfileMark>) {
        ui.horizontal(|ui| {
            ui.label("Join gaps up to");
            let mut gap = self.join_mm();
            if ui
                .add(
                    egui::DragValue::new(&mut gap)
                        .update_while_editing(false)
                        .range(JOIN_MM..=f64::MAX)
                        .speed(0.001)
                        .suffix(" mm")
                        .max_decimals(7),
                )
                .on_hover_text("Distance after scaling. Set to zero for numerical snap only.")
                .changed()
            {
                self.gap = Some(gap);
            }
            if ui
                .selectable_label(self.gap.is_none(), "Auto")
                .on_hover_text("0.1% of the larger dimension, up to 0.02 mm")
                .clicked()
            {
                self.gap = None;
            }
        });
        if self.current() {
            let report = &self.checked.report;
            ui.label(report.contents(self.checked.strokes.len()));
            ui.label(report.join_summary());
            if let Some(group) = report.branches.get(self.branch) {
                let names = group
                    .iter()
                    .take(6)
                    .map(|&i| self.checked.names[i].as_str())
                    .collect::<Vec<_>>();
                ui.label(format!("Branch · {}", names.join(", ")));
                if report.branches.len() > 1 && ui.link("Next branch").clicked() {
                    self.branch = (self.branch + 1) % report.branches.len();
                }
            }
            if !report.repeated.is_empty() {
                ui.label("Overlapping lines are highlighted.");
                if ui.button("Remove duplicates").on_hover_text("Keep one copy of each shared length. Separate branches may still need trimming.").clicked() {
                    self.policy = LinePolicy::RemoveOverlaps;
                }
            } else if self.policy == LinePolicy::RemoveOverlaps
                && ui.button("Restore original lines").clicked()
            {
                self.policy = LinePolicy::Review;
            }
            let ends = &report.open_ends;
            if ends.is_empty() {
                ui.label("0 open ends");
            } else if ui
                .link(format!("{} open ends · Zoom", ends.len()))
                .on_hover_text("Zoom to the next open end")
                .clicked()
            {
                let i = self.inspect.map_or(0, |i| (i + 1) % ends.len());
                self.inspect = Some(i);
                let a = ends[i];
                let nearest = ends
                    .iter()
                    .copied()
                    .filter(|&b| b != a)
                    .min_by(|b, c| {
                        let distance = |q: P| (q.x - a.x).hypot(q.y - a.y);
                        distance(*b).total_cmp(&distance(*c))
                    })
                    .unwrap_or(a);
                *zoom = Some(ProfileMark::Gap(
                    self.pose.transform(a),
                    self.pose.transform(nearest),
                ));
                ui.ctx().request_repaint();
            }
        } else {
            ui.label("Checking gaps…");
        }
        if self.inspect.is_some() && ui.button("Resume placement").clicked() {
            self.inspect = None;
            ui.ctx().request_repaint();
        }
    }
    fn anchor(&mut self) {
        let [a, b] = self.drawing.bounds;
        self.pose.anchor = if self.centre {
            P {
                x: a.x.midpoint(b.x),
                y: a.y.midpoint(b.y),
            }
        } else {
            a
        };
    }
    fn pointer(&mut self, p: P) {
        if self.rotate {
            let q = self.pose.at;
            if p != q {
                self.pose.radians = (p.y - q.y).atan2(p.x - q.x);
            }
        } else {
            self.pose.at = p;
        }
    }
    fn controls(&mut self, ui: &mut egui::Ui, zoom: &mut Option<ProfileMark>) -> bool {
        // A recheck temporarily replaces several labels and links with
        // one status line. Keep their auto ids out of the dimension grid.
        ui.push_id("outline report", |ui| self.report(ui, zoom));
        ui.separator();
        ui.label("Anchor");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.centre, false, "Lower left");
            ui.selectable_value(&mut self.centre, true, "Center");
        });
        self.anchor();
        let [a, b] = self.drawing.bounds;
        egui::Grid::new("outline dimensions")
            .num_columns(2)
            .show(ui, |ui| {
                for (name, size) in [("Width", b.x - a.x), ("Height", b.y - a.y)] {
                    let mut value = size * self.pose.scale;
                    ui.label(name);
                    if ui
                        .add_enabled(
                            size > 0.,
                            egui::DragValue::new(&mut value)
                                .update_while_editing(false)
                                .speed(0.1)
                                .suffix(" mm")
                                .max_decimals(6),
                        )
                        .changed()
                        && value > 0.
                    {
                        self.pose.scale = value / size;
                    }
                    ui.end_row();
                }
                ui.label("Rotation");
                let mut degrees = self.pose.radians.to_degrees();
                if ui
                    .add(
                        egui::DragValue::new(&mut degrees)
                            .update_while_editing(false)
                            .speed(0.5)
                            .suffix("°"),
                    )
                    .changed()
                {
                    self.pose.radians = degrees.to_radians();
                    self.rotate = false;
                }
                ui.end_row();
                for (name, v) in [("X", &mut self.pose.at.x), ("Y", &mut self.pose.at.y)] {
                    ui.label(name);
                    ui.add(
                        egui::DragValue::new(v)
                            .update_while_editing(false)
                            .speed(0.1)
                            .suffix(" mm"),
                    );
                    ui.end_row();
                }
            });
        if self.inspect.is_none() {
            ui.checkbox(&mut self.rotate, "Rotate with mouse");
            ui.label(if self.rotate {
                "Move around the anchor and click to insert."
            } else {
                "Click to place, or enter X and Y and choose Insert."
            });
        }
        if !self.current() || self.checking.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(16));
        }
        ui.add_enabled(self.current(), egui::Button::new("Insert"))
            .clicked()
    }
    fn paint(&self, painter: &egui::Painter, project: impl Fn(P) -> Option<egui::Pos2>) {
        let (s, c) = self.pose.radians.sin_cos();
        let (s, c) = (s * self.pose.scale, c * self.pose.scale);
        let (a, t) = (self.pose.anchor, self.pose.at);
        let position = |p: &P| {
            let (x, y) = (p.x - a.x, p.y - a.y);
            project(P {
                x: t.x + c * x - s * y,
                y: t.y + s * x + c * y,
            })
        };
        let ink = if painter.ctx().theme() == egui::Theme::Light {
            egui::Color32::from_rgb(0, 105, 155)
        } else {
            egui::Color32::from_rgb(76, 207, 240)
        };
        let line = egui::Stroke::new(1.7, ink);
        painter.extend(self.checked.strokes.iter().map(|points| {
            if let [a, b] = points.as_slice()
                && let (Some(a), Some(b)) = (position(a), position(b))
            {
                return egui::Shape::line_segment([a, b], line);
            }
            egui::Shape::line(points.iter().filter_map(position).collect(), line)
        }));
        if self.current() {
            let report = &self.checked.report;
            for &i in &report.repeated {
                let points = self.checked.strokes[i]
                    .iter()
                    .filter_map(position)
                    .collect();
                painter.add(egui::Shape::line(
                    points,
                    (4., egui::Color32::from_rgb(236, 137, 15)),
                ));
            }
            if let Some(group) = report.branches.get(self.branch) {
                super::repairs::highlight(
                    painter,
                    group.iter().take(6).map(|&i| {
                        let points = self.checked.strokes[i]
                            .iter()
                            .filter_map(position)
                            .collect();
                        (points, self.checked.names[i].as_str())
                    }),
                );
            }
            for q in self.checked.report.open_ends.iter().filter_map(position) {
                if painter.clip_rect().expand(7.).contains(q) {
                    painter.circle_stroke(q, 6., (3.5, egui::Color32::from_gray(38)));
                    painter.circle_stroke(q, 6., (2., egui::Color32::from_rgb(255, 176, 68)));
                }
            }
        }
        if let Some(q) = project(t) {
            painter.circle_stroke(q, 5., line);
            for d in [egui::vec2(9., 0.), egui::vec2(0., 9.)] {
                painter.line_segment([q - d, q + d], line);
            }
        }
    }
}

pub(super) fn stroke(g: &G, steps: usize) -> Vec<P> {
    let sample = |f: &dyn Fn(f64) -> P| (0..=steps).map(|i| f(i as f64 / steps as f64)).collect();
    let circle = |o: P, r: f64, a: f64, b: f64| {
        sample(&|t| {
            let (s, c) = (a + t * (b - a)).sin_cos();
            P {
                x: o.x + r * c,
                y: o.y + r * s,
            }
        })
    };
    match *g {
        G::Line { start, end } => vec![start, end],
        G::Circle { center, radius } => circle(center, radius, 0., std::f64::consts::TAU),
        G::Arc {
            center,
            radius,
            start_angle,
            end_angle,
        } => circle(center, radius, start_angle, end_angle),
        G::Ellipse { .. } => {
            let e = g.ellipse().expect("ellipse");
            let [a, b] = e.span();
            sample(&|t| {
                let q = e.point(a + t * (b - a));
                P { x: q.x, y: q.y }
            })
        }
        G::Bezier { poles } => sample(&|t| {
            let eval = |[a, b, c, d]: [f64; 4]| {
                let s = 1. - t;
                s * s * s * a + 3. * s * s * t * b + 3. * s * t * t * c + t * t * t * d
            };
            P {
                x: eval(poles.map(|p| p.x)),
                y: eval(poles.map(|p| p.y)),
            }
        }),
        _ => vec![],
    }
}

#[derive(Debug)]
enum Stage {
    Read(Work<Preview>),
    Move(Box<Preview>),
    Insert(Work<(Vec<SketchCurve>, String)>),
}
#[derive(Default, Debug)]
pub(super) struct Import {
    pub browse: bool,
    stage: Option<Stage>,
    before_zoom: Option<super::Camera>,
}
impl Import {
    pub fn track_zoom(&mut self, input: &mut ferritecad_ui::ViewportInput) {
        if matches!(&self.stage,Some(Stage::Move(view)) if view.inspect.is_some()) {
            self.before_zoom.get_or_insert(*input.camera());
        } else if let Some(camera) = self.before_zoom.take() {
            input.restore_camera(camera);
        }
    }
    pub fn active(&self) -> bool {
        self.stage.is_some()
    }
    pub fn paint(
        &self,
        painter: &egui::Painter,
        camera: &ferritecad_viewport::Camera,
        plane: ferritecad_kernel::SketchPlane,
        at: impl Fn([f64; 2]) -> egui::Pos2,
    ) {
        let Some(Stage::Move(preview)) = &self.stage else {
            return;
        };
        // An orthographic camera projects the sketch by an affine map. Measure
        // its basis just once. Tilted perspective views need individual depths.
        let screen = |p| super::geometry::screen(camera, plane, p);
        let direction = camera.direction();
        let normal = plane.normal();
        if (camera.projection_mode() == ferritecad_viewport::Projection::Orthographic
            || direction.map(f64::from) == [normal.x, normal.y, normal.z])
            && let (Some(o), Some(x), Some(y)) = (
                screen(P::ORIGIN),
                screen(P { x: 1., y: 0. }),
                screen(P { x: 0., y: 1. }),
            )
        {
            preview.paint(painter, |q| {
                Some(at(std::array::from_fn(|i| {
                    o[i] + (x[i] - o[i]) * q.x + (y[i] - o[i]) * q.y
                })))
            });
        } else {
            preview.paint(painter, |p| screen(p).map(&at));
        }
    }
    fn place(&mut self) -> Result<()> {
        if matches!(self.stage, Some(Stage::Move(_)))
            && let Some(Stage::Move(preview)) = self.stage.take()
        {
            self.stage = Some(Stage::Insert(Work::start(move |cancel| {
                let (curves, report) = preview.drawing.place_reviewed(
                    preview.pose,
                    preview.join_mm(),
                    preview.policy,
                    cancel,
                )?;
                let summary = report.summary(curves.len());
                Ok((curves, summary))
            })?));
        }
        Ok(())
    }
}
impl Editor {
    pub(crate) fn take_outline_picker(&mut self) -> bool {
        std::mem::take(&mut self.outline.browse)
    }
    pub(crate) fn importing_outline(&self) -> bool {
        self.outline.active()
    }
    pub(crate) fn read_outline(&mut self, path: PathBuf) -> bool {
        let Some(draft) = &mut self.draft else {
            return false;
        };
        if self.outline.active()
            || self.lettering.is_some()
            || self.gesture.is_some()
            || draft.busy()
            || self.links.busy()
            || draft.frame().is_none()
            || draft.pending.is_some()
        {
            return false;
        }
        draft.tool = Tool::Select;
        self.clear_pointer();
        self.status.clear();
        match Work::start(move |cancel| Preview::read(path, cancel)) {
            Ok(work) => self.outline.stage = Some(Stage::Read(work)),
            Err(e) => self.status = e.to_string(),
        }
        true
    }
    pub(super) fn outline_pointer(&mut self, p: P, click: bool) {
        if let Some(Stage::Move(preview)) = &mut self.outline.stage {
            if preview.inspect.is_some() || !preview.current() && preview.checking.is_some() {
                return;
            }
            preview.pointer(p);
            if click && let Err(e) = self.outline.place() {
                self.status = e.to_string();
            }
        }
    }
    fn poll_outline(&mut self) -> Result<()> {
        match &mut self.outline.stage {
            Some(Stage::Move(preview)) => preview.refresh()?,
            Some(Stage::Read(work)) => {
                if let Some(result) = work.poll() {
                    self.outline.stage = Some(Stage::Move(Box::new(result?)));
                }
            }
            Some(Stage::Insert(work)) => {
                if let Some(result) = work.poll() {
                    let (curves, message) = result?;
                    self.outline.stage = None;
                    if let Some(draft) = &mut self.draft {
                        let mut next = draft.state.clone();
                        next.selected.clear();
                        next.curves.extend(curves);
                        if draft.accept(next, true) {
                            self.status = message;
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
    pub(super) fn outline_form(
        &mut self,
        ui: &mut egui::Ui,
        strip: Option<&mut egui::Ui>,
        running: bool,
    ) {
        if let Some(strip) = strip {
            strip.horizontal_centered(|ui| {
                ui.heading("Import outline");
                ui.separator();
                ui.label("Esc to cancel");
            });
        }
        ui.heading("DXF or SVG");
        let mut cancel = ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        let mut insert = false;
        match &mut self.outline.stage {
            Some(Stage::Move(preview)) => {
                insert = ui
                    .add_enabled_ui(!running, |ui| preview.controls(ui, &mut self.zoom_repair))
                    .inner;
            }
            Some(stage) => {
                ui.spinner();
                ui.label(if matches!(stage, Stage::Read(_)) {
                    "Reading outline…"
                } else {
                    "Joining curves…"
                });
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(16));
            }
            None => return,
        }
        cancel |= ui.button("Cancel").clicked();
        if cancel {
            self.outline.stage = None;
        } else if !running {
            let result = if insert {
                self.outline.place()
            } else {
                self.poll_outline()
            };
            if let Err(e) = result {
                self.outline.stage = None;
                self.status = e.to_string();
            }
        }
        if cancel || insert || !self.outline.active() {
            ui.ctx().request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sketch_mode::draft;
    use std::{
        fs,
        time::{Duration, Instant},
    };

    fn editor() -> Editor {
        Editor {
            draft: Some(draft::Draft::new(
                "Outline".into(),
                draft::planes(&[], &[]),
                None,
            )),
            ..Default::default()
        }
    }
    fn wait(e: &mut Editor) {
        let start = Instant::now();
        while matches!(e.outline.stage, Some(Stage::Read(_) | Stage::Insert(_))) {
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "import timed out"
            );
            e.poll_outline().expect("outline");
            std::thread::yield_now();
        }
    }

    #[test]
    fn outline_placement_is_one_undo_and_uses_the_rotated_corner() {
        let folder = tempfile::tempdir().expect("dir");
        let file = folder.path().join("corner.svg");
        fs::write(
            &file,
            r#"<svg width="4mm" height="2mm" viewBox="0 0 4 2"><rect width="4" height="2"/></svg>"#,
        )
        .expect("fixture");
        let mut e = editor();
        assert!(e.read_outline(file.clone()));
        wait(&mut e);
        let Some(Stage::Move(view)) = &mut e.outline.stage else {
            unreachable!()
        };
        assert_eq!(view.checked.strokes.len(), 4);
        view.centre = false;
        view.anchor();
        view.pose.scale = 3.;
        view.pointer(P { x: 10., y: 5. });
        view.rotate = true;
        e.outline_pointer(P { x: 10., y: 10. }, true);
        wait(&mut e);
        let d = e.draft.as_ref().expect("draft");
        assert_eq!(d.undo.len(), 1);
        assert_eq!(d.state.curves.len(), 4);
        let G::Line { start, end } = d.state.curves[0].geometry else {
            unreachable!()
        };
        assert!((start.x - 4.).abs() < 1e-10 && (start.y - 5.).abs() < 1e-10);
        assert!((end.x - 4.).abs() < 1e-10 && (end.y - 17.).abs() < 1e-10);
        let saved = d.state.curves.clone();
        e.history(true);
        assert!(e.draft.as_ref().expect("draft").state.curves.is_empty());
        e.history(false);
        assert_eq!(e.draft.as_ref().expect("draft").state.curves, saved);
        assert!(e.read_outline(file));
        let Some(Stage::Read(work)) = &e.outline.stage else {
            unreachable!()
        };
        let token = work.cancel.clone();
        e.outline.stage = None;
        assert!(token.is_cancelled());
        assert_eq!(e.draft.as_ref().expect("draft").state.curves, saved);
    }

    #[test]
    fn outline_five_thousand_lines_move_before_insertion() {
        use std::fmt::Write;
        let dir = tempfile::tempdir().expect("dir");
        let path = dir.path().join("large.svg");
        let mut svg =
            String::from("<svg width='100mm' height='50mm' viewBox='0 0 100 50'><path d='");
        for i in 0..5000 {
            write!(svg, "M{} {}h.75", i % 100, i / 100).expect("fixture");
        }
        svg.push_str("'/></svg>");
        fs::write(&path, svg).expect("write fixture");
        let mut e = editor();
        let start = Instant::now();
        assert!(e.read_outline(path));
        wait(&mut e);
        let read = start.elapsed();
        assert!(e.draft.as_ref().expect("draft").state.curves.is_empty());
        let ctx = egui::Context::default();
        let plane = e.draft.as_ref().expect("draft").frame().expect("plane");
        let mut camera = ferritecad_viewport::Camera::new();
        camera.resize(1200, 800);
        camera
            .frame(([-55., -55., -5.], [55., 55., 5.]))
            .expect("bounds");
        camera.set_projection(ferritecad_viewport::Projection::Orthographic);
        camera.look_along([0., 0., 1.], [0., 1., 0.]);
        let start = Instant::now();
        for i in 0..30 {
            e.outline_pointer(P { x: i as f64, y: 8. }, false);
            let mut output = ctx.run_ui(Default::default(), |_ui| {
                e.outline
                    .paint(&ctx.debug_painter(), &camera, plane, |[x, y]| {
                        egui::pos2(x as f32, y as f32)
                    });
            });
            output.textures_delta.clear();
            assert!(output.shapes.len() >= 5000);
        }
        let movement = start.elapsed();
        let start = Instant::now();
        e.outline_pointer(P::ORIGIN, true);
        wait(&mut e);
        let insert = start.elapsed();
        eprintln!(
            "5000 lines: read {read:?}, move {:?} per preview, insert {insert:?}",
            movement / 30
        );
        assert_eq!(e.draft.as_ref().expect("draft").state.curves.len(), 5000);
        assert_eq!(e.draft.as_ref().expect("draft").undo.len(), 1);
    }
}
