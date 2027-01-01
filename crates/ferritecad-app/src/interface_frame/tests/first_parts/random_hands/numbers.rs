// SPDX-License-Identifier: MIT
//! Use the same widget tree that keyboard navigation sees. Each character
//! gets a separate frame, with idle passes for revalidation in between.
use super::*;
use crate::interface_frame::tests::number_entry;

fn fields(d: &Driver) -> Vec<egui::Id> {
    number_entry::fields(&d.lesson.frame.ctx, &d.lesson.output)
}

fn type_number(d: &mut Driver, id: egui::Id, form: &str) {
    let ctx = d.lesson.frame.ctx.clone();
    number_entry::type_number(&ctx, id, form, |events| {
        d.frame(events);
        d.settle();
        number_entry::shown(&ctx, id, &d.lesson.output)
    });
}

fn check_form(name: &str, setup: &str) -> Option<usize> {
    let mut d = Driver::new(Lesson::new()?);
    d.prepare(name);
    for op in setup.split(';').filter(|s| !s.is_empty()) {
        assert!(d.act(op), "{name} missing {op}");
        d.settle();
    }
    let mut count = fields(&d).len();
    if setup == "Create sizes from parameters" || setup == "depth" {
        // Editing a size disables the parameter form below it.
        // Check those controls separately with a clean table.
        assert!(count >= 2);
        count = 2;
    }
    eprintln!("{name}: {count} fields");
    assert!(count > 0, "{name} has no fields");
    for index in 0..count {
        // Validation of other inputs can change the layout before
        // focusing the next field. Once focused, its id must stay put.
        let id = fields(&d)[index];
        type_number(&mut d, id, &format!("{name} field {}", index + 1));
    }
    Some(count)
}

#[test]
fn outline_numeric_fields_keep_focus_through_individual_keystrokes() {
    for format in ["svg", "dxf"] {
        let setup = format!("New;Create document;k;XY;{format}");
        if let Some(count) = check_form(format, &setup) {
            assert_eq!(count, 6);
        }
    }
}

#[test]
fn numeric_fields_keep_focus_across_forms() {
    for (name, setup) in [
        (
            "snap",
            "!Snap…;5v;a;#-6,0,0;3v;a;#0,4,10;#0,-6,9;Position;+Count;=3",
        ),
        ("joint", "!Joint…;4v;a;#0,0,1.5;By width"),
        ("draft", "Plate;7;a;#30,20,10;!Draft…"),
        ("move-face", "Plate;7;a;#30,20,10;!Move faces…"),
        ("cut", "Plate;7;a;#30,20,10;!Cut…"),
        ("chamfer-corner", "New;Create document;k;XY;!Chamfer"),
        ("sizes", "depth"),
        ("shrink", "Plate;@Plate;!Scale…;Compensate for shrinkage"),
        ("line-length", "New;Create document;k;XY;l;:0,0"),
        ("plane-offset", "Plate;!Plane…"),
        ("chamfer", "Plate;7;a;#0,0,10;c;#60,0,10;#60,40,10"),
        ("material", "Plate;@Plate;Material"),
        (
            "revolve",
            "New;Create document;k;XY;c;:20,15;=2;Enter;Finish;r;Angle (deg)",
        ),
        ("polygon", "New;Create document;k;XY;!Polygon"),
        ("offset", "Washer;@Profile;Enter;:8,0;!Offset"),
        ("corner", "New;Create document;k;XY;!Fillet"),
        ("constraint", "Washer;@Profile;Enter;:8,0;!Diameter"),
        ("sketch-pattern", "Plate;7;a;#30,20,10;k;!Patterns"),
        ("pattern", "Plate;@Extrude1;!Pattern…;Add selected feature"),
        (
            "circular-pattern",
            "Plate;@Extrude1;!Pattern…;Add selected feature;Circular",
        ),
        (
            "rib",
            "New;Create document;k;XY;Auto;5 mm;l;:-35,-30;:35,-30;:35,-25;:-25,-25;:-25,30;:-35,30;:-35,-30;Escape;e;=60;Enter;@XY;k;l;:-20,10;:10,-20;Escape;Finish;!Rib…",
        ),
        ("sheet", "Plate;sheet;Save sheet;Layout…"),
        ("dimension", "Plate;sheet;Save sheet;Auto;60;double 60"),
        ("sizes", "Create sizes from parameters"),
        ("sizes", ""),
        ("sample", "New;Sample plate (a template with a fixed shape)"),
        ("box", "New;Create document;!Box…"),
        ("cylinder", "New;Create document;!Cylinder…"),
        ("sphere", "New;Create document;!Sphere…"),
        ("cone", "New;Create document;!Cone…"),
        ("torus", "New;Create document;!Torus…"),
        ("extrude", "Plate;@Extrude1;Enter"),
        ("fillet", "Plate;7;a;#0,0,10;f;#60,0,10;#60,40,10"),
        ("variable-fillet", "Plate;7;a;#0,0,10;f;Variable radius"),
        ("rotate", "Plate;@Plate;!Move…;Rotate"),
        (
            "counterbore",
            "Plate;7;a;#30,20,10;k;p;:30,20;Finish;h;Blind;Counterbore",
        ),
        (
            "countersink",
            "Plate;7;a;#30,20,10;k;p;:30,20;Finish;h;Blind;Countersink",
        ),
        ("shell", "Plate;#30,20,10;w"),
        ("scale", "Plate;@Plate;!Scale…;Per axis"),
        ("move", "Plate;@Plate;!Move…"),
        ("copy", "Plate;@Plate;!Copy…"),
        ("plane", "Plate;!Plane…;Point"),
        (
            "pipe",
            "New;Create document;!Pipe…;Add point;Add point;Add point",
        ),
        (
            "thread",
            "New;Create document;!Cylinder…;Enter;#6,-8,10;!Thread…;Length",
        ),
        ("grid", "!Grid…;5v;a;#30,20,10;Square"),
        ("honeycomb", "!Grid…;5v;a;#30,20,10"),
        ("lip", "!Lip…;5v;a;#0,-18.5,0"),
        ("joint", "!Joint…;4v;a;#0,0,1.5"),
        ("snap", "!Snap…;5v;a;#-6,0,0;3v;a;#0,4,10;#0,-6,9"),
        ("curve", "Add selected feature;Along curve;Pitch to end"),
        ("engrave", "Plate;7;a;#30,20,10;!Text…;Engrave"),
        ("slot", "New;Create document;k;XY;!Slot"),
        ("circle", "New;Create document;k;XY;c;:20,15"),
        ("rectangle", "New;Create document;k;XY;g;:0,0"),
        (
            "helix",
            "New;Create document;k;XY;c;:20,15;=2;Enter;Finish;!Helix…",
        ),
        ("hole", "Plate;7;a;#30,20,10;k;p;:30,20;Finish;h"),
        ("boss", "Plate;7;a;#30,20,10;k;p;:30,20;Finish;!Boss…"),
    ] {
        check_form(name, setup);
    }
}

#[test]
fn outline_width_commits_only_after_the_last_digit() {
    let Some(mut l) = Lesson::new() else { return };
    l.frame.ctx.enable_accesskit();
    start_outline(
        &mut l,
        r#"<svg width="60mm" height="34mm" viewBox="0 0 60 34"><path d="M0 0H60V34H0Z"/></svg>"#,
    );
    let mut d = Driver::new(l);
    d.settle();
    let ids = fields(&d);
    let ctx = d.lesson.frame.ctx.clone();
    let width = ctx.read_response(ids[1]).expect("width").rect;
    d.lesson.click(width);
    d.settle();
    let height = |d: &Driver| {
        let rect = ctx.read_response(ids[2]).expect("height").rect;
        d.lesson
            .visible()
            .into_iter()
            .find(|(_, r)| rect.contains(r.center()))
            .expect("height digits")
            .0
            .to_owned()
    };
    let old_height = height(&d);
    for digit in ["4", "0", ".", "5"] {
        d.frame(vec![Event::Text(digit.into())]);
        d.settle();
        assert_eq!(ctx.memory(|m| m.focused()), Some(ids[1]));
        assert_eq!(height(&d), old_height);
    }
    d.lesson.capture("outline-width");
    d.lesson.key(Key::Enter, Modifiers::NONE);
    d.settle();
    assert_ne!(height(&d), old_height);
    assert!(
        d.lesson
            .visible()
            .iter()
            .any(|(s, _)| s.starts_with("40.5"))
    );
}

#[test]
fn numeric_fields_keep_focus_in_mesh_export() {
    let Some(mut l) = Lesson::new() else { return };
    l.settle();
    for label in ["Plate", "File", "Export STL…", "Custom accuracy"] {
        l.click(l.rect(label));
        l.settle();
    }
    let mut d = Driver::new(l);
    d.settle();
    let inputs = fields(&d);
    assert_eq!(inputs.len(), 2);
    for id in inputs {
        type_number(&mut d, id, "mesh accuracy");
    }
}
