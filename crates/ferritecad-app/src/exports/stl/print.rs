// SPDX-License-Identifier: MIT
use super::*;
use std::collections::HashMap;

type Counts = HashMap<ExportSource, usize>;

#[derive(Default)]
pub(super) struct Preview {
    params: Option<TessellationParams>,
    work: Option<(CancelToken, JoinHandle<Result<Counts>>)>,
    counts: Option<std::result::Result<Counts, String>>,
}

impl Drop for Preview {
    fn drop(&mut self) {
        if let Some((cancel, worker)) = self.work.take() {
            cancel.cancel();
            let _ = worker.join();
        }
    }
}

impl Exports {
    pub(crate) fn count_triangles(&mut self, ctx: &egui::Context) {
        let Some(form) = self.stl_form.as_ref() else {
            return;
        };
        if form.shown.selected.is_empty()
            && !form.shown.imports.iter().any(|(_, selected)| *selected)
        {
            return;
        }
        let lang = ferritecad_ui::Language::of(ctx);
        let Some(intent) = self.stl_intent(lang) else {
            return;
        };
        let form = self.stl_form.as_mut().expect("active form");
        let preview = &mut form.preview;
        let params = intent.params;
        let sources = intent.sources();
        if preview.params != Some(params) {
            if let Some((cancel, _)) = &preview.work {
                cancel.cancel();
            } else {
                preview.params = Some(params);
                preview.counts = None;
                let context = OperationContext::default();
                preview.work = Some((
                    context.cancel().clone(),
                    std::thread::spawn(move || {
                        let scene = ferritecad_scene::print_scene(
                            &intent.document,
                            &mut OcctKernel::new()?,
                            |k, b| k.import_step(b),
                            &params,
                            &context,
                        )?;
                        let mut counts = Counts::new();
                        for node in scene.nodes() {
                            let def = &scene.definitions()[node.definition.index()];
                            if let Some(mesh) = def.geometry.mesh() {
                                *counts.entry(def.source.clone()).or_default() +=
                                    mesh.triangle_count();
                            }
                        }
                        Ok(counts)
                    }),
                ));
            }
        }
        if let Some((_, worker)) = &preview.work {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
            if worker.is_finished() {
                let (cancel, worker) = preview.work.take().expect("checked above");
                let result = worker.join();
                if cancel.is_cancelled() {
                    preview.params = None;
                    return;
                }
                preview.counts = Some(match result {
                    Ok(answer) => answer.map_err(|e| e.to_string()),
                    Err(_) => Err(crate::language::tr!(lang, "Could not count triangles.").into()),
                });
            }
        }
        let count = match &preview.counts {
            Some(Ok(counts)) if preview.params == Some(params) => sources
                .iter()
                .map(|source| counts.get(source).copied())
                .sum::<Option<usize>>()
                .map_or_else(
                    || {
                        ferritecad_ui::Text::new("Missing geometry", "Нет геометрии")
                            .get(lang)
                            .to_owned()
                    },
                    |n| match lang {
                        ferritecad_ui::Language::English => format!("{n} triangles"),
                        ferritecad_ui::Language::Russian => {
                            let word = match ferritecad_ui::plural_ru(n as u64) {
                                ferritecad_ui::PluralRu::One => "треугольник",
                                ferritecad_ui::PluralRu::Few => "треугольника",
                                ferritecad_ui::PluralRu::Many => "треугольников",
                            };
                            format!("{n} {word}")
                        }
                    },
                ),
            Some(Err(message)) => message.clone(),
            _ => crate::language::tr!(lang, "Counting triangles…").into(),
        };
        form.shown.count = format!(
            "{} {} · {count}",
            params.linear_deflection(),
            ferritecad_types::Unit::Millimeter
        );
    }
}

pub(crate) fn run_print(
    intent: &StlIntent,
    destination: &Path,
    replace: bool,
    context: &OperationContext,
) -> Result<three_mf::Report> {
    if !destination
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("3mf"))
    {
        return Err(CadError::input("Choose a filename ending in .3mf."));
    }
    three_mf::export(
        three_mf::Request {
            document: &intent.document,
            destination,
            existing: existing(replace),
            selection: three_mf::Selection::Sources(&intent.sources()),
            params: intent.params,
        },
        &mut OcctKernel::new()?,
        |k, b| k.import_step(b),
        context,
    )
}

pub(crate) fn finish_print(
    exports: &mut Exports,
    input: &mut ViewportInput,
    generation: ExportGeneration,
    destination: &Path,
    open: bool,
    result: Result<three_mf::Report>,
) {
    let requested = open && exports.accepts(generation) && exports.running();
    let outcome = result.map(|report| {
        let open_failed = requested && open_in_default_app(destination).is_err();
        ExportStatus::WroteThreeMf {
            destination: display(destination),
            triangles: report.triangles,
            open_failed,
        }
    });
    finish_outcome(exports, input, generation, outcome);
}

pub(crate) fn open_in_default_app(path: &Path) -> std::io::Result<()> {
    let path = std::path::absolute(path)?;
    let launcher = if cfg!(target_os = "macos") {
        "/usr/bin/open"
    } else if cfg!(windows) {
        "explorer.exe"
    } else {
        "xdg-open"
    };
    let mut child = std::process::Command::new(launcher).arg(path).spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
