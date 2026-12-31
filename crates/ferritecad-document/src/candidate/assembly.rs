// SPDX-License-Identifier: MIT
//! Transactional assembly edits applied inside `Candidate`.

use super::*;
use crate::assembly::{
    Assembly, AssemblyComponent, AssemblyEdit, AssemblyInstance, ComponentSource,
    orthonormalize_rigid, sanitize_source_name, validate_rigid,
};
use ferritecad_types::OccurrenceId;

impl Candidate {
    fn ensure_assembly(&mut self) -> &mut Assembly {
        self.assembly_dirty = true;
        self.assembly.get_or_insert_with(|| Assembly {
            id: ObjectId::new(),
            name: "Assembly".to_owned(),
            components: Vec::new(),
            instances: Vec::new(),
            mates: Vec::new(),
        })
    }

    pub(crate) fn apply_assembly_edit(
        &mut self,
        edit: &AssemblyEdit,
        writer: &mut DocumentWriter<'_>,
    ) -> Result<()> {
        match edit {
            AssemblyEdit::RenameAssembly { id, name } => {
                if let Some(asm) = &mut self.assembly {
                    asm.name = name.clone();
                    self.assembly_dirty = true;
                } else {
                    self.assembly = Some(Assembly::new(*id, name.clone())?);
                    self.assembly_dirty = true;
                }
            }
            AssemblyEdit::RemoveAssembly { id } => {
                let Some(asm) = &self.assembly else {
                    return Err(CadError::input("this document has no assembly"));
                };
                if asm.id != *id {
                    return Err(CadError::input(format!("unknown assembly {id}")));
                }
                self.assembly = None;
                self.assembly_dirty = true;
            }
            AssemblyEdit::AddLocalComponent { id, name, body } => {
                let row = self.objects.get(body).ok_or_else(|| {
                    CadError::input(format!("unknown body {body} for assembly component"))
                })?;
                if !matches!(row.payload, ObjectPayload::Body(_)) {
                    return Err(CadError::input(format!("object {body} is not a Body")));
                }
                let comp_name = name
                    .clone()
                    .or_else(|| row.name.clone())
                    .unwrap_or_else(|| "Part".to_owned());
                let asm = self.ensure_assembly();
                asm.components.push(AssemblyComponent {
                    id: *id,
                    name: comp_name,
                    source: ComponentSource::LocalBody { body: *body },
                });
            }
            AssemblyEdit::AddStepComponent {
                id,
                name,
                import,
                definition_key,
            } => {
                let row = self.objects.get(import).ok_or_else(|| {
                    CadError::input(format!(
                        "unknown STEP import {import} for assembly component"
                    ))
                })?;
                let ObjectPayload::ImportedStep(step) = &row.payload else {
                    return Err(CadError::input(format!(
                        "object {import} is not an imported STEP object"
                    )));
                };
                let def = step
                    .scene
                    .definitions
                    .iter()
                    .find(|d| d.key == *definition_key)
                    .ok_or_else(|| {
                        CadError::input(format!(
                            "STEP import {import} has no definition {definition_key:?}"
                        ))
                    })?;
                let comp_name = name
                    .clone()
                    .or_else(|| (!def.name.trim().is_empty()).then(|| def.name.clone()))
                    .unwrap_or_else(|| definition_key.clone());
                let asm = self.ensure_assembly();
                asm.components.push(AssemblyComponent {
                    id: *id,
                    name: comp_name,
                    source: ComponentSource::StepDefinition {
                        import: *import,
                        definition_key: definition_key.clone(),
                        retained: BTreeMap::new(),
                    },
                });
            }
            AssemblyEdit::AddExternalComponent { id, name, part } => {
                let clean_name = sanitize_source_name(part.source_name.as_deref())?;
                let source = writer.put_assembly_source(&part.bytes)?;
                let comp_name = name.clone().unwrap_or_else(|| part.default_name.clone());
                let asm = self.ensure_assembly();
                asm.components.push(AssemblyComponent {
                    id: *id,
                    name: comp_name,
                    source: ComponentSource::ExternalPart {
                        source,
                        source_hash: part.source_hash,
                        source_byte_len: part.bytes.len() as u64,
                        source_name: clean_name,
                        body: part.body,
                    },
                });
            }
            AssemblyEdit::UpdateExternalComponent { component, part } => {
                let clean_name = sanitize_source_name(part.source_name.as_deref())?;
                let source = writer.put_assembly_source(&part.bytes)?;
                let asm = self
                    .assembly
                    .as_mut()
                    .ok_or_else(|| CadError::input("this document has no assembly"))?;
                let comp = asm
                    .components
                    .iter_mut()
                    .find(|c| c.id == *component)
                    .ok_or_else(|| {
                        CadError::input(format!("unknown assembly component {component}"))
                    })?;
                let ComponentSource::ExternalPart {
                    source: stored_source,
                    source_hash,
                    source_byte_len,
                    source_name,
                    body,
                } = &mut comp.source
                else {
                    return Err(CadError::input(format!(
                        "component '{}' is not an external .fcad part",
                        comp.name
                    )));
                };
                if *body != part.body {
                    return Err(CadError::input(format!(
                        "updated external file does not contain the original Body {}",
                        *body
                    )));
                }
                *stored_source = source;
                *source_hash = part.source_hash;
                *source_byte_len = part.bytes.len() as u64;
                if clean_name.is_some() {
                    *source_name = clean_name;
                }
                self.assembly_dirty = true;
            }
            AssemblyEdit::RemoveComponent { component } => {
                let asm = self
                    .assembly
                    .as_mut()
                    .ok_or_else(|| CadError::input("this document has no assembly"))?;
                let pos = asm
                    .components
                    .iter()
                    .position(|c| c.id == *component)
                    .ok_or_else(|| {
                        CadError::input(format!("unknown assembly component {component}"))
                    })?;
                if let Some(inst) = asm.instances.iter().find(|i| i.component == *component) {
                    return Err(CadError::input(format!(
                        "remove instance '{}' before removing component '{}'",
                        inst.name, asm.components[pos].name
                    )));
                }
                asm.components.remove(pos);
                if asm.is_empty() {
                    self.assembly = None;
                }
                self.assembly_dirty = true;
            }
            AssemblyEdit::AddInstance {
                id,
                component,
                name,
                placement,
                grounded,
                visible,
            } => {
                validate_rigid(placement)?;
                let asm = self
                    .assembly
                    .as_mut()
                    .ok_or_else(|| CadError::input("this document has no assembly"))?;
                let comp = asm
                    .components
                    .iter()
                    .find(|c| c.id == *component)
                    .ok_or_else(|| {
                        CadError::input(format!("unknown assembly component {component}"))
                    })?;
                let inst_name = name.clone().unwrap_or_else(|| {
                    let count = asm
                        .instances
                        .iter()
                        .filter(|i| i.component == *component)
                        .count();
                    format!("{} {}", comp.name, count + 1)
                });
                asm.instances.push(AssemblyInstance {
                    id: *id,
                    component: *component,
                    name: inst_name,
                    placement: orthonormalize_rigid(placement)?,
                    grounded: *grounded,
                    visible: *visible,
                });
                self.assembly_dirty = true;
            }
            AssemblyEdit::MoveInstance {
                instance,
                placement,
                delta,
                grounded,
                visible,
                name,
            } => {
                if placement.is_some() && delta.is_some() {
                    return Err(CadError::input(
                        "specify either placement or delta, not both",
                    ));
                }
                let asm = self
                    .assembly
                    .as_mut()
                    .ok_or_else(|| CadError::input("this document has no assembly"))?;
                let inst = asm
                    .instances
                    .iter_mut()
                    .find(|i| i.id == *instance)
                    .ok_or_else(|| {
                        CadError::input(format!("unknown assembly instance {instance}"))
                    })?;
                if let Some(target) = placement {
                    validate_rigid(target)?;
                    inst.placement = orthonormalize_rigid(target)?;
                } else if let Some(d) = delta {
                    validate_rigid(d)?;
                    inst.placement = orthonormalize_rigid(&inst.placement.then(d)?)?;
                }
                if let Some(g) = grounded {
                    inst.grounded = *g;
                }
                if let Some(v) = visible {
                    inst.visible = *v;
                }
                if let Some(n) = name {
                    inst.name = n.clone();
                }
                self.assembly_dirty = true;
            }
            AssemblyEdit::RemoveInstance { instance } => {
                let asm = self
                    .assembly
                    .as_mut()
                    .ok_or_else(|| CadError::input("this document has no assembly"))?;
                let pos = asm
                    .instances
                    .iter()
                    .position(|i| i.id == *instance)
                    .ok_or_else(|| {
                        CadError::input(format!("unknown assembly instance {instance}"))
                    })?;
                if let Some(mate) = asm
                    .mates
                    .iter()
                    .find(|m| m.first.instance == *instance || m.second.instance == *instance)
                {
                    return Err(CadError::input(format!(
                        "remove mate '{}' before removing instance '{}'",
                        mate.name, asm.instances[pos].name
                    )));
                }
                asm.instances.remove(pos);
                self.assembly_dirty = true;
            }
            AssemblyEdit::AddMate { mate } => {
                let mut mate = (**mate).clone();
                mate.normalize()?;
                mate.validate()?;
                let asm = self
                    .assembly
                    .as_mut()
                    .ok_or_else(|| CadError::input("this document has no assembly"))?;
                asm.mates.push(mate);
                self.assembly_dirty = true;
            }
            AssemblyEdit::UpdateMate {
                mate,
                name,
                kind,
                first,
                second,
                offset_mm,
                slide_x_mm,
                slide_y_mm,
                angle_rad,
                flipped,
                linear_limits,
                angular_limits,
            } => {
                let asm = self
                    .assembly
                    .as_mut()
                    .ok_or_else(|| CadError::input("this document has no assembly"))?;
                let target = asm
                    .mates
                    .iter_mut()
                    .find(|m| m.id == *mate)
                    .ok_or_else(|| CadError::input(format!("unknown assembly mate {mate}")))?;
                if let Some(n) = name {
                    target.name = n.clone();
                }
                if let Some(k) = kind {
                    target.kind = *k;
                }
                if let Some(f) = first {
                    target.first = *f;
                }
                if let Some(s) = second {
                    target.second = *s;
                }
                if let Some(v) = offset_mm {
                    target.offset_mm = *v;
                }
                if let Some(v) = slide_x_mm {
                    target.slide_x_mm = *v;
                }
                if let Some(v) = slide_y_mm {
                    target.slide_y_mm = *v;
                }
                if let Some(v) = angle_rad {
                    target.angle_rad = *v;
                }
                if let Some(v) = flipped {
                    target.flipped = *v;
                }
                if let Some(lim) = linear_limits {
                    target.linear_limits = *lim;
                }
                if let Some(lim) = angular_limits {
                    target.angular_limits = *lim;
                }
                target.normalize()?;
                target.validate()?;
                self.assembly_dirty = true;
            }
            AssemblyEdit::RemoveMate { mate } => {
                let asm = self
                    .assembly
                    .as_mut()
                    .ok_or_else(|| CadError::input("this document has no assembly"))?;
                let pos = asm
                    .mates
                    .iter()
                    .position(|m| m.id == *mate)
                    .ok_or_else(|| CadError::input(format!("unknown assembly mate {mate}")))?;
                asm.mates.remove(pos);
                self.assembly_dirty = true;
            }
        }
        Ok(())
    }

    pub(crate) fn write_assembly(&self, writer: &mut DocumentWriter<'_>) -> Result<()> {
        let Some(assembly) = &self.assembly else {
            if self.assembly_dirty {
                writer.remove_assembly()?;
            }
            return Ok(());
        };
        // Check that no object referenced by the assembly was removed and no occurrence ID
        // collides with an imported STEP occurrence.
        let mut step_occurrences: BTreeSet<OccurrenceId> = BTreeSet::new();
        for row in self.objects.values() {
            if let ObjectPayload::ImportedStep(step) = &row.payload {
                for inst in &step.scene.instances {
                    step_occurrences.insert(inst.occurrence);
                }
            }
        }
        for inst in &assembly.instances {
            if step_occurrences.contains(&inst.id) {
                return Err(CadError::input(format!(
                    "assembly instance {} collides with an imported STEP occurrence",
                    inst.id
                )));
            }
        }
        assembly.validate_with(|id| self.objects.get(&id).map(|r| &r.payload))?;
        if self.assembly_dirty {
            writer.set_assembly(assembly)?;
        }
        Ok(())
    }
}
