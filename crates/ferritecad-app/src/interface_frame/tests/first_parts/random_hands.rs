// SPDX-License-Identifier: MIT
//! Reproducible, interrupted window sessions. Keep all files inside the lesson.
//! Run the ignored test for the longer sweep. FCAD_SEED and FCAD_SESSIONS
//! select a range of sessions, FCAD_ACTIONS their length (100). For example, pass
//! `--ignored --nocapture --test-threads=1 random_hands::extended` to
//! the viewer test binary with FCAD_SEED=20 FCAD_SESSIONS=10.
//! Start at FCAD_SEED=10000 to cycle through the feature forms.
//! FCAD_REPLAY accepts the JSON trace printed on failure, using the same
//! seed for the initial document. Each pair is an action and whether to
//! defer pending replies. Set FCAD_SHRINK=1 to minimize a failing replay.
use super::*;
use driver::Driver;
use egui::{Pos2, pos2, vec2};
use std::path::PathBuf;

mod driver;
mod features;
mod input;
mod invariants;
mod routes;

/// A window that does not answer for this long is frozen. Hosted runners draw
/// in software and can pause longer than a person's computer.
fn limit() -> Duration {
    Duration::from_secs(if std::env::var_os("CI").is_some() {
        60
    } else {
        10
    })
}

type Step = (String, bool);

enum Progress {
    Started(Step),
    Missed,
    Settling,
    Rendered,
    Closing,
    Done,
}

fn session(seed: u64, count: usize, replay: Option<Vec<Step>>, progress: &mpsc::Sender<Progress>) {
    let Some(lesson) = Lesson::new() else { return };
    let mut d = Driver::new(lesson);
    let (name, init, steps) = routes::route(seed);
    d.prepare(name);
    let check = |d: &mut Driver| {
        // The extra cold rebuild is not part of the window's response time.
        drop(d.lesson.draw_frame(d.size));
        progress.send(Progress::Rendered).expect("watch");
        d.checks.check(&mut d.lesson, d.size);
    };
    if matches!(name, "sizes" | "curve") {
        check(&mut d);
    }
    for op in init.split(';').filter(|s| !s.is_empty()) {
        progress.send(Progress::Settling).expect("watch");
        assert!(d.act(op), "setup {op}");
        d.settle();
        check(&mut d);
    }
    let w = &d.lesson.frame.window;
    let s = w.scene.edit_source.as_ref().expect("start");
    match name {
        "empty" | "svg" | "dxf" | "pipe-points" | "thread" => assert!(s.objects.is_empty()),
        "step" => assert!(s.objects.iter().any(|o| matches!(
            o.payload,
            ferritecad_document::ObjectPayload::ImportedStep(_)
        ))),
        "drawing" => assert!(w.creates.sketch.sheet.active && s.drawing.is_some()),
        _ => assert!(!d.lesson.frame.snapshot.is_empty()),
    }
    let mut route = steps.split(';').map(str::to_owned).collect();
    let mut rng = routes::Random(seed);
    let mut n = 0;
    let start = Instant::now();
    let initial = d.edits;
    d.clicks.clear();
    let mut before_reply = 0;
    let mut trace = replay.map(Vec::into_iter);
    while n < count {
        let (op, rapid) = if let Some(trace) = &mut trace {
            let Some(step) = trace.next() else { break };
            step
        } else {
            (rng.action(&d, &mut route), rng.rapid())
        };
        let op = if d.confirmation.is_some() {
            "Cancel".to_owned()
        } else {
            op
        };
        let waiting = d.waiting();
        progress
            .send(Progress::Started((op.clone(), rapid)))
            .expect("watch");
        if !d.act(&op) {
            progress.send(Progress::Missed).expect("watch");
            continue;
        }
        if rapid {
            d.frame(vec![])
        } else {
            d.settle()
        }
        check(&mut d);
        before_reply += usize::from(waiting);
        if trace.is_none() {
            eprintln!(
                "ACTION {seed} {n} {}",
                json!([op, rapid, waiting, d.clicks, d.edits - initial])
            );
        }
        d.clicks.clear();
        n += 1;
    }
    if d.waiting() {
        progress.send(Progress::Settling).expect("watch");
        d.settle();
        check(&mut d);
    }
    if trace.is_some() {
        d.lesson.capture("replay");
    } else {
        eprintln!(
            "END {seed} {name} {n} {} {before_reply} {:?}",
            d.edits - initial,
            start.elapsed()
        );
    }
    progress.send(Progress::Closing).expect("watch");
    drop(d);
}

// A timer on the event loop cannot detect an event loop that never returns.
fn run(
    seed: u64,
    count: usize,
    replay: Option<Vec<Step>>,
) -> std::result::Result<(), (String, Vec<Step>)> {
    let (tx, rx) = mpsc::channel();
    let thread = std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || {
            session(seed, count, replay, &tx);
            let _ = tx.send(Progress::Done);
        })
        .expect("window thread");
    let mut trace = Vec::new();
    let mut stage = "window setup";
    let limit = limit();
    loop {
        match rx.recv_timeout(limit) {
            Ok(Progress::Started(step)) => {
                stage = "window response";
                trace.push(step);
            }
            Ok(Progress::Settling) => stage = "window response",
            Ok(Progress::Rendered) => stage = "document check",
            Ok(Progress::Closing) => stage = "window closing",
            Ok(Progress::Missed) => {
                trace.pop();
            }
            Ok(Progress::Done) => {
                thread.join().expect("finished");
                return Ok(());
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                let payload = thread.join().expect_err("panic");
                let text = payload
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| payload.downcast_ref::<&str>().copied())
                    .unwrap_or("window panic");
                let line = text.lines().next().unwrap_or_default();
                let kind = ["button outside window", "form text"]
                    .into_iter()
                    .find(|prefix| line.starts_with(prefix))
                    .unwrap_or(line);
                return Err((kind.to_owned(), trace));
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                return Err((
                    format!("{} s timeout during {stage}", limit.as_secs()),
                    trace,
                ));
            }
        }
    }
}

fn reduce(mut steps: Vec<Step>, mut fails: impl FnMut(Vec<Step>) -> bool) -> Vec<Step> {
    let mut chunk = steps.len().div_ceil(2);
    while chunk > 0 {
        let mut i = 0;
        while i + chunk <= steps.len() {
            let mut shorter = steps.clone();
            shorter.drain(i..i + chunk);
            if fails(shorter.clone()) {
                steps = shorter
            } else {
                i += chunk
            }
        }
        chunk /= 2;
    }
    steps
}

fn exercise(seed: u64, count: usize, replay: Option<Vec<Step>>) {
    if let Err((error, mut trace)) = run(seed, count, replay) {
        eprintln!("FAIL {seed} {}", json!(trace));
        if std::env::var_os("FCAD_SHRINK").is_some() && !error.contains(" s timeout during ") {
            trace = reduce(trace, |steps| {
                run(seed, count, Some(steps)).is_err_and(|(why, _)| why == error)
            });
        }
        panic!("seed {seed} {error} replay {}", json!(trace));
    }
}

#[test]
fn assembly_insert_move_mate_undo_save_reopen() {
    let Some(lesson) = Lesson::new() else { return };
    let mut d = Driver::new(lesson);
    d.settle();
    let (_, init, steps) = routes::FEATURES
        .iter()
        .find(|(name, ..)| *name == "assembly")
        .expect("assembly");
    play(&mut d, init);
    play(&mut d, steps);
    let a = d
        .lesson
        .frame
        .window
        .scene
        .edit_source
        .as_ref()
        .expect("reopened")
        .assembly
        .as_ref()
        .expect("assembly");
    assert_eq!((a.instances.len(), a.mates.len()), (2, 1));
    assert_eq!(a.instances[1].placement.rows()[0][3], 80.);
}

#[test]
fn interrupted_edits() {
    for seed in [0, 1, 2] {
        exercise(seed, 14, None)
    }
}

fn play(d: &mut Driver, script: &str) {
    for step in script.split(';') {
        let rapid = step.starts_with('~');
        let op = step.trim_start_matches('~');
        assert!(d.act(op), "{op}");
        if rapid {
            d.frame(vec![]);
            assert!(d.waiting());
        } else {
            d.settle();
        }
        drop(d.lesson.draw_frame(d.size));
        d.checks.check(&mut d.lesson, d.size);
    }
}

#[test]
fn sketch_chamfer_keeps_both_distances_in_a_narrow_panel() {
    let Some(lesson) = Lesson::new() else { return };
    let mut d = Driver::new(lesson);
    d.settle();
    play(&mut d, "New;Create document;k;XY;!Chamfer");
    assert!(d.act("small"));
    d.settle();
    d.lesson.capture("chamfer-narrow");
    d.checks.check(&mut d.lesson, d.size);
    let label = d.lesson.rect("Offset (mm)");
    assert!(
        invariants::widgets(&d.lesson, true, true).iter().any(|r| {
            r.left() > label.right() && r.y_range().contains(label.center().y) && r.width() >= 50.
        }),
        "missing offset field"
    );
    play(&mut d, "Two distances");
    d.lesson.rect("Second (mm)");
    d.lesson.capture("chamfer-second");
}

#[test]
fn the_shortcut_list_keeps_its_button_in_the_smallest_window() {
    let Some(lesson) = Lesson::new() else { return };
    let mut d = Driver::new(lesson);
    d.settle();
    crate::ribbon::keys::send(&d.lesson.frame.ctx, '?');
    d.settle();
    d.lesson.click(d.lesson.rect("Close"));
    assert!(d.act("small"));
    d.settle();
    // The first frame still centres the list by its size in the large window.
    crate::ribbon::keys::send(&d.lesson.frame.ctx, '?');
    d.frame(vec![]);
    d.lesson.rect("Keyboard shortcuts");
    d.checks.check(&mut d.lesson, d.size);
    d.settle();
    d.checks.check(&mut d.lesson, d.size);
}

#[test]
fn edit_then_save_and_return_to_the_same_tab() {
    let Some(lesson) = Lesson::new() else { return };
    let mut d = Driver::new(lesson);
    d.settle();
    play(
        &mut d,
        "Plate;@Extrude1;Enter;=20;~Enter;close;save;undo;redo;open;switch;@XY;Delete",
    );
    d.lesson.rect("Cannot delete XY");
    d.lesson.capture("dependent-plane");
    assert_eq!(d.edits, 1);
    let w = &d.lesson.frame.window;
    assert!(!w.sessions.dirty());
    assert_eq!(w.tabs.count(), 2);
    assert_eq!(d.lesson.frame.snapshot.bounds().expect("plate").1[2], 20.);
}

#[test]
#[ignore = "long seeded window run"]
fn extended() {
    let start = std::env::var("FCAD_SEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if let Ok(json) = std::env::var("FCAD_REPLAY") {
        exercise(
            start,
            usize::MAX,
            Some(serde_json::from_str(&json).expect("trace")),
        );
        return;
    }
    let number = |name: &str, default: u64| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    let actions = number("FCAD_ACTIONS", 100) as usize;
    for seed in start..start + number("FCAD_SESSIONS", 200) {
        exercise(seed, actions, None)
    }
}
