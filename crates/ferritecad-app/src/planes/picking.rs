// SPDX-License-Identifier: MIT
use super::*;
use crate::{Hovered, LiveScene};
use ferritecad_scene::EntityMeaning;
use ferritecad_viewport::RenderSnapshot;

impl Form {
    pub(super) fn kind(&self) -> Kind {
        self.method
            .fields()
            .get(self.active)
            .map_or(Kind::Face, |f| f.1)
    }

    fn independent(&self, id: ObjectId) -> std::result::Result<(), String> {
        if id == self.object {
            return Err(crate::language::tr!(self.lang, "A plane cannot refer to itself.").into());
        }
        if self.history.blocked(id) {
            return Err(self.dependent(id));
        }
        Ok(())
    }

    fn dependent(&self, id: ObjectId) -> String {
        let name = self.names.get(id);
        match self.lang {
            ferritecad_ui::Language::English => {
                format!("{name} depends on this plane. Pick an earlier input.")
            }
            ferritecad_ui::Language::Russian => {
                format!("«{name}» зависит от этой плоскости. Выберите более ранний объект.")
            }
        }
    }

    fn target<'a, P>(
        &self,
        scene: &'a LiveScene<P>,
        snapshot: &RenderSnapshot,
        hit: Hovered,
    ) -> std::result::Result<(&'a EntityMeaning, ObjectId), String> {
        if scene.edit_source.as_ref().map(|s| s.version) != Some(self.version) {
            return Err(crate::language::tr!(self.lang, "Wait for the current document.").into());
        }
        let (kind, names) = match hit {
            Hovered::Face(id) => (Kind::Face, scene.faces.of(id, snapshot)),
            Hovered::Edge(id) => (Kind::Edge, scene.edges.of(id, snapshot)),
            Hovered::Vertex(id) => (Kind::Vertex, scene.vertices.of(id, snapshot)),
            _ => return Err(self.method.hint(self.lang).into()),
        };
        let name = kind.unique(names, self.lang)?;
        let result = self
            .history
            .result(name)
            .ok_or_else(|| self.dependent(name.producer))?;
        if kind != self.kind() {
            return Err(self.method.hint(self.lang).into());
        }
        Ok((name, result))
    }

    fn choose(&mut self, choice: std::result::Result<Ref, String>) {
        match choice {
            Err(reason) => self.problem = Some(reason),
            Ok(input) => {
                self.problem = None;
                self.inputs[self.active] = Some(input);
                if let Some(i) = self.inputs[..self.method.fields().len()]
                    .iter()
                    .position(Option::is_none)
                {
                    self.active = i;
                }
            }
        }
    }
}

impl Editor {
    pub(crate) fn row(&mut self, object: ObjectId) {
        let Some(f) = &mut self.form else { return };
        if f.method == Method::Coordinates {
            return;
        }
        let choice = f.independent(object).and_then(|()| {
            if f.axes.contains(&object) && f.kind() == Kind::Edge && f.method != Method::Center {
                return Ok(Ref::Axis { object });
            }
            if f.points.contains(&object) && f.kind() == Kind::Vertex {
                return Ok(Ref::DatumPoint { object });
            }
            if f.planes.contains(&object)
                && f.kind() == Kind::Face
                && f.method != Method::Cylinder
                && !(f.method == Method::Tangent && f.active == 0)
            {
                Ok(Ref::Plane { object })
            } else {
                Err(f.method.hint(f.lang).into())
            }
        });
        f.choose(choice)
    }

    pub(crate) fn hover<P>(
        &self,
        scene: &LiveScene<P>,
        snapshot: &RenderSnapshot,
        hit: Hovered,
    ) -> Hovered {
        if self
            .form
            .as_ref()
            .is_some_and(|f| f.target(scene, snapshot, hit).is_err())
        {
            Hovered::Nothing
        } else {
            hit
        }
    }

    pub(crate) fn click<P>(
        &mut self,
        scene: &LiveScene<P>,
        snapshot: &RenderSnapshot,
        hit: Hovered,
        at: egui::Pos2,
        prefer_sketch: bool,
        nav: &mut ModelNavigation,
    ) -> bool {
        let Some(source) = scene.edit_source.as_ref() else {
            return false;
        };
        if let Some(object) = self.overlay.plane_at(at, nav)
            && (hit == Hovered::Nothing
                || source.points.contains_key(&object)
                || source.axes.contains_key(&object))
        {
            if self.active() {
                self.row(object)
            } else {
                select(source, nav, object)
            }
            return true;
        }
        let Some(f) = &mut self.form else {
            return false;
        };
        if f.method == Method::Coordinates {
            return true;
        }
        let target = f.target(scene, snapshot, hit);
        if (prefer_sketch
            || !matches!(
                (f.kind(), hit),
                (Kind::Vertex, Hovered::Vertex(_)) | (Kind::Edge, Hovered::Edge(_))
            ))
            && let Some(input) = self.overlay.sketch_at(at, f.kind())
        {
            let (Ref::Curve { sketch, .. } | Ref::Point { sketch, .. }) = input else {
                unreachable!()
            };
            f.choose(f.independent(sketch).map(|()| input));
        } else {
            f.choose(target.map(|(name, result)| Ref::Model {
                result,
                entity: f.kind().reference(name).reference,
            }));
        }
        true
    }
}

impl Editor {
    pub(crate) fn placement_input(
        &self,
        at: egui::Pos2,
        hit: Hovered,
        prefer_sketch: bool,
        nav: &ModelNavigation,
    ) -> Option<Ref> {
        if (prefer_sketch || !matches!(hit, Hovered::Edge(_)))
            && let Some(line) = self.overlay.sketch_at(at, Kind::Edge)
        {
            return Some(line);
        }
        if hit == Hovered::Nothing {
            return self
                .overlay
                .plane_at(at, nav)
                .map(|object| Ref::Plane { object });
        }
        None
    }

    pub(crate) fn split_input(
        &self,
        at: egui::Pos2,
        hit: Hovered,
        nav: &ModelNavigation,
    ) -> Option<ObjectId> {
        if hit == Hovered::Nothing {
            self.overlay.plane_at(at, nav)
        } else {
            None
        }
    }
}

impl Editor {
    pub(crate) fn datum_at(
        &self,
        at: egui::Pos2,
        nav: &ModelNavigation,
        source: &Source,
    ) -> Option<Ref> {
        let object = self.overlay.plane_at(at, nav)?;
        if source.points.contains_key(&object) {
            Some(Ref::DatumPoint { object })
        } else if source.axes.contains_key(&object) {
            Some(Ref::Axis { object })
        } else {
            None
        }
    }
    pub(crate) fn pipe_point(&self, at: egui::Pos2) -> Option<Ref> {
        self.overlay.sketch_at(at, Kind::Vertex)
    }
}
