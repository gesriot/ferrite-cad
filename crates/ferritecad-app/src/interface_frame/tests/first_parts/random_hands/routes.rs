// SPDX-License-Identifier: MIT
//! Play constructive runs interleaved with slips, then branch out from
//! whatever is actually on screen. The actions are also the replay format.
use super::*;
use std::collections::VecDeque;

const EMPTY: &[&str] = &[
    "k;XY;Auto;5 mm;l;:-35,-30;:35,-30;:35,-25;:-25,-25;:-25,30;:-35,30;:-35,-30;Escape;e;=60;Enter;@XY;k;l;:-20,10;:10,-20;Escape;Finish;!Rib…;=5;Positive;Apply",
    "k;XY;Auto;5 mm;l;:0,-35;:10,-35;:10,-15;:15,-15;:15,25;:20,25;:20,40;:0,40;:0,-35;Escape;Finish;r;Enter;5v;a;!Plane…;Tangent;#0,5,15;@XY;Enter;k;!Slot;=6;:0,-5;:0,15;e;=4;Cut;Flip direction;Apply",
    "k;XY;Auto;5 mm;l;:0,-30;:35,-30;:35,35;:0,35;Escape;Finish;e;Escape;!Plane…;Normal;#17,-30,0;Enter;k;c;:0,0;=4;Enter;Finish;!Sweep…;@Sketch 1;Enter",
    "k;XY;Auto;5 mm;c;:20,15;=2;Enter;Finish;!Helix…;=2;Tab;=6;Tab;=8;Enter;@Sketch 1;Enter;Finish",
];

const PLATE: &[&str] = &[
    "@Extrude1;Enter;=20;Enter;7;a;#0,0,10;f;#60,0,10;#60,40,10;+Radius (mm):;=5;Enter;#30,20,20;w;=2;Enter;#30,1,20;k;g;:30,20;=62;Tab;=42;Enter;e;=3;Enter",
    "#30,20,10;w;=2;Enter;5v;a;#30,20,2;k;p;:10,10;:50,10;:50,30;:10,30;Finish;!Boss…;Enter;@Shell;Enter;=3;Whole part;Apply",
];

/// Keep a long session building after its first route. `$` stands for a small
/// size and `%` for a coordinate. A step that finds nothing to act on is
/// passed over, so a continuation does not need to know the part.
const MORE: &[&str] = &[
    "Escape;Escape;k;XY;c;:%,%;=$;Enter;e;=$;Enter",
    "Escape;Escape;k;XY;c;:%,%;=$;Enter;e;=$;Cut;Enter",
    "Escape;Escape;k;XY;g;:%,%;=$;Tab;=$;Enter;e;=$;Enter",
    "Escape;Escape;k;XZ;g;:%,%;=$;Tab;=$;Enter;e;=$;Cut;Flip direction;Enter",
    "Escape;Escape;k;XY;l;:%,%;:%,%;:%,%;Escape;Finish;@Sketch 1;Enter;x;Finish",
    "Escape;Escape;k;YZ;c;:%,%;=$;Enter;r;Enter",
    "Escape;Escape;7;a;pick;f;=1;Enter",
    "Escape;Escape;7;a;pick;c;=0.5;Enter",
    "Escape;Escape;7;a;pick;w;=1;Enter",
    "Escape;Escape;7;a;pick;k;p;:%,%;Finish;h;Enter",
    "Escape;Escape;!Box…;=$;Tab;=$;Tab;=$;Enter",
    "Escape;Escape;!Cylinder…;=$;Tab;=$;Enter",
    "Escape;Escape;!Sphere…;=$;Enter;undo;undo;redo;redo",
    "Escape;Escape;@Extrude1;Enter;=$;Enter",
    "Escape;Escape;@Extrude 1;Enter;=$;Enter",
    "Escape;Escape;@Fillet 1;Enter;=$;Enter",
    "Escape;Escape;@Sketch 1;Enter;!Select;enter-drag;Finish",
    "Escape;Escape;@Sketch 2;Enter;c;:%,%;=$;Enter;Finish",
    "Escape;Escape;@Extrude 1;!Pattern…;Add selected feature;=$;Enter",
    "Escape;Escape;@Extrude 1;!Mirror…;Add selected feature;Enter",
    "Escape;Escape;@Body 1;!Move…;=$;Enter",
    "Escape;Escape;@Body 1;!Copy…;=$;Enter",
    "Escape;Escape;@Extrude 2;Delete;Delete",
    "Escape;Escape;undo;undo;undo;redo;redo;save;close;reopen",
];

pub fn route(seed: u64) -> (&'static str, &'static str, &'static str) {
    if seed >= FIRST_FEATURE {
        return FEATURES[((seed - FIRST_FEATURE) % FEATURES.len() as u64) as usize];
    }
    match seed % 5 {
        0 => (
            "empty",
            "New;Create document",
            EMPTY[((seed / 5) % 4) as usize],
        ),
        1 => (
            "step",
            "New;Create document;Import STEP…;Path to .step or .stp;file;Make all usable parts into Bodies;Read file;Apply",
            "7;a;#5,5,10;k;p;:5,5;h;Enter;@Hole 1;Enter;=8;Enter;7;a;@Open CASCADE;x;XY;XZ;Flip",
        ),
        2 => (
            "drawing",
            "Plate;sheet;Save sheet",
            "Auto;60;delete-drag;undo;redo;double 60;±0.1, +0.2/-0.1 or H7;=2;Tab;=3;Apply;Layout…;A3;Apply;Add view;Right;Section;Vertical cut;Escape;3D model;@Extrude1;Enter;=12;Enter;Sheet 1",
        ),
        3 => ("plate", "Plate", PLATE[((seed / 5) % 2) as usize]),
        _ => (
            "washer",
            "Washer",
            "@Profile;Enter;:8,0;!Diameter;+Value (mm);=30;Set;:20,0;!Diameter;+Value (mm);=80;Set;Finish;@Extrude1;Enter;=10;Enter;7;a;#0,-23,10;k;!Patterns;44 mm;=60;Add pattern;h;Enter",
        ),
    }
}

pub struct Random(pub u64);
impl Random {
    fn number(&mut self, n: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 32) as usize) % n
    }

    fn item<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.number(items.len())]
    }

    fn random_action(&mut self, d: &Driver) -> String {
        let l = &d.lesson;
        let f = &l.frame;
        let w = &f.window;
        let sketch = w.creates.sketch.viewport.active();
        let sheet = w.creates.sketch.sheet.active;
        let roll = self.number(100);
        if roll < 10 && (sheet || sketch) {
            return self
                .item(&["delete-drag", "enter-drag", "escape-drag"])
                .to_string();
        }
        if roll < 21
            && !sheet
            && let Some(op) = self.pick(d)
        {
            return op;
        }
        if roll < 36 {
            let buttons = invariants::widgets(l, true, roll < 24);
            if !buttons.is_empty() {
                let p = self.item(&buttons).center();
                let kind = if roll.is_multiple_of(3) {
                    "twice"
                } else {
                    "at"
                };
                return format!("{kind} {} {}", p.x, p.y);
            }
        }
        if roll < 43 {
            let mut rows = l
                .visible()
                .into_iter()
                .filter(|(_, r)| r.left() < 230. && r.top() > 100. && r.width() > 10.)
                .collect::<Vec<_>>();
            if !rows.is_empty() {
                rows.sort_by(|a, b| a.1.top().total_cmp(&b.1.top()));
                return format!("double @{}", self.item(&rows).0);
            }
        }
        if roll < 55 {
            return self
                .item(&[
                    "undo", "redo", "save", "switch", "open", "close", "reopen", "wide", "resize",
                    "small", "compact", "copy",
                ])
                .to_string();
        }
        if roll < 75 || f.ctx.text_edit_focused() {
            return self
                .item(&[
                    "Enter",
                    "Enter",
                    "Escape",
                    "Escape",
                    "Delete",
                    "Tab",
                    "Backspace",
                    "=5",
                    "=12",
                    "=0",
                    "=2.5",
                    "=7",
                ])
                .to_string();
        }
        if sheet {
            self.item(&[
                "Auto",
                "60",
                "double 60",
                "Length",
                "Section",
                "Layout…",
                "Fit",
                "3D model",
                "Set title",
                "Tolerance…",
                "Add view",
                "Cancel",
                "Apply",
            ])
            .to_string()
        } else if sketch {
            self.item(&[
                "l",
                "r",
                "p",
                "g",
                "c",
                "d",
                "t",
                "o",
                "x",
                "a",
                "h",
                "e",
                "Finish",
                "!Select",
                "!Fix",
                "!Coincident",
                "!Horizontal",
                "!Vertical",
                "!Parallel",
                "!Perpendicular",
                "!Equal",
                "!Tangent",
                "!Symmetric",
                "!Distance",
                "!Patterns",
                "Cancel",
            ])
            .to_string()
        } else if w.creates.busy() {
            self.item(&["Escape", "Enter", "Apply", "Cancel", "Tab", "Delete"])
                .to_string()
        } else {
            self.item(&[
                "k",
                "k",
                "e",
                "w",
                "m",
                "f",
                "c",
                "r",
                "x",
                "a",
                "7",
                "h",
                "q",
                "s",
                "!Box…",
                "!Cylinder…",
                "!Sphere…",
                "!Cone…",
                "!Torus…",
                "Sheet 1",
            ])
            .to_string()
        }
    }

    fn more(&mut self) -> VecDeque<String> {
        let steps = *self.item(MORE);
        steps
            .split(';')
            .map(|step| {
                step.chars()
                    .map(|c| match c {
                        '$' => (1 + self.number(24)).to_string(),
                        '%' => (self.number(61) as i64 - 30).to_string(),
                        c => c.to_string(),
                    })
                    .collect()
            })
            .collect()
    }

    pub fn action(&mut self, d: &Driver, route: &mut VecDeque<String>) -> String {
        if self.number(100) < 86 {
            if route.is_empty() {
                *route = self.more();
            }
            // A bare pick lands wherever the model happens to be shown.
            if let Some(op) = route.pop_front().filter(|op| op != "pick") {
                return op;
            }
            if let Some(op) = self.pick(d) {
                return op;
            }
        }
        self.random_action(d)
    }

    fn pick(&mut self, d: &Driver) -> Option<String> {
        let r = d.lesson.frame.window.input.region();
        if r.is_empty() {
            return None;
        }
        let mut at = |from: u32, size: u32| {
            from as usize + size as usize / 4 + self.number(size as usize / 2 + 1)
        };
        Some(format!(
            "pick {} {}",
            at(r.x(), r.width()),
            at(r.y(), r.height())
        ))
    }

    pub fn rapid(&mut self) -> bool {
        self.number(4) == 0
    }
}

// Preserve the starting documents of earlier recorded sessions.
pub(super) const FIRST_FEATURE: u64 = 10_000;
pub(super) const FEATURES: &[(&str, &str, &str)] = &[
    (
        "sizes",
        "Create sizes from parameters",
        "Copy;first;paste;use-second;use-first;Close;undo;redo;save",
    ),
    (
        "curve",
        "",
        "Add selected feature;Along curve;Pitch to end;Follow tangent;guide;skip;Apply;undo;redo",
    ),
    (
        "svg",
        "New;Create document",
        "k;XY;svg;0.020;=0.05;Enter;Insert;Finish;e;=5;Enter",
    ),
    (
        "dxf",
        "New;Create document",
        "k;XY;dxf;Insert;Finish;e;=8;Enter",
    ),
    (
        "pipe-points",
        "New;Create document",
        "!Pipe…;Add point;Add point;cell 1,0;=60;Add point;cell 2,0;=60;cell 2,1;=50;arrow 4;Apply",
    ),
    (
        "pipe-edge",
        "Plate",
        "7;a;!Pipe…;Edge chain;#30,0,10;Reverse;Apply",
    ),
    (
        "axis",
        "Plate",
        "!Plane…;Point;Apply;!Plane…;Point;+Z (mm);=20;Apply;!Plane…;Axis;@Point 1;@Point 2;Apply",
    ),
    (
        "scale",
        "Plate",
        "@Plate;!Scale…;Compensate for shrinkage;0 %;=1.5 %;Apply;undo;redo",
    ),
    (
        "drawing",
        "Plate;sheet;Save sheet",
        "Auto;Section;Vertical cut;top;Leader note…;Note text;=Deburr;Apply;top;paper;3D model;@Extrude1;Enter;=18;Enter;undo;redo;Sheet 1",
    ),
    (
        "engrave",
        "Plate",
        "7;a;#30,20,10;!Text…;=A;Engrave;Apply text;undo;redo",
    ),
    (
        "thread",
        "New;Create document",
        "!Cylinder…;Enter;#6,-8,10;!Thread…;Left-handed;Designation only;Apply;undo;redo",
    ),
    ("arrow", "Plate", "@Extrude1;Enter;arrow 5;Apply;undo;redo"),
    (
        "snap",
        "",
        "!Snap…;5v;a;#-6,0,0;3v;a;#0,4,10;#0,-6,9;Ledge;Window;Apply;undo;redo",
    ),
    ("honeycomb", "", "!Grid…;5v;a;#30,20,10;Apply;undo;redo"),
    (
        "joint",
        "",
        "!Joint…;4v;a;#0,0,1.5;+Count;=3;Apply;undo;redo",
    ),
    (
        "grid",
        "",
        "!Grid…;5v;a;#30,20,10;Square;Circle;Triangle;Through;Apply;undo;redo",
    ),
    ("lip", "", "!Lip…;5v;a;#0,-18.5,0;Apply;undo;redo"),
    (
        "assembly",
        "Plate",
        "Assembly;!Insert;Plate;!Duplicate;!Move;+X;!Mate;#30,20,10;#110,20,10;undo;redo;save;close;reopen",
    ),
];
