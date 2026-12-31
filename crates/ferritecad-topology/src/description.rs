// SPDX-License-Identifier: MIT
use std::collections::BTreeSet;
use std::fmt::Write;

use ferritecad_kernel::NamingOperation;
use ferritecad_types::{CadError, ObjectId, Result};

use crate::derivation::Derivation;
use crate::generative::{ModelNaming, Name};

impl ModelNaming {
    /// Describes a name and every reachable operand without session-local identities.
    pub fn describe(&self, at: ObjectId, name: Name) -> Result<String> {
        let feature = self
            .feature(at)
            .ok_or_else(|| CadError::topology("description has no feature result"))?;
        if !feature.bindings.contains_key(&name) {
            return Err(CadError::topology("description has no output binding"));
        }
        let operation = self
            .operations
            .get(&at)
            .ok_or_else(|| CadError::topology("description has no feature operation"))?;
        let mut text = if self.parts.contains_key(&at) {
            format!("feature {at}, STEP part")
        } else {
            format!("feature {at}, operation {operation:?}")
        };
        let mut pending = vec![name];
        let mut seen = BTreeSet::new();
        while let Some(input) = pending.pop() {
            if !seen.insert(input) {
                continue;
            }
            let node = self
                .derivations()
                .get(&input.digest)
                .ok_or_else(|| CadError::topology("description has a missing derivation"))?;
            write!(text, "; {} = ", input.digest).expect("writing to a String cannot fail");
            match &**node {
                Derivation::Step(owner, hash, number) => {
                    write!(text, "STEP face #{number} in {hash}, producer {owner}")
                        .expect("writing to a String cannot fail");
                }
                Derivation::Thread(owner, section) => {
                    write!(text, "thread section {section:?}, producer {owner}").expect("String")
                }
                Derivation::Detail(owner, section) => {
                    write!(text, "detail section {section:?}, producer {owner}").expect("String")
                }
                Derivation::Boss(owner, point, section) => {
                    write!(
                        text,
                        "boss at point {point}, section {section:?}, producer {owner}"
                    )
                    .expect("writing to a String cannot fail");
                }
                Derivation::Hole(owner, point, section) => {
                    write!(
                        text,
                        "hole at point {point}, section {section:?}, producer {owner}"
                    )
                    .expect("writing to a String cannot fail");
                }
                Derivation::Instance(owner, index, parent) => {
                    write!(
                        text,
                        "instance {index}, producer {owner}, input {} {}",
                        parent.kind, parent.digest
                    )
                    .expect("writing to a String cannot fail");
                    pending.push(*parent);
                }
                Derivation::Curve(owner, curve, plane) => {
                    write!(text, "curve {curve}, producer {owner}")
                        .expect("writing to a String cannot fail");
                    if let Some(plane) = plane {
                        write!(text, ", plane {plane}").expect("writing to a String cannot fail");
                    }
                }
                Derivation::Cap(owner, end, plane) => {
                    let side = if *end { "end" } else { "start" };
                    write!(text, "{side} cap, producer {owner}")
                        .expect("writing to a String cannot fail");
                    if let Some(plane) = plane {
                        write!(text, ", plane {plane}").expect("writing to a String cannot fail");
                    }
                }
                Derivation::Expression {
                    tag,
                    feature,
                    inputs,
                    extra,
                    ..
                } => {
                    text.push_str(tag);
                    if matches!(*tag, "generated" | "modified") {
                        let operation = NamingOperation::from_tag(*extra)
                            .ok_or_else(|| CadError::topology("unknown derivation operation"))?;
                        write!(text, " {operation:?}").expect("writing to a String cannot fail");
                    } else if *tag == "curve-end" {
                        text.push_str(if *extra == 0 { " start" } else { " end" });
                    }
                    if let Some(owner) = feature {
                        write!(text, ", producer {owner}")
                            .expect("writing to a String cannot fail");
                    }
                    text.push_str(", inputs [");
                    for (index, parent) in inputs.iter().enumerate() {
                        if index != 0 {
                            text.push_str(", ");
                        }
                        write!(text, "{} {}", parent.kind, parent.digest)
                            .expect("writing to a String cannot fail");
                    }
                    text.push(']');
                    pending.extend(inputs.iter().rev().copied());
                }
            }
        }
        Ok(text)
    }
}
