// SPDX-License-Identifier: MIT
use super::*;
use crate::{ObjectPayload, Sketch, SketchCurve, SketchGeometry};
use ferritecad_types::ObjectId;

// Minimal TrueType face. '+' is two clockwise bars, each 200 by 1000.
// They overlap in a 200 by 200 square. No OS font installation is needed.
fn cross_font() -> Vec<u8> {
    fn words(values: &[i16]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }
    let mut head = vec![0; 54];
    head[18..20].copy_from_slice(&1000u16.to_be_bytes());
    let mut hhea = vec![0; 36];
    hhea[4..6].copy_from_slice(&1000u16.to_be_bytes());
    hhea[35] = 2;
    let mut glyph = words(&[2, 0, 0, 1000, 1000, 3, 7, 0]);
    glyph.extend([1; 8]);
    glyph.extend(words(&[400, 0, 200, 0, -600, 0, 1000, 0]));
    glyph.extend(words(&[0, 1000, 0, -1000, 400, 200, 0, -200]));
    let cmap = words(&[
        0, 1, 3, 1, 0, 12, 4, 32, 0, 4, 4, 1, 0, 43, -1, 0, 43, -1, -42, 1, 0, 0,
    ]);
    let tables = [
        (b"cmap", cmap),
        (b"glyf", glyph),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", words(&[1000, 0, 1000, 0])),
        (b"loca", words(&[0, 0, 28])),
        (b"maxp", words(&[0, 0x5000, 2])),
    ];
    let mut directory = words(&[1, 0, 7, 64, 2, 48]);
    let mut data = vec![];
    for (tag, table) in tables {
        directory.extend(tag);
        directory.extend([0; 4]);
        directory.extend(((124 + data.len()) as u32).to_be_bytes());
        directory.extend((table.len() as u32).to_be_bytes());
        data.extend(table);
        data.resize(data.len().next_multiple_of(4), 0);
    }
    directory.extend(data);
    directory
}

#[test]
fn text_overlapping_glyph_keeps_the_shared_square() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("bars.ttf");
    std::fs::write(&path, cross_font())?;
    let data = FontData::open(&path, 0)?;
    let t = SketchText::new(
        "+",
        &data,
        Expression::constant(10.)?,
        Expression::constant(0.)?,
    )?;
    let edges = t.boundaries(Id::new(), P::ORIGIN)?;
    assert_eq!(edges.len(), 12);
    let area = edges
        .iter()
        .map(|(_, [a, _, _, b])| a.x * b.y - a.y * b.x)
        .sum::<f64>()
        .abs()
        / 2.;
    assert!((area - 36.).abs() < 1e-8, "area {area}");
    Ok(())
}
#[test]
fn text_missing_changed_and_broken_font() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("custom.ttf");
    let mut bytes = UBUNTU.to_vec();
    // Distinguish a local file from the built-in version without relying
    // on any particular installed face.
    bytes.extend_from_slice(&[0; 4]);
    std::fs::write(&path, bytes)?;
    let font = FontData::open(&path, 0)?;
    let text = SketchText::new(
        "Кухня",
        &font,
        Expression::constant(4.)?,
        Expression::constant(0.)?,
    )?;
    let id = Id::new();
    let before = text.boundaries(id, P::ORIGIN)?;
    let object = ObjectPayload::Sketch(Sketch {
        plane: ObjectId::new(),
        curves: vec![SketchCurve {
            id,
            construction: false,
            projection: None,
            geometry: SketchGeometry::Text {
                at: P::ORIGIN,
                text: Box::new(text),
            },
        }],
        constraints: vec![],
    });
    let saved = object.to_storage_bytes()?;
    drop(font);
    std::fs::remove_file(&path)?;
    assert!(FontData::open(&path, 0).is_err());
    let ObjectPayload::Sketch(sketch) = ObjectPayload::from_storage_bytes(&saved)? else {
        unreachable!()
    };
    let SketchGeometry::Text { text, .. } = &sketch.curves[0].geometry else {
        unreachable!()
    };
    assert_eq!(text.boundaries(id, P::ORIGIN)?, before);
    assert!(text.edited("Кухня!", None, false).is_err());
    assert!(
        text.edited("Кухня!", Some(&FontData::ubuntu()), false)
            .is_err()
    );
    assert_eq!(
        text.edited("Кухня", None, false)?
            .boundaries(id, P::ORIGIN)?,
        before
    );
    std::fs::write(&path, b"invalid")?;
    assert!(FontData::open(&path, 0).is_err());
    assert!(
        FontData::open(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("fonts/Ubuntu-Light.ttf")
                .as_path(),
            8
        )
        .is_err()
    );
    Ok(())
}

#[test]
fn text_alignment_and_rotation_use_the_baseline() -> Result<()> {
    let font = FontData::ubuntu();
    let mut t = SketchText::new(
        "F F",
        &font,
        Expression::constant(5.)?,
        Expression::constant(0.)?,
    )?;
    let id = Id::new();
    let left = t.spans(id, P::ORIGIN)?;
    t.align = TextAlign::Right;
    let right = t.spans(id, P::ORIGIN)?;
    t.align = TextAlign::Center;
    t.angle = Expression::constant(std::f64::consts::FRAC_PI_2)?;
    let center = t.spans(id, P::new(4., 8.)?)?;
    for (((_, a), (_, b)), (_, c)) in left.iter().zip(right).zip(center) {
        assert!((c[0].x - 4. + a[0].y).abs() < 1e-10);
        assert!((c[0].y - 8. - (a[0].x + b[0].x) / 2.).abs() < 1e-10);
    }
    Ok(())
}
