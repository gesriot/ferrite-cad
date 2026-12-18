// SPDX-License-Identifier: MIT
use ferritecad_document::{
    EntityKind, EntityReference, Envelope, Expression, ObjectPayload, ReferenceMeaning, Selection,
    Shell, ShellDirection,
};
use ferritecad_types::{CanonicalHasher, ContentHash, ObjectId, Result, Tolerance};

fn wall() -> Result<Shell> {
    let previous = ObjectId::new();
    let face = EntityReference::new(ReferenceMeaning {
        producer: previous,
        kind: EntityKind::Face,
        digest: ContentHash::of_bytes(b"side"),
        selection: Selection::One,
    });
    Ok(Shell {
        previous,
        faces: vec![face],
        thickness_mm: Expression::constant(2.)?,
        direction: ShellDirection::Inward,
    })
}

#[test]
fn inward_encoding_is_identical_to_the_three_field_shell() -> Result<()> {
    #[derive(serde::Serialize)]
    struct Original {
        previous: ObjectId,
        faces: Vec<EntityReference>,
        thickness_mm: Expression,
    }
    let mut shell = wall()?;
    let old = Original {
        previous: shell.previous,
        faces: shell.faces.clone(),
        thickness_mm: shell.thickness_mm.clone(),
    };
    let bytes = Envelope::encode("feature.shell", &old)?.to_bytes()?;
    let saved = ObjectPayload::Shell(shell.clone());
    assert_eq!(saved.to_storage_bytes()?, bytes);
    assert_eq!(ObjectPayload::from_storage_bytes(&bytes)?, saved);
    shell.direction = ShellDirection::Outward;
    let outside = ObjectPayload::Shell(shell);
    let written = outside.to_storage_bytes()?;
    assert_ne!(written, bytes);
    assert_eq!(ObjectPayload::from_storage_bytes(&written)?, outside);
    Ok(())
}

#[test]
fn only_outward_extends_the_version_one_operation_key() -> Result<()> {
    let mut s = wall()?;
    let tolerance = Tolerance::default();
    let mut old = CanonicalHasher::new("feature.shell");
    old.algorithm_version(1);
    tolerance.feed(&mut old);
    old.field("previous").bytes(&s.previous.to_bytes());
    old.field("faces");
    s.faces[0].meaning.feed(&mut old);
    old.field("thickness_mm").f64(2.)?;
    let original = old.finish();
    assert_eq!(s.cache_key(tolerance), original);
    s.direction = ShellDirection::Outward;
    let outward = s.cache_key(tolerance);
    assert_ne!(outward, original);
    s.faces.clear();
    let closed = s.cache_key(tolerance);
    assert_ne!(closed, outward);
    s.direction = ShellDirection::Inward;
    assert_ne!(s.cache_key(tolerance), closed);
    let payload = ObjectPayload::Shell(s);
    assert_eq!(
        ObjectPayload::from_storage_bytes(&payload.to_storage_bytes()?)?,
        payload
    );
    Ok(())
}
