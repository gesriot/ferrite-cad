// SPDX-License-Identifier: MIT
use ferritecad_document::{
    Envelope, Expression, ObjectPayload, Pattern, PatternDirection, PatternRows, PatternSource,
    PatternTransform,
};
use ferritecad_types::{ObjectId, Result, Vec3};

#[test]
fn one_direction_keeps_the_original_pattern_bytes() -> Result<()> {
    #[derive(serde::Serialize)]
    struct Original {
        previous: ObjectId,
        source: PatternSource,
        transform: Placement,
    }
    #[derive(serde::Serialize)]
    #[serde(tag = "kind", rename_all = "snake_case")]
    enum Placement {
        Linear {
            direction: PatternDirection,
            reversed: bool,
            count: Expression,
            spacing_mm: Expression,
        },
    }
    let previous = ObjectId::new();
    let direction = PatternDirection::Vector {
        x: 1.,
        y: 0.,
        z: 0.,
    };
    let count = Expression::constant(4.)?;
    let spacing_mm = Expression::new("0.5 in", 12.7)?;
    let old = Original {
        previous,
        source: PatternSource::Body,
        transform: Placement::Linear {
            direction,
            reversed: true,
            count: count.clone(),
            spacing_mm: spacing_mm.clone(),
        },
    };
    let bytes = Envelope::encode("feature.pattern", &old)?.to_bytes()?;
    let saved = |second| {
        ObjectPayload::Pattern(Pattern {
            previous,
            source: PatternSource::Body,
            transform: PatternTransform::Linear {
                direction,
                reversed: true,
                count: count.clone(),
                spacing_mm: spacing_mm.clone(),
                second,
            },
        })
    };
    assert_eq!(saved(None).to_storage_bytes()?, bytes);
    assert_eq!(ObjectPayload::from_storage_bytes(&bytes)?, saved(None));
    let grid = saved(Some(Box::new(PatternRows {
        direction: Vec3::Y,
        reversed: false,
        count: Expression::constant(3.)?,
        spacing_mm: Expression::constant(20.)?,
    })));
    let extended = grid.to_storage_bytes()?;
    assert_ne!(extended, bytes);
    assert_eq!(ObjectPayload::from_storage_bytes(&extended)?, grid);
    Ok(())
}
