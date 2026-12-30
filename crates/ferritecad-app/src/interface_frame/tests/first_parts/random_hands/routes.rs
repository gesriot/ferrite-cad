// SPDX-License-Identifier: MIT
//! Play constructive runs interleaved with slips, then branch out from
//! whatever is actually on screen. The actions are also the replay format.
use super::*;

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

pub fn route(seed: u64) -> (&'static str, &'static str, &'static str) {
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
        if roll < 21 && !sheet {
            let r = w.input.region();
            if !r.is_empty() {
                let x = r.x() as usize
                    + r.width() as usize / 4
                    + self.number(r.width() as usize / 2 + 1);
                let y = r.y() as usize
                    + r.height() as usize / 4
                    + self.number(r.height() as usize / 2 + 1);
                return format!("pick {x} {y}");
            }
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

    pub fn action(&mut self, d: &Driver, route: &mut std::str::Split<'_, char>) -> String {
        if self.number(100) < 86
            && let Some(op) = route.next()
        {
            return op.into();
        }
        self.random_action(d)
    }

    pub fn rapid(&mut self) -> bool {
        self.number(4) == 0
    }
}
