// SPDX-License-Identifier: MIT
use ferritecad_document::{Document, EditChange as E, ObjectPayload, SizeTable};
use ferritecad_types::{Dimension, ObjectId, Result};

fn add(object: ObjectId, name: &str, text: &str) -> E {
    E::AddParameter {
        object,
        name: name.into(),
        dimension: Dimension::Length,
        expression: text.into(),
    }
}
fn value(doc: &Document, id: ObjectId) -> Result<f64> {
    let ObjectPayload::Parameter(p) = doc.object(id)?.expect("parameter").payload else {
        unreachable!()
    };
    Ok(p.expression.value())
}
fn csv(doc: &Document, text: &str) -> Result<E> {
    Ok(E::SetSizes(Box::new(SizeTable::from_csv(
        text,
        &doc.objects()?,
        doc.sizes()?.as_ref(),
    )?)))
}

#[test]
fn empty_cell_inherits_base_even_after_edits_and_rename() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("sizes.fcad");
    let mut doc = Document::create(&path)?;
    let (a, b) = (ObjectId::new(), ObjectId::new());
    doc.write_changes(&[add(a, "stock", "3 mm"), add(b, "width", "stock * 2")])?;
    doc.close()?;
    let bytes = std::fs::read(&path)?;
    let mut doc = Document::open(&path)?;
    assert_eq!(doc.sizes()?, None);
    assert_eq!(bytes, std::fs::read(&path)?);
    doc.write_changes(&[csv(&doc, "Size,width\nM4,stock * 4\nM3,\nM5,stock * 5")?])?;
    assert_eq!(value(&doc, b)?, 12.);
    doc.write_changes(&[
        E::SetParameter {
            object: b,
            expression: "stock + 1 mm".into(),
        },
        E::SetParameter {
            object: a,
            expression: "5 mm".into(),
        },
        E::RenameParameter {
            object: a,
            name: "plate".into(),
        },
    ])?;
    assert_eq!(value(&doc, b)?, 6.);
    doc.close()?;
    let mut doc = Document::open(&path)?;
    let mut t = doc.sizes()?.expect("table");
    assert_eq!(t.rows[0].cells, ["plate + 1 mm"]);
    assert_eq!(t.rows[2].cells, ["plate * 5"]);
    assert_eq!(t.base(0), Some("plate * 2"));
    doc.write_changes(&[t.selected("M3")?])?;
    assert_eq!(value(&doc, b)?, 10.);
    doc.write_changes(&[t.selected("M5")?])?;
    assert_eq!(value(&doc, b)?, 25.);
    t.remove_column(0);
    doc.write_changes(&[E::SetSizes(Box::new(t))])?;
    assert_eq!(value(&doc, b)?, 10.);
    Ok(())
}

#[test]
fn csv_round_trip_thousand_rows_and_atomic_refusals() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("sizes.fcad"))?;
    let a = ObjectId::new();
    doc.write_changes(&[add(a, "bore", "4 mm")])?;
    let mut text = String::from("\u{feff}Size;bore\r\n");
    for i in 1..=1000 {
        text.push_str(&format!("\"M{i}, \"\"large\"\";\";{i},5 mm\r\n"));
    }
    doc.write_changes(&[csv(&doc, &text)?])?;
    let t = doc.sizes()?.expect("saved");
    assert_eq!(t.rows.len(), 1000);
    assert_eq!(value(&doc, a)?, 1.5);
    for semicolon in [false, true] {
        let out = t.to_csv(&doc.objects()?, semicolon)?;
        let back = SizeTable::from_csv(&out, &doc.objects()?, Some(&t))?;
        assert_eq!(back.rows, t.rows);
        assert_eq!(back.columns, t.columns);
    }
    let before = doc.content_version()?;
    for (s, r, c) in [
        ("Size,none\nM,3", 1, 2),
        ("Size,bore\nM,2\nX,45 deg", 3, 2),
        ("Size,bore\nM,2\nM,1", 3, 1),
        ("Size,bore\nM,2\nX,1 / 0", 3, 2),
        ("Size,bore\nM,2\nX,bore", 3, 2),
        ("Size,bore\nM,2\nX,missing", 3, 2),
        ("Size,bore\nM,2\nX,\"3", 3, 2),
        ("Size,bore\nM,3,7", 2, 3),
    ] {
        let err = csv(&doc, s)
            .and_then(|e| doc.write_changes(&[e]))
            .expect_err("malformed CSV");
        assert!(
            err.to_string().contains(&format!("row {r}, column {c}")),
            "{err}"
        );
        assert_eq!(doc.content_version()?, before);
    }
    Ok(())
}

#[test]
fn raw_changes_and_removals_cannot_leave_dangling_size_inputs() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let mut doc = Document::create(dir.path().join("sizes.fcad"))?;
    let (a, b) = (ObjectId::new(), ObjectId::new());
    doc.write_changes(&[add(a, "stock", "3 mm"), add(b, "width", "2 mm")])?;
    doc.write_changes(&[csv(&doc, "Size,width\nA,5\nB,stock * 3")?])?;
    let before = doc.content_version()?;
    assert!(doc.write_changes(&[E::RemoveObject { object: a }]).is_err());
    assert!(doc.write_changes(&[E::RemoveObject { object: b }]).is_err());
    let mut object = doc.object(b)?.expect("width");
    let ObjectPayload::Parameter(p) = &mut object.payload else {
        unreachable!()
    };
    p.expression = ferritecad_document::Expression::constant(7.)?;
    assert!(
        doc.write(|w| w.put_object(
            b,
            object.parent,
            object.ordinal,
            object.name.as_deref(),
            &object.payload
        ))
        .is_err()
    );
    assert_eq!(doc.content_version()?, before);
    Ok(())
}
